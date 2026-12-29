use std::fs;

use crate::{
    delivery::{
        self, DeliveryError, ExportSubtitlesInput, SubtitleExportFormat, SubtitleExportMode,
    },
    learning::{self, PrepareLearningTaskInput},
    subtitles::{self, ReviseSubtitleVersionInput, SubtitleSegmentEdit, SubtitleVersion},
    translation::{self, ImportTranslationResultInput, fixture::TranslationFixture},
};

fn revise(
    f: &TranslationFixture,
    base: &str,
    offset_ms: i64,
    segment_edits: Vec<SubtitleSegmentEdit>,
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

fn translated_v2() -> (TranslationFixture, SubtitleVersion, SubtitleVersion) {
    let mut f = TranslationFixture::new();
    let source = revise(&f, &f.source_version_id, 100, vec![]);
    f.source_version_id = source.id.clone();
    f.segment_ids = source.segments.iter().map(|s| s.id.clone()).collect();
    let task = f.prepare_manual_for("ja", "zh-cn");
    let result = f.write_result("translation.json", &f.result_value(&task));
    let target = translation::import_translation_result(
        &f.store,
        ImportTranslationResultInput {
            task_id: task.id,
            result_path: result.to_string_lossy().into_owned(),
        },
    )
    .unwrap()
    .subtitle_version;
    (f, source, target)
}

fn playback(f: &TranslationFixture) -> SubtitleVersion {
    subtitles::list_current_subtitle_versions(&f.store, &f.project_id)
        .unwrap()
        .into_iter()
        .find(|version| version.role == "translation")
        .unwrap()
}

fn export(
    f: &TranslationFixture,
    source: &SubtitleVersion,
    target: &SubtitleVersion,
    mode: SubtitleExportMode,
) -> Result<String, DeliveryError> {
    let result = delivery::export_subtitles(
        &f.store,
        ExportSubtitlesInput {
            project_id: f.project_id.clone(),
            source_version_id: (mode == SubtitleExportMode::Bilingual).then(|| source.id.clone()),
            translation_version_id: Some(target.id.clone()),
            confirm_version_selection: true,
            format: SubtitleExportFormat::Srt,
            mode,
            destination_directory: f
                .media_path
                .parent()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        },
    )?;
    Ok(fs::read_to_string(result.file_path)?)
}

fn learning_query(f: &TranslationFixture, current: &SubtitleVersion) -> serde_json::Value {
    let task = learning::prepare_learning_task(
        &f.store,
        PrepareLearningTaskInput {
            project_id: f.project_id.clone(),
            handoff_kind: "manual".to_owned(),
            source_segment_id: current.segments[0].id.clone(),
            selected_text: "駅前".to_owned(),
            selection_kind: "word".to_owned(),
            playback_position_ms: 500,
        },
    )
    .unwrap();
    let file = f
        .store
        .data_directory()
        .join("agent-tasks")
        .join(task.id)
        .join("input/query.json");
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

#[test]
fn timing_only_revisions_keep_bilingual_playback_learning_and_export_on_the_new_source() {
    let (f, old, target) = translated_v2();
    assert_eq!(playback(&f), target);
    let current = revise(&f, &old.id, 100, vec![]);
    let projected = playback(&f);
    let (_, lazy) =
        subtitles::playback::load(&f.store, &f.project_id, "zh-cn", Some(&current.id)).unwrap();
    assert_eq!(lazy.as_slice(), std::slice::from_ref(&projected));
    assert_eq!(projected.segments.len(), 2);
    for ((src, tr), saved) in current
        .segments
        .iter()
        .zip(&projected.segments)
        .zip(&target.segments)
    {
        assert_eq!(tr.source_segment_id.as_deref(), Some(src.id.as_str()));
        assert_ne!(src.id, src.lineage_id);
        assert_eq!(tr.start_ms, saved.start_ms);
        assert_eq!(tr.end_ms, saved.end_ms);
    }
    let bilingual = export(&f, &current, &target, SubtitleExportMode::Bilingual).unwrap();
    assert!(bilingual.contains("00:00:00,200 --> 00:00:01,400"));
    assert!(bilingual.contains("また明日、駅前で。\n明天还在车站前见。"));
    for (source, mode) in [
        (&old, SubtitleExportMode::Bilingual),
        (&current, SubtitleExportMode::Translation),
    ] {
        assert!(
            export(&f, source, &target, mode)
                .unwrap()
                .contains("00:00:00,100 --> 00:00:01,300")
        );
    }
    let saved = subtitles::get_subtitle_version(&f.store, &f.project_id, &target.id).unwrap();
    assert_eq!(saved, target);
    assert_eq!(
        translation::list_translation_tasks(&f.store, &f.project_id)
            .unwrap()
            .len(),
        1
    );
    let query = learning_query(&f, &current);
    assert_eq!(query["sourceSegmentId"], current.segments[0].id);
    assert_eq!(query["translatedSentence"], target.segments[0].text);
}

#[test]
fn changed_source_line_stays_unpaired_without_losing_unchanged_neighbors() {
    let (f, old, target) = translated_v2();
    let current = revise(
        &f,
        &old.id,
        100,
        vec![SubtitleSegmentEdit {
            segment_id: old.segments[0].id.clone(),
            text: Some("来週、駅前で。".to_owned()),
            issue_kind: None,
        }],
    );
    let projected = playback(&f);
    assert_eq!(projected.segments[0], target.segments[0]);
    assert_eq!(
        projected.segments[1].source_segment_id.as_deref(),
        Some(current.segments[1].id.as_str())
    );
    assert!(matches!(
        export(&f, &current, &target, SubtitleExportMode::Bilingual),
        Err(DeliveryError::InvalidExport(_))
    ));
    let query = learning_query(&f, &current);
    assert!(query["translatedSentence"].is_null());
}

#[test]
fn independent_target_timing_survives_source_revisions_and_still_blocks_bilingual_export() {
    let (f, old, target) = translated_v2();
    let shifted = revise(&f, &target.id, 200, vec![]);
    assert_eq!(playback(&f), shifted);
    assert!(matches!(
        export(&f, &old, &shifted, SubtitleExportMode::Bilingual),
        Err(DeliveryError::InvalidExport(_))
    ));
    let current = revise(&f, &old.id, 100, vec![]);
    assert_eq!(playback(&f), shifted);
    assert!(matches!(
        export(&f, &current, &shifted, SubtitleExportMode::Bilingual),
        Err(DeliveryError::InvalidExport(_))
    ));
}

#[test]
fn mismatched_media_lineage_or_ordinal_never_inherits_a_translation() {
    let (f, old, target) = translated_v2();
    let current = revise(&f, &old.id, 100, vec![]);
    let connection = f.store.connect().unwrap();
    assert_ne!(playback(&f), target);
    connection
        .execute(
            "UPDATE subtitle_versions SET media_sha256 = ?1 WHERE id = ?2",
            [&"b".repeat(64), &old.id],
        )
        .unwrap();
    assert_eq!(playback(&f), target);
    connection
        .execute(
            "UPDATE subtitle_versions SET media_sha256 = ?1 WHERE id = ?2",
            [&old.media_sha256, &old.id],
        )
        .unwrap();
    assert_ne!(playback(&f), target);
    connection
        .execute(
            "UPDATE subtitle_segments SET lineage_id = 'other' WHERE id = ?1",
            [&current.segments[0].id],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE subtitle_segments SET ordinal = 8 WHERE id = ?1",
            [&current.segments[1].id],
        )
        .unwrap();
    assert_eq!(playback(&f), target);
    assert!(matches!(
        export(&f, &current, &target, SubtitleExportMode::Bilingual),
        Err(DeliveryError::InvalidExport(_))
    ));
}
