use std::fs;

use serde_json::{Value, json};

use crate::{
    delivery::{ExportSubtitlesInput, SubtitleExportFormat, SubtitleExportMode, export_subtitles},
    subtitles::{self, ReviseSubtitleVersionInput, SubtitleSegmentEdit, SubtitleVersion},
    translation::{
        self, ImportTranslationResultInput, PrepareTranslationTaskInput, TranslationError,
        TranslationTask, fixture::TranslationFixture,
    },
};

fn apply(f: &TranslationFixture, task: TranslationTask, result: Value) -> SubtitleVersion {
    let file = f.write_result("translated.json", &result);
    translation::import_translation_result(
        &f.store,
        ImportTranslationResultInput {
            task_id: task.id,
            result_path: file.to_string_lossy().into_owned(),
        },
    )
    .unwrap()
    .subtitle_version
}

fn translated() -> (TranslationFixture, SubtitleVersion) {
    let f = TranslationFixture::new();
    let task = f.prepare_manual();
    let result = f.result_value(&task);
    let version = apply(&f, task, result);
    (f, version)
}

fn revise(
    f: &TranslationFixture,
    base: &str,
    segment_edits: Vec<SubtitleSegmentEdit>,
    offset_ms: i64,
) -> SubtitleVersion {
    subtitles::revise_subtitle_version(
        &f.store,
        ReviseSubtitleVersionInput {
            project_id: f.project_id.clone(),
            base_version_id: base.to_owned(),
            expected_project_revision: f.store.get_project(&f.project_id).unwrap().revision,
            segment_edits,
            global_replacement: None,
            offset_ms,
        },
    )
    .unwrap()
}

fn prepare_one(f: &TranslationFixture, id: &str) -> Result<TranslationTask, TranslationError> {
    translation::prepare_translation_task(
        &f.store,
        PrepareTranslationTaskInput {
            project_id: f.project_id.clone(),
            handoff_kind: "manual".into(),
            source_language_code: "ja".into(),
            target_language_code: "zh-cn".into(),
            segment_ids: Some(vec![id.to_owned()]),
        },
    )
}

#[test]
fn edit_one_retranslate_one_keeps_manual_edits_and_exports_both_formats() {
    let (f, base) = translated();
    let edited = revise(
        &f,
        &base.id,
        vec![SubtitleSegmentEdit {
            segment_id: base.segments[1].id.clone(),
            text: Some("一言为定。".into()),
            issue_kind: Some("incorrect".into()),
        }],
        0,
    );
    let current = revise(
        &f,
        &f.source_version_id,
        vec![SubtitleSegmentEdit {
            segment_id: f.segment_ids[0].clone(),
            text: Some("また明日、駅で。".into()),
            issue_kind: None,
        }],
        100,
    );
    let first = &current.segments[0].id;
    let second = &current.segments[1].id;
    assert_ne!(second, &f.segment_ids[1]);
    let task = prepare_one(&f, first).unwrap();
    assert_eq!(task.authorized_segment_ids, [first.clone()]);
    let package = translation::task_directory(&f.store, &task.id).unwrap();
    let segments: Value =
        serde_json::from_slice(&fs::read(package.join("input/segments.json")).unwrap()).unwrap();
    assert_eq!(segments.as_array().unwrap().len(), 1);
    assert_eq!(segments[0]["id"], first.as_str());
    let result = json!({
        "protocolVersion": task.protocol_version,
        "taskId": task.id,
        "sourceVersionId": current.id,
        "targetLanguageCode": task.target_language_code,
        "translations": [{"segmentId": first, "translatedText": "明天车站见。"}]
    });
    let merged = apply(&f, task, result);
    assert_eq!(merged.segments.len(), current.segments.len());
    for (line, source) in merged.segments.iter().zip(&current.segments) {
        assert_eq!(line.source_segment_id.as_deref(), Some(source.id.as_str()));
        assert_eq!(
            (line.ordinal, line.start_ms, line.end_ms),
            (source.ordinal, source.start_ms, source.end_ms)
        );
    }
    assert_eq!(merged.segments[1].text, edited.segments[1].text);
    assert_eq!(merged.segments[1].lineage_id, edited.segments[1].lineage_id);
    assert_eq!(merged.segments[1].issue_kind, edited.segments[1].issue_kind);
    let previous = subtitles::get_subtitle_version(&f.store, &f.project_id, &edited.id).unwrap();
    assert_eq!(previous.segments, edited.segments);
    for format in [SubtitleExportFormat::Srt, SubtitleExportFormat::Vtt] {
        let exported = export_subtitles(
            &f.store,
            ExportSubtitlesInput {
                mode: SubtitleExportMode::Bilingual,
                format,
                project_id: f.project_id.clone(),
                source_version_id: Some(current.id.clone()),
                translation_version_id: Some(merged.id.clone()),
                confirm_version_selection: true,
                destination_directory: f
                    .media_path
                    .parent()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            },
        )
        .unwrap();
        let output = fs::read_to_string(exported.file_path).unwrap();
        assert_eq!(exported.cue_count, 2);
        for expected in [
            "明天车站见。",
            "一言为定。",
            "また明日、駅で。",
            "約束だからな。",
        ] {
            assert!(output.contains(expected));
        }
    }
}

#[test]
fn every_edit_mask_requires_all_changed_lines_but_never_expands_authorization() {
    let (f, translated) = translated();
    let mut current = f.source_version_id.clone();
    let mut ids = f.segment_ids.clone();
    let original = translation::current_original_subtitle(&f.store, &f.project_id).unwrap();
    for edited in 0..4 {
        if edited != 0 {
            let changes = original
                .segments
                .iter()
                .enumerate()
                .map(|(i, line)| SubtitleSegmentEdit {
                    segment_id: ids[i].clone(),
                    text: Some(if edited & (1 << i) == 0 {
                        line.text.clone()
                    } else {
                        format!("edited {i}")
                    }),
                    issue_kind: None,
                })
                .collect();
            let version = revise(&f, &current, changes, 0);
            current = version.id;
            ids = version.segments.into_iter().map(|s| s.id).collect();
        }
        for selected in 1..4 {
            let mut source =
                translation::current_original_subtitle(&f.store, &f.project_id).unwrap();
            let requested: Vec<_> = (0..2)
                .filter(|i| selected & (1 << i) != 0)
                .map(|i| ids[i].clone())
                .collect();
            let result = super::select(
                &f.store.connect().unwrap(),
                &mut source,
                &requested,
                Some(&translated.id),
            );
            if edited & !selected == 0 {
                result.unwrap();
                assert_eq!(
                    source
                        .segments
                        .into_iter()
                        .map(|s| s.id)
                        .collect::<Vec<_>>(),
                    requested
                );
            } else {
                assert!(matches!(result, Err(TranslationError::InvalidSelection(_))));
            }
        }
    }
}

#[test]
fn interrupted_legacy_task_cannot_dispatch_after_missing_a_source_edit() {
    let (f, _) = translated();
    let current = revise(&f, &f.source_version_id, vec![], 100);
    let task = translation::prepare_translation_task(
        &f.store,
        PrepareTranslationTaskInput {
            project_id: f.project_id.clone(),
            handoff_kind: "codex".into(),
            source_language_code: "ja".into(),
            target_language_code: "zh-cn".into(),
            segment_ids: Some(vec![current.segments[0].id.clone()]),
        },
    )
    .unwrap();
    let connection = f.store.connect().unwrap();
    connection
        .execute(
            "UPDATE agent_tasks SET status = 'interrupted', stage = 'interrupted' WHERE id = ?1",
            [&task.id],
        )
        .unwrap();
    let preview = crate::translation_dispatch::preview(&f.store, &task.id).unwrap();
    let value = serde_json::to_value(preview).unwrap();
    let hash = value["confirmationSha256"].as_str().unwrap();
    crate::translation_dispatch::verify(&f.store, &task.id, hash).unwrap();

    // Recreate the old count-only preparation result. Line two was never in the package.
    connection
        .execute(
            "UPDATE subtitle_segments SET text = 'edited' WHERE id = ?1",
            [&current.segments[1].id],
        )
        .unwrap();
    translation::baseline::verify(&f.store, &task).unwrap();
    assert!(matches!(
        crate::translation_dispatch::verify(&f.store, &task.id, hash),
        Err(TranslationError::InvalidSelection(message)) if message.contains("第 2 条")
    ));
}

#[test]
fn independent_translation_shift_blocks_partial_reuse_before_dispatch() {
    let (f, translated) = translated();
    revise(&f, &translated.id, vec![], 100);
    assert!(matches!(
        prepare_one(&f, &f.segment_ids[0]),
        Err(TranslationError::InvalidSelection(_))
    ));
    assert_eq!(
        translation::list_translation_tasks(&f.store, &f.project_id)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn new_source_with_identical_times_and_text_cannot_inherit_unrelated_translation() {
    let (f, translated) = translated();
    let original = translation::current_original_subtitle(&f.store, &f.project_id).unwrap();
    let cues = original
        .segments
        .into_iter()
        .map(|s| subtitles::GeneratedSubtitleCue {
            cue: subtitles::SubtitleCue {
                ordinal: s.ordinal,
                start_ms: s.start_ms,
                end_ms: s.end_ms,
                text: s.text,
                confidence: None,
            },
            words: vec![],
        })
        .collect();
    let replacement = subtitles::persist_transcription(
        &f.store,
        subtitles::PersistTranscriptionInput {
            project_id: f.project_id.clone(),
            source_label: "new recording".into(),
            source_sha256: "c".repeat(64),
            language_code: "ja".into(),
            expected_project_revision: translated.project_revision,
            expected_media_sha256: original.media_sha256,
            media_duration_ms: original.media_duration_ms,
            cues,
        },
    )
    .unwrap();
    assert!(matches!(
        prepare_one(&f, &replacement.segments[0].id),
        Err(TranslationError::InvalidSelection(_))
    ));
    assert_eq!(
        translation::list_translation_tasks(&f.store, &f.project_id)
            .unwrap()
            .len(),
        1
    );
}
