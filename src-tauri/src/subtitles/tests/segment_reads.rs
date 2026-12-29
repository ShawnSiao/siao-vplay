use super::super::read::{SEGMENT_QUERY, load_segments};
use super::*;

#[test]
fn long_track_query_uses_both_ordinal_indexes() {
    let (_dir, store, _, original) = create_store_with_subtitles();
    let db = store.connect().unwrap();
    let mut plan = db
        .prepare(&format!("EXPLAIN QUERY PLAN {SEGMENT_QUERY}"))
        .unwrap();
    let steps = plan
        .query_map(params![original.id, None::<i64>], |row| row.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    for (table, key) in [("s", "version_id"), ("w", "segment_id")] {
        assert!(
            steps
                .iter()
                .any(|step| step.contains(&format!("SEARCH {table} "))
                    && step.contains(&format!("{key}=?"))),
            "{steps:?}"
        );
    }
}

#[test]
fn word_timings_stay_with_their_own_segment_and_version_in_ordinal_order() {
    let (_dir, store, _, original) = create_store_with_subtitles();
    let db = store.connect().unwrap();
    let id = &original.id;
    db.execute(
        "INSERT INTO subtitle_segments (id, version_id, ordinal, start_ms, end_ms, text)
         VALUES ('last', ?1, 27, 4000, 5000, 'last line')",
        [id],
    )
    .unwrap();
    for (segment, count) in [(&original.segments[0].id[..], 3), ("last", 2)] {
        for ordinal in (1..=count).rev() {
            db.execute(
                "INSERT INTO subtitle_words (id, segment_id, ordinal, start_ms, end_ms, text, confidence)
                 VALUES (?1, ?2, ?3, 5, 42, ?1, ?4)",
                params![format!("{segment}.{ordinal}"), segment, ordinal, (ordinal == 2).then_some(0.9)],
            ).unwrap();
        }
    }
    let rows = load_segments(&db, id).unwrap();
    assert_eq!(rows.len(), 3);
    for (segment, len) in rows.iter().zip([3, 0, 2]) {
        assert_eq!(segment.words.len(), len);
        for (i, word) in segment.words.iter().enumerate() {
            assert_eq!(word.ordinal, i + 1);
            assert_eq!(word.text, format!("{}.{}", segment.id, i + 1));
            assert_eq!(word.confidence, (i == 1).then_some(0.9));
            assert_eq!((word.start_ms, word.end_ms), (5, 42));
        }
    }
    assert!(load_segments(&db, "unknown").unwrap().is_empty());
}

#[test]
#[ignore = "synthetic 1,500-segment tracks, run explicitly with --ignored --nocapture"]
fn benchmark_long_subtitle_tracks() {
    let (_dir, store, _, original) = create_store_with_subtitles();
    let db = store.connect().unwrap();
    db.execute(
        "INSERT INTO subtitle_versions (id, track_id, project_id, version_number, status, source_kind,
           source_label, source_sha256, media_sha256, language_code, project_revision, preflight_json, created_at_ms)
         SELECT 'second', track_id, project_id, 2, status, source_kind, source_label, source_sha256,
           media_sha256, language_code, project_revision, preflight_json, created_at_ms
         FROM subtitle_versions WHERE id = ?1", [&original.id],
    ).unwrap();
    for (version, start) in [(original.id.as_str(), 3), ("second", 1)] {
        db.execute(
            "WITH RECURSIVE lines(n) AS (SELECT ?2 UNION ALL SELECT n+1 FROM lines WHERE n < 1500)
             INSERT INTO subtitle_segments (id, version_id, ordinal, start_ms, end_ms, text)
             SELECT ?1 || '-' || n, ?1, n, n*3000, n*3000+2800, 'A short test sentence.' FROM lines",
            params![version, start],
        ).unwrap();
    }
    db.execute(
        "WITH RECURSIVE tokens(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM tokens WHERE n < 10)
         INSERT INTO subtitle_words (id, segment_id, ordinal, start_ms, end_ms, text, confidence)
         SELECT s.id || '-' || n, s.id, n, s.start_ms+n*50, s.start_ms+n*50+40, 'word', 0.9
         FROM subtitle_segments s CROSS JOIN tokens WHERE s.version_id=?1",
        [&original.id],
    )
    .unwrap();
    let read = || {
        (
            load_segments(&db, &original.id).unwrap(),
            load_segments(&db, "second").unwrap(),
        )
    };
    let expected = read();
    assert_eq!((expected.0.len(), expected.1.len()), (1500, 1500));
    assert!(expected.0.iter().all(|s| s.words.len() == 10));
    assert!(expected.1.iter().all(|s| s.words.is_empty()));
    let mut times = Vec::new();
    for _ in 0..21 {
        let t = std::time::Instant::now();
        let got = read();
        times.push(t.elapsed().as_micros());
        assert_eq!(expected, got);
    }
    times.sort_unstable();
    println!(
        "3000 segments, 15000 words, 21 warm reads, p50={} us, p95={} us",
        times[10], times[19]
    );
}
