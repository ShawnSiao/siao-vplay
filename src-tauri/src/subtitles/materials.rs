use super::{SubtitleError, SubtitleSegment, read};
use crate::store::ProjectStore;
use rusqlite::{Connection, params};

pub(crate) struct Track {
    pub id: String,
    pub role: String,
    pub language_code: String,
    pub media_sha256: String,
}

pub(crate) fn current_tracks(
    db: &Connection,
    project_id: &str,
) -> Result<Vec<Track>, SubtitleError> {
    let mut query = db.prepare(concat!(
        "WITH current_tracks AS MATERIALIZED (",
        include_str!("current_tracks.sql"),
        ") SELECT v.id, t.role, v.language_code, v.media_sha256
           FROM current_tracks t CROSS JOIN subtitle_versions v
           WHERE v.id = t.current_version_id AND v.track_id = t.id AND v.project_id = t.project_id
           ORDER BY v.created_at_ms DESC, v.version_number DESC, v.id DESC"
    ))?;
    Ok(query
        .query_map([project_id], |row| {
            Ok(Track {
                id: row.get(0)?,
                role: row.get(1)?,
                language_code: row.get(2)?,
                media_sha256: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn summary(
    store: &ProjectStore,
    project_id: &str,
    cutoff_ms: Option<i64>,
) -> Result<Option<(Track, Vec<SubtitleSegment>)>, SubtitleError> {
    let db = store.connect()?;
    let snapshot = db.unchecked_transaction()?;
    let tracks = current_tracks(&snapshot, project_id)?;
    // Translation-only projects use the most recent current track.
    let Some(track) = tracks.into_iter().min_by_key(|v| v.role != "original") else {
        return Ok(None);
    };
    let segments = read::load_segments_until(&snapshot, &track.id, cutoff_ms)?;
    Ok(Some((track, segments)))
}

pub(crate) struct Line {
    pub id: String,
    pub ordinal: usize,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub translated_text: Option<String>,
}

pub(crate) struct Excerpt {
    pub source: Track,
    pub translation: Option<Track>,
    pub lines: Vec<Line>,
}

pub(crate) enum Scope<'a> {
    Sentence(&'a str),
    Scene {
        cutoff_ms: i64,
        window_start_ms: i64,
        limit: usize,
    },
}

pub(crate) fn excerpt(
    store: &ProjectStore,
    project_id: &str,
    scope: Scope<'_>,
) -> Result<Option<Excerpt>, SubtitleError> {
    let db = store.connect()?;
    let snapshot = db.unchecked_transaction()?;
    let mut tracks = current_tracks(&snapshot, project_id)?;
    let Some(index) = tracks.iter().position(|v| v.role == "original") else {
        return Ok(None);
    };
    let source = tracks.remove(index);
    let translation = tracks
        .into_iter()
        .find(|v| v.role == "translation" && v.language_code.eq_ignore_ascii_case("zh-cn"));
    let mut lines = read_lines(&snapshot, &source.id, scope)?;
    if let Some(target) = &translation {
        // Prefer an explicit link. A timing revision can only inherit matching text and lineage.
        let mut query = snapshot.prepare(concat!(
            include_str!("segment_pairs.sql"),
            " SELECT COALESCE(
                (SELECT text FROM subtitle_segments INDEXED BY subtitle_segments_source
                 WHERE source_segment_id = ?3 AND version_id = ?2 ORDER BY ordinal LIMIT 1),
                (SELECT text FROM segment_pairs
                 WHERE ordinal = ?4 AND previous_id <> source_id AND same_source_text AND compatible_timing)
             )"
        ))?;
        for line in &mut lines {
            line.translated_text = query.query_row(
                params![source.id, target.id, line.id, line.ordinal as i64],
                |row| row.get(0),
            )?;
        }
    }
    Ok(Some(Excerpt {
        source,
        translation,
        lines,
    }))
}

fn read_lines(
    db: &Connection,
    source_id: &str,
    scope: Scope<'_>,
) -> Result<Vec<Line>, SubtitleError> {
    let decode = |row: &rusqlite::Row<'_>| -> rusqlite::Result<Line> {
        Ok(Line {
            id: row.get(0)?,
            ordinal: read::ordinal(row.get(1)?, 1)?,
            start_ms: row.get(2)?,
            end_ms: row.get(3)?,
            text: row.get(4)?,
            translated_text: None,
        })
    };
    match scope {
        Scope::Sentence(id) => {
            let mut query = db.prepare(
                "SELECT id, ordinal, start_ms, end_ms, text FROM subtitle_segments
                 WHERE version_id = ?1 AND id = ?2",
            )?;
            Ok(query
                .query_map([source_id, id], decode)?
                .collect::<rusqlite::Result<_>>()?)
        }
        Scope::Scene {
            cutoff_ms,
            window_start_ms,
            limit,
        } => {
            let mut query = db.prepare(
                "SELECT id, ordinal, start_ms, end_ms, text FROM subtitle_segments
                 WHERE version_id = ?1 AND start_ms <= ?2 AND end_ms >= ?3
                 ORDER BY ordinal DESC LIMIT ?4",
            )?;
            let mut select = |start, count| {
                query
                    .query_map(params![source_id, cutoff_ms, start, count as i64], decode)?
                    .collect::<rusqlite::Result<Vec<_>>>()
            };
            let mut lines = select(window_start_ms, limit)?;
            if lines.is_empty() {
                // During long silences keep only the last line before the cutoff.
                lines = select(i64::MIN, 1)?;
            }
            lines.reverse();
            Ok(lines)
        }
    }
}
