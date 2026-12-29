use super::{AiTaskError, AiTaskKind, execution, policy, repository, task_persistence};
use crate::{
    ai::{
        AiError,
        active_execution::ApiExecutionLease,
        providers::test_support::mock_service,
        types::{AiProtocol, AiProviderId},
    },
    store::ProjectStore,
    translation::{self, PrepareTranslationTaskInput, fixture::TranslationFixture},
};
use serde_json::{Value, json};

fn prepared() -> (TranslationFixture, translation::TranslationTask) {
    let fixture = TranslationFixture::new();
    let task = translation::prepare_translation_task(
        &fixture.store,
        PrepareTranslationTaskInput {
            project_id: fixture.project_id.clone(),
            handoff_kind: "api".into(),
            source_language_code: "ja".into(),
            target_language_code: "zh-cn".into(),
            segment_ids: None,
        },
    )
    .unwrap();
    let mut policy = policy::load().unwrap();
    policy.max_segments_per_batch = 1;
    repository::prepare_batches(&fixture.store, &task.id, &policy).unwrap();
    fixture
        .store
        .connect()
        .unwrap()
        .execute(
            "UPDATE agent_tasks SET status = 'running' WHERE id = ?1",
            [&task.id],
        )
        .unwrap();
    (fixture, task)
}

fn translated(prompt: &Value) -> Value {
    json!({"protocolVersion": prompt["protocolVersion"], "taskId": prompt["taskId"], "sourceVersionId": prompt["sourceVersionId"],
        "targetLanguageCode": prompt["targetLanguageCode"], "translations": prompt["segments"].as_array().unwrap().iter()
            .map(|segment| json!({"segmentId": segment["id"], "translatedText": "明天在车站见。"})).collect::<Vec<_>>()})
}

fn retry(store: &ProjectStore, id: &str, progress: f64) -> ApiExecutionLease {
    let service = mock_service(
        AiProviderId::Openai,
        AiProtocol::OpenaiResponses,
        "https://example.invalid",
    );
    let lease = task_persistence::claim_api(store, AiTaskKind::Translation, id, &service, 1, true)
        .unwrap();
    let task = translation::get_translation_task(store, id).unwrap();
    assert_eq!(task.status, "running");
    assert_eq!(task.progress, progress);
    lease
}

fn track_writes(store: &ProjectStore) {
    store.connect().unwrap().execute_batch(
        "CREATE TABLE batch_writes(ordinal INTEGER NOT NULL);
         CREATE TRIGGER track_batch_writes AFTER UPDATE ON agent_task_batches
         BEGIN INSERT INTO batch_writes VALUES(NEW.ordinal); END;",
    ).unwrap();
}

fn writes(store: &ProjectStore) -> Vec<i64> {
    let connection = store.connect().unwrap();
    let mut statement = connection.prepare("SELECT ordinal FROM batch_writes ORDER BY rowid").unwrap();
    statement.query_map([], |row| row.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
}

#[test]
fn interrupted_retry_only_sends_unfinished_batches_and_preserves_original_version() {
    let (fixture, task) = prepared();
    track_writes(&fixture.store);
    let mut calls = 0;
    let first = execution::run_with(&fixture.store, &task.id, |prompt, _| {
        calls += 1;
        if calls == 2 {
            return Err(super::super::AiError::Timeout.into());
        }
        Ok(translated(prompt).to_string())
    });
    assert!(first.is_err());
    assert_eq!(calls, 2);
    assert_eq!(writes(&fixture.store), [0]);
    assert_eq!(
        repository::batches(&fixture.store, &task.id)
            .unwrap()
            .iter()
            .filter(|batch| batch.result.is_some())
            .count(),
        1
    );
    assert!(
        translation::get_translation_task(&fixture.store, &task.id)
            .unwrap()
            .output_version_id
            .is_none()
    );
    repository::recover(&fixture.store).unwrap();
    assert_eq!(
        translation::get_translation_task(&fixture.store, &task.id)
            .unwrap()
            .status,
        "interrupted"
    );
    let reopened = ProjectStore::open(fixture.store.database_path()).unwrap();
    let _lease = retry(&reopened, &task.id, 0.45);
    let mut retried = 0;
    execution::run_with(&reopened, &task.id, |prompt, _| {
        retried += 1;
        assert_eq!(prompt["previousLines"], json!(["また明日、駅前で。"]));
        assert_eq!(prompt["segments"].as_array().unwrap().len(), 1);
        assert_eq!(prompt["segments"][0]["id"], task.authorized_segment_ids[1]);
        Ok(translated(prompt).to_string())
    })
    .unwrap();
    assert_eq!(retried, 1);
    assert_eq!(writes(&reopened), [0, 1]);
    let completed = translation::get_translation_task(&fixture.store, &task.id).unwrap();
    assert_eq!(completed.status, "completed");
    assert_ne!(
        completed.output_version_id.as_ref(),
        Some(&fixture.source_version_id)
    );
    let original: String = fixture.store.connect().unwrap().query_row("SELECT current_version_id FROM subtitle_tracks WHERE project_id = ?1 AND role = 'original'", [&fixture.project_id], |row| row.get(0)).unwrap();
    assert_eq!(original, fixture.source_version_id);
    let reopened = crate::store::ProjectStore::open(fixture.store.database_path()).unwrap();
    let restored = translation::get_translation_task(&reopened, &task.id).unwrap();
    assert_eq!(restored.status, "completed");
    assert_eq!(restored.output_version_id, completed.output_version_id);
    let translated: String = reopened.connect().unwrap().query_row(
        "SELECT current_version_id FROM subtitle_tracks WHERE project_id = ?1 AND role = 'translation'",
        [&fixture.project_id], |row| row.get(0),
    ).unwrap();
    assert_eq!(Some(translated), completed.output_version_id);
}

#[test]
fn cancelled_after_last_checkpoint_retries_without_writes_or_requests() {
    let (fixture, task) = prepared();
    let store = &fixture.store;
    track_writes(store);
    store.connect().unwrap().execute_batch(
        "CREATE TRIGGER cancel_before_application AFTER UPDATE ON agent_task_batches
         WHEN NEW.ordinal = 1 AND NEW.status = 'completed'
         BEGIN UPDATE agent_tasks SET cancel_requested_at_ms = 1 WHERE id = NEW.task_id; END;",
    ).unwrap();
    let mut calls = 0;
    let result = execution::run_with(store, &task.id, |prompt, _| {
        calls += 1;
        Ok(translated(prompt).to_string())
    });
    assert!(matches!(result, Err(AiTaskError::Ai(AiError::Cancelled))));
    assert_eq!(calls, 2);
    assert_eq!(writes(store), [0, 1]);
    let reopened = ProjectStore::open(store.database_path()).unwrap();
    repository::recover(&reopened).unwrap();
    let cancelled = translation::get_translation_task(&reopened, &task.id).unwrap();
    assert_eq!(cancelled.status, "cancelled");
    assert!(cancelled.output_version_id.is_none());
    let _lease = retry(&reopened, &task.id, 0.9);
    execution::run_with(&reopened, &task.id, |_, _| {
        panic!("all authorized batches are already complete")
    }).unwrap();
    assert_eq!(writes(&reopened), [0, 1]);
    let completed = translation::get_translation_task(&reopened, &task.id).unwrap();
    assert_eq!(completed.status, "completed");
    assert!(completed.output_version_id.is_some());
}

#[test]
fn invalid_or_discontinuous_checkpoints_stop_before_any_request_or_write() {
    for (ordinal, result) in [(0, Some("{}")), (0, None), (1, Some("{}"))] {
        let (fixture, task) = prepared();
        let store = &fixture.store;
        let changed = store.connect().unwrap().execute(
            "UPDATE agent_task_batches SET status = 'completed', result_json = ?1 WHERE ordinal = ?2",
            rusqlite::params![result, ordinal],
        ).unwrap();
        assert_eq!(changed, 1);
        track_writes(store);
        let result = execution::run_with(store, &task.id, |_, _| panic!("invalid checkpoint"));
        assert!(matches!(result, Err(AiTaskError::Translation(translation::TranslationError::InvalidResult(_)))));
        assert!(writes(store).is_empty());
        assert!(translation::get_translation_task(store, &task.id).unwrap().output_version_id.is_none());
    }
}

#[test]
fn previous_lines_are_read_only_and_do_not_expand_output_authorization() {
    let (fixture, task) = prepared();
    let mut calls = 0;
    let result = execution::run_with(&fixture.store, &task.id, |prompt, _| {
        calls += 1;
        let mut output = translated(prompt);
        if calls == 1 {
            assert!(prompt.get("previousLines").is_none());
        } else {
            assert_eq!(prompt["previousLines"], json!(["また明日、駅前で。"]));
            output["translations"][0]["segmentId"] = json!(task.authorized_segment_ids[0]);
        }
        Ok(output.to_string())
    });
    assert_eq!(calls, 2);
    assert!(result.is_err());
    assert!(translation::get_translation_task(&fixture.store, &task.id).unwrap().output_version_id.is_none());
}

#[test]
fn invalid_batch_output_never_creates_a_subtitle_version() {
    for fault in ["missing", "duplicate", "language", "foreign", "empty", "oversized"] {
        let (fixture, task) = prepared();
        let result = execution::run_with(&fixture.store, &task.id, |prompt, _| {
            let mut output = translated(prompt);
            match fault {
                "missing" => output["translations"] = json!([]),
                "duplicate" => {
                    let item = output["translations"][0].clone();
                    output["translations"].as_array_mut().unwrap().push(item);
                }
                "language" => output["targetLanguageCode"] = json!("en"),
                "foreign" => output["translations"][0]["segmentId"] = json!("unrelated"),
                "oversized" => output["translations"][0]["translatedText"] = json!("字".repeat(4001)),
                _ => output["translations"][0]["translatedText"] = json!(""),
            }
            Ok(output.to_string())
        });
        assert!(result.is_err(), "{fault}");
        assert!(
            translation::get_translation_task(&fixture.store, &task.id)
                .unwrap()
                .output_version_id
                .is_none()
        );
        assert!(
            repository::batches(&fixture.store, &task.id)
                .unwrap()
                .iter()
                .all(|batch| batch.result.is_none())
        );
    }
}

#[test]
fn cancellation_before_batch_persistence_rejects_the_result_and_survives_restart() {
    let (fixture, task) = prepared();
    let result = execution::run_with(&fixture.store, &task.id, |prompt, _| {
        fixture
            .store
            .connect()
            .unwrap()
            .execute(
                "UPDATE agent_tasks SET cancel_requested_at_ms = 1 WHERE id = ?1",
                [&task.id],
            )
            .unwrap();
        Ok(translated(prompt).to_string())
    });
    assert!(result.is_err());
    repository::recover(&fixture.store).unwrap();
    let task = translation::get_translation_task(&fixture.store, &task.id).unwrap();
    assert_eq!(task.status, "cancelled");
    assert!(task.output_version_id.is_none());
}

#[test]
fn modified_source_material_is_rejected_before_any_request() {
    let (fixture, task) = prepared();
    let directory = translation::task_directory(&fixture.store, &task.id).unwrap();
    std::fs::write(directory.join("input/segments.json"), b"[]").unwrap();
    let result = execution::run_with(&fixture.store, &task.id, |_, _| {
        panic!("must not send changed materials")
    });
    assert!(result.is_err());
}

#[test]
fn stale_project_media_or_tracks_never_spend_a_request() {
    for (mutation, code) in [
        ("UPDATE projects SET revision = revision + 1", "project_changed"),
        ("UPDATE subtitle_tracks SET current_version_id = NULL WHERE role = 'original'", "project_changed"),
        ("UPDATE agent_tasks SET base_translation_version_id = source_version_id", "project_changed"),
        ("UPDATE media_sources SET source_sha256 = NULL", "media_changed"),
    ] {
        let (fixture, task) = prepared();
        assert_eq!(fixture.store.connect().unwrap().execute(mutation, []).unwrap(), 1);
        let error = execution::run_with(&fixture.store, &task.id, |_, _| {
            panic!("stale translation reached the provider after {mutation}")
        }).unwrap_err().command_error();
        assert_eq!(error.code, code, "{mutation}");
    }
}

#[test]
fn project_revision_changed_during_api_request_rejects_final_application() {
    let (fixture, task) = prepared();
    let mut calls = 0;
    let result = execution::run_with(&fixture.store, &task.id, |prompt, _| {
        calls += 1;
        if calls == 2 {
            fixture
                .store
                .connect()
                .unwrap()
                .execute(
                    "UPDATE projects SET revision = revision + 1 WHERE id = ?1",
                    [&fixture.project_id],
                )
                .unwrap();
        }
        Ok(translated(prompt).to_string())
    });
    assert_eq!(calls, 2);
    assert!(result.is_err());
    let reopened = crate::store::ProjectStore::open(fixture.store.database_path()).unwrap();
    assert!(
        translation::get_translation_task(&reopened, &task.id)
            .unwrap()
            .output_version_id
            .is_none()
    );
    let versions =
        crate::subtitles::list_subtitle_versions(&reopened, &fixture.project_id).unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].id, fixture.source_version_id);
    assert_eq!(versions[0].role, "original");
    assert!(versions[0].is_current);
}
