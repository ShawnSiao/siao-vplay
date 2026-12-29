use super::*;

fn checkpoint(fixture: &RunnerFixture, task: &TranslationTask, batch: &StoredBatch) {
    let result = json!({
        "protocolVersion": task.protocol_version,
        "taskId": task.id,
        "sourceVersionId": task.source_version_id,
        "targetLanguageCode": task.target_language_code,
        "translations": batch.segment_ids.iter().map(|id| json!({
            "segmentId":id, "translatedText":"保留上一批"
        })).collect::<Vec<_>>()
    });
    let updated = fixture
        .store
        .connect()
        .unwrap()
        .execute(
            "UPDATE agent_task_batches SET status='completed', result_json=?1
         WHERE task_id=?2 AND id=?3",
            params![result.to_string(), task.id, batch.id],
        )
        .unwrap();
    assert_eq!(updated, 1);
}

#[test]
fn resume_reuses_valid_prefix_and_restores_its_context() {
    let fixture = RunnerFixture::new(82);
    let task = fixture.prepare("codex");
    let identity = runtime(fixture.fake_codex());
    let store = &fixture.store;
    claim_task_for_run(store, &task.id, &identity, false).unwrap();
    let initial = load_runner_materials(store, &task.id).unwrap();
    assert_eq!(initial.batches.total, 2);
    checkpoint(&fixture, &task, &initial.batches.pending[0]);
    assert_eq!(recover_translation_tasks(store).unwrap(), 1);
    let reopened = ProjectStore::open(store.database_path()).unwrap();
    claim_task_for_run(&reopened, &task.id, &identity, true).unwrap();
    let resumed = load_runner_materials(&reopened, &task.id).unwrap();
    let plan = &resumed.batches;
    assert_eq!(plan.accepted.len(), 80);
    assert_eq!(plan.pending.len(), 1);
    let prompt = batch_prompt(&resumed, &plan.pending[0], &plan.accepted).unwrap();
    let payload: Value = serde_json::from_str(&prompt).unwrap();
    let continuity = &payload["task"]["continuity"]["recentAcceptedTranslations"];
    assert_eq!(continuity[0]["translatedText"], "保留上一批");
    assert_eq!(payload["task"]["segments"].as_array().unwrap().len(), 2);
    let application = run_task(
        &reopened,
        &task.id,
        &identity,
        Duration::from_secs(10),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(application.task.status, "completed");
    let segments = application.subtitle_version.segments;
    assert_eq!(segments.len(), 82);
    assert!(segments[..80].iter().all(|s| s.text == "保留上一批"));
    assert_eq!(segments[81].text, "translated line 82");
    let attempt = resumed
        .directory
        .join("runtime")
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(!attempt.join("batch-0000").exists());
    assert!(attempt.join("batch-0001/events.jsonl").is_file());
}

#[test]
fn only_the_contiguous_valid_prefix_survives_a_gap_or_bad_checkpoint() {
    let fixture = RunnerFixture::new(161);
    let task = fixture.prepare("codex");
    let identity = runtime(fixture.fake_codex());
    let store = &fixture.store;
    claim_task_for_run(store, &task.id, &identity, false).unwrap();
    let initial = load_runner_materials(store, &task.id).unwrap();
    let batches = &initial.batches.pending;
    assert_eq!(batches.len(), 3);
    let connection = store.connect().unwrap();
    for first_invalid in 0..=batches.len() {
        for fault in ["queued", "invalid JSON", "wrong batch"] {
            for batch in batches {
                checkpoint(&fixture, &task, batch);
            }
            if let Some(batch) = batches.get(first_invalid) {
                let statement = match fault {
                    "queued" => {
                        "UPDATE agent_task_batches SET status='queued', result_json=NULL WHERE id=?1"
                    }
                    "invalid JSON" => "UPDATE agent_task_batches SET result_json='{' WHERE id=?1",
                    _ => {
                        "UPDATE agent_task_batches SET result_json=(
                        SELECT result_json FROM agent_task_batches WHERE id<>?1 LIMIT 1
                    ) WHERE id=?1"
                    }
                };
                assert_eq!(connection.execute(statement, [&batch.id]).unwrap(), 1);
            }
            let plan = load_runner_materials(store, &task.id).unwrap().batches;
            assert_eq!(plan.pending.len(), batches.len() - first_invalid, "{fault}");
            assert_eq!(plan.accepted.len(), (80 * first_invalid).min(161));
            let completed: i64 = connection.query_row(
                "SELECT count(*) FROM agent_task_batches WHERE status='completed' AND result_json IS NOT NULL",
                [], |r| r.get(0)
            ).unwrap();
            assert_eq!(completed, first_invalid as i64);
        }
    }
}
