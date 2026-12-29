use super::current_track_tests::{add_translation, seed_multilingual};
use super::*;
use crate::understanding_v2::{CONTEXT_WINDOW_MS, MAX_CONTEXT_SEGMENTS, select_context_segments};
use materials::{Scope, excerpt, summary};

fn scene(cutoff_ms: i64) -> Scope<'static> {
    Scope::Scene {
        cutoff_ms,
        window_start_ms: cutoff_ms.saturating_sub(CONTEXT_WINDOW_MS),
        limit: MAX_CONTEXT_SEGMENTS,
    }
}

#[test]
fn scene_matches_full_reader_across_cutoffs_gaps_and_non_contiguous_ordinals() {
    let (_dir, store, project, original) = create_store_with_subtitles();
    seed_multilingual(&store, &project, &original);
    let db = store.connect().unwrap();
    db.execute(
        "UPDATE subtitle_segments SET ordinal = ordinal + 5000 WHERE ordinal >= 90",
        [],
    )
    .unwrap();
    let all = list_current_subtitle_versions(&store, &project).unwrap();
    let src = all.iter().find(|v| v.id == original.id).unwrap();
    let zh = all.iter().find(|v| v.id == "zh-cn").unwrap();
    for ms in [
        -1, 0, 1_699, 1_700, 200_000, 6_000_000, 6_181_250, 6_181_251, 7_000_000,
    ] {
        let expected = select_context_segments(&src.segments, ms);
        let actual = excerpt(&store, &project, scene(ms)).unwrap().unwrap();
        assert_eq!(actual.source.id, src.id);
        assert_eq!(actual.translation.unwrap().id, zh.id);
        assert_eq!(actual.lines.len(), expected.len());
        for (a, b) in actual.lines.iter().zip(expected) {
            assert_eq!(
                (&a.id, a.ordinal, a.start_ms, a.end_ms, &a.text),
                (&b.id, b.ordinal, b.start_ms, b.end_ms, &b.text)
            );
            let translated = zh
                .segments
                .iter()
                .find(|s| s.source_segment_id.as_ref() == Some(&b.id))
                .unwrap();
            assert_eq!(a.translated_text.as_ref(), Some(&translated.text));
        }
    }
}

#[test]
fn scoped_reads_skip_unrelated_bodies_and_never_substitute_another_language() {
    let (_dir, store, project, original) = create_store_with_subtitles();
    add_translation(&store, &project, &original.id, "ja", "ja");
    let db = store.connect().unwrap();
    db.execute(
        "UPDATE subtitle_versions SET preflight_json='broken' WHERE id='ja'",
        [],
    )
    .unwrap();
    db.execute(
        "UPDATE subtitle_segments SET text=X'FF' WHERE id=?1",
        [&original.segments[1].id],
    )
    .unwrap();
    let id = &original.segments[0].id;
    for scope in [Scope::Sentence(id), scene(1_699)] {
        let selected = excerpt(&store, &project, scope).unwrap().unwrap();
        assert!(selected.translation.is_none());
        assert_eq!(selected.lines.len(), 1);
        assert_eq!(&selected.lines[0].id, id);
        assert!(selected.lines[0].translated_text.is_none());
    }
    let (_, past) = summary(&store, &project, Some(1_699)).unwrap().unwrap();
    assert_eq!(past, original.segments[..1]);
    assert!(summary(&store, &project, None).is_err());
    assert!(excerpt(&store, &project, scene(1_700)).is_err());
    assert!(
        excerpt(&store, &project, Scope::Sentence("missing"))
            .unwrap()
            .unwrap()
            .lines
            .is_empty()
    );
}

#[test]
fn only_summary_can_use_a_translation_without_a_current_original() {
    let (_dir, store, project, original) = create_store_with_subtitles();
    add_translation(&store, &project, &original.id, "ja", "ja");
    add_translation(&store, &project, &original.id, "ko", "ko");
    let db = store.connect().unwrap();
    db.execute(
        "UPDATE subtitle_versions SET created_at_ms=created_at_ms+1 WHERE id='ja'",
        [],
    )
    .unwrap();
    assert_eq!(
        summary(&store, &project, None).unwrap().unwrap().0.id,
        original.id
    );
    db.execute(
        "UPDATE subtitle_tracks SET current_version_id=NULL WHERE role='original'",
        [],
    )
    .unwrap();
    assert_eq!(summary(&store, &project, None).unwrap().unwrap().0.id, "ja");
    assert!(excerpt(&store, &project, scene(9_000)).unwrap().is_none());
}

#[test]
#[ignore = "synthetic scoped AI material reads on six 3000-line tracks"]
fn benchmark_material_reads() {
    fn measure<T>(label: &str, read: impl Fn() -> T) {
        use std::time::Instant;
        read();
        let mut elapsed = [0.0; 20];
        for sample in &mut elapsed {
            let start = Instant::now();
            let result = read();
            *sample = start.elapsed().as_secs_f64() * 1000.0;
            std::hint::black_box(result);
        }
        elapsed.sort_by(f64::total_cmp);
        println!(
            "{label}: median {:.3} ms, p95 {:.3} ms (20 reads)",
            (elapsed[9] + elapsed[10]) / 2.0,
            elapsed[18]
        );
    }
    let (_dir, store, project, original) = create_store_with_subtitles();
    seed_multilingual(&store, &project, &original);
    measure("all bodies", || {
        list_current_subtitle_versions(&store, &project).unwrap()
    });
    measure("single sentence", || {
        let data = excerpt(&store, &project, Scope::Sentence("original-2900"))
            .unwrap()
            .unwrap();
        assert!(data.lines[0].translated_text.is_some());
        data
    });
    measure("scene", || {
        let data = excerpt(&store, &project, scene(5_800_000))
            .unwrap()
            .unwrap();
        assert_eq!(data.lines.len(), MAX_CONTEXT_SEGMENTS);
        data
    });
    measure("first minute summary", || {
        summary(&store, &project, Some(60_000)).unwrap().unwrap()
    });
    measure("full summary", || {
        summary(&store, &project, None).unwrap().unwrap()
    });
}
