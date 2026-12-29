use super::*;
use crate::summary::{
    materials::prepare,
    model::{AnalysisMode, AnalysisScope, PrepareSummaryTaskInput, PromptSelection},
    test_support::prepared_summary_with_history,
};

fn fixture() -> (tempfile::TempDir, ProjectStore, PrepareSummaryTaskInput) {
    let (dir, store, task) = prepared_summary_with_history(true);
    SummaryTaskRepository::new(&store)
        .finish_cancelled(&task.id)
        .unwrap();
    store
        .connect()
        .unwrap()
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 2 UNION ALL SELECT i+1 FROM n WHERE i < 319)
         INSERT INTO subtitle_segments (id, version_id, lineage_id, ordinal, start_ms, end_ms, text)
         SELECT 'cue-'||i, 'version', 'cue-'||i, i, i*3000, i*3000+100, 'line-'||i FROM n",
            [],
        )
        .unwrap();
    let input = PrepareSummaryTaskInput {
        project_id: task.project_id,
        scope: AnalysisScope::CurrentProgress,
        playback_cutoff_ms: Some(80 * 3000 - 1),
        analysis_mode: AnalysisMode::Automatic,
        execution_kind: SummaryExecutionKind::Api,
        prompt_selection: PromptSelection::summary_default(),
        visual_material_authorized: false,
        subtitles_authorized: true,
        spoiler_confirmed: false,
        service_config_id: Some("service".into()),
        service_revision: Some(42),
        provider_id: Some("provider".into()),
        model_id: Some("model".into()),
    };
    (dir, store, input)
}

fn response(ordinals: Vec<usize>, ids: Vec<&str>) -> String {
    let section = serde_json::json!({
        "title": "section",
        "body": "evidence and limitations ".repeat(30),
        "evidence": [{"kind": "video_statement", "claim": "claim", "subtitleIds": ids}]
    });
    serde_json::json!({
        "formatVersion": 2, "title": "summary", "overview": "overview ".repeat(25),
        "coveredChunkOrdinals": ordinals, "speakerNarrative": [section], "coreConcepts": [section]
    })
    .to_string()
}

fn run(store: &ProjectStore, task: &SummaryTask) -> Vec<String> {
    let mut calls = Vec::new();
    execute_with_request(store, &task.id, |_, task, name, id, _, prompt, _| {
        calls.push(name.to_owned());
        if let Some(id) = id {
            let chunk = task.chunks.iter().find(|chunk| chunk.id == id).unwrap();
            let (context, body) = prompt.split_once("本块正文 JSON：\n").unwrap();
            let (_, context) = context.split_once("前置上下文 JSON：\n").unwrap();
            for (json, expected) in [
                (context, &chunk.context_segment_ids),
                (body, &chunk.segment_ids),
            ] {
                let cues: Vec<serde_json::Value> = serde_json::from_str(json).unwrap();
                let ids = cues
                    .iter()
                    .map(|s| s["id"].as_str().unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(ids, *expected);
            }
            Ok(response(
                vec![chunk.ordinal + 1],
                vec![&chunk.segment_ids[0]],
            ))
        } else {
            let ids = task
                .chunks
                .iter()
                .map(|c| c.segment_ids[0].as_str())
                .collect::<Vec<_>>();
            for id in &ids {
                assert!(prompt.contains(&format!("\"{id}\"")));
            }
            Ok(response((1..=task.chunks.len()).collect(), ids))
        }
    })
    .unwrap();
    assert_eq!(
        SummaryTaskRepository::new(store)
            .get(&task.id)
            .unwrap()
            .status,
        "completed"
    );
    calls
}

#[test]
fn expanding_progress_reuses_verified_blocks_and_always_synthesizes() {
    for reuse in [false, true] {
        let (_dir, store, mut input) = fixture();
        let mut requests = 0;
        for blocks in 1..=4 {
            input.playback_cutoff_ms = Some(blocks * 80 * 3000 - 1);
            if !reuse {
                input.prompt_selection.one_time_requirements =
                    format!("different template {blocks}");
            }
            let task = prepare(&store, input.clone()).unwrap();
            let calls = run(&store, &task);
            requests += calls.len();
            if reuse {
                assert_eq!(calls, [format!("chunk-{}", blocks - 1), "final".into()]);
            } else {
                assert_eq!(calls.len(), blocks as usize + 1);
            }
        }
        assert_eq!(requests, if reuse { 8 } else { 14 });
    }
}

#[test]
fn single_line_tail_cannot_be_covered_by_the_two_context_cues_even_on_resume() {
    let (_dir, store, mut input) = fixture();
    input.playback_cutoff_ms = Some(81 * 3000 - 1);
    let task = prepare(&store, input).unwrap();
    let invalid = response(vec![2], vec!["cue-78", "cue-79"]);
    let error = execute_with_request(&store, &task.id, |_, _, name, _, _, _, _| match name {
        "chunk-0" => Ok(response(vec![1], vec!["past"])),
        "chunk-1" => Ok(invalid.clone()),
        _ => panic!("invalid evidence reached synthesis"),
    })
    .unwrap_err();
    assert!(error.to_string().contains("正文字幕"));
    let tasks = SummaryTaskRepository::new(&store);
    tasks
        .fail(&task.id, "summary_result_invalid", "invalid")
        .unwrap();
    let chunks = tasks.get(&task.id).unwrap().chunks;
    assert_eq!(chunks[0].status, "completed");
    assert_ne!(chunks[1].status, "completed");
    // Simulate a checkpoint accepted by the earlier context-only validator.
    SummaryResultRepository::new(&store)
        .save_chunk(&chunks[1].id, &serde_json::from_str(&invalid).unwrap())
        .unwrap();
    tasks.claim_for_execution(&task.id).unwrap();
    assert_eq!(run(&store, &task), ["chunk-1", "final"]);
}

#[test]
fn incomplete_or_damaged_blocks_are_recomputed_individually() {
    let (_dir, store, mut input) = fixture();
    input.playback_cutoff_ms = Some(175 * 3000 - 1);
    let first = prepare(&store, input.clone()).unwrap();
    run(&store, &first);
    store
        .connect()
        .unwrap()
        .execute(
            "UPDATE summary_chunks SET result_json = replace(result_json, 'summary', 'altered') WHERE id = ?1",
            [&first.chunks[0].id],
        )
        .unwrap();
    input.playback_cutoff_ms = Some(240 * 3000 - 1);
    let next = prepare(&store, input).unwrap();
    assert_eq!(run(&store, &next), ["chunk-0", "chunk-2", "final"]);
}

#[test]
fn reuse_is_scoped_to_model_service_template_version_and_authorized_progress() {
    let (_dir, store, mut input) = fixture();
    input.playback_cutoff_ms = Some(160 * 3000 - 1);
    let first = prepare(&store, input.clone()).unwrap();
    run(&store, &first);
    input.playback_cutoff_ms = Some(240 * 3000 - 1);
    let results = SummaryResultRepository::new(&store);
    let connection = store.connect().unwrap();
    for change in [
        "service_config_id='other'",
        "service_revision=43",
        "provider_id='other'",
        "model_id='other'",
        "analysis_mode='general'",
        "execution_kind='codex'",
        "visual_material_authorized=1",
        "prompt_snapshot_json='{}'",
        "subtitle_version_id='unselected-history'",
        "playback_cutoff_ms=300000",
        "playback_cutoff_ms=480000-1",
    ] {
        let target = prepare(&store, input.clone()).unwrap();
        assert_eq!(results.reusable_chunks(&target.id).unwrap().len(), 2);
        connection
            .execute(
                &format!("UPDATE summary_tasks SET {change} WHERE id = ?1"),
                [&target.id],
            )
            .unwrap();
        assert!(
            results.reusable_chunks(&target.id).unwrap().is_empty(),
            "{change}"
        );
        SummaryTaskRepository::new(&store)
            .finish_cancelled(&target.id)
            .unwrap();
    }
    let target = prepare(&store, input).unwrap();
    connection
        .execute(
            "UPDATE summary_chunks SET context_segment_ids_json='[]' WHERE id=?1",
            [&first.chunks[1].id],
        )
        .unwrap();
    assert_eq!(results.reusable_chunks(&target.id).unwrap().len(), 1);
    connection
        .execute(
            "UPDATE summary_tasks SET scope='full_video', spoiler_confirmed=1 WHERE id=?1",
            [&first.id],
        )
        .unwrap();
    assert!(results.reusable_chunks(&target.id).unwrap().is_empty());
}
