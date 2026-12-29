use super::{SubtitleError, SubtitleSegment, SubtitleVersion, SubtitleWord};
use crate::store::ProjectStore;

pub(super) const SEGMENT_QUERY: &str =
    "SELECT s.id, COALESCE(s.lineage_id, s.id), s.source_segment_id, s.ordinal,
            s.start_ms, s.end_ms, s.text, s.confidence, s.issue_kind,
            w.ordinal, w.start_ms, w.end_ms, w.text, w.confidence
     FROM subtitle_segments s
     LEFT JOIN subtitle_words w ON w.segment_id = s.id
     WHERE s.version_id = ?1 AND (?2 IS NULL OR s.start_ms <= ?2)
     ORDER BY s.ordinal, w.ordinal";

pub(super) fn ordinal(value: i64, column: usize) -> rusqlite::Result<usize> {
    usize::try_from(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Integer,
            Box::new(error),
        )
    })
}

pub(super) fn load_segments(
    connection: &rusqlite::Connection,
    version_id: &str,
) -> Result<Vec<SubtitleSegment>, SubtitleError> {
    load_segments_until(connection, version_id, None)
}

pub(super) fn load_segments_until(
    connection: &rusqlite::Connection,
    version_id: &str,
    cutoff_ms: Option<i64>,
) -> Result<Vec<SubtitleSegment>, SubtitleError> {
    let mut statement = connection.prepare_cached(SEGMENT_QUERY)?;
    let mut rows = statement.query(rusqlite::params![version_id, cutoff_ms])?;
    let mut segments: Vec<SubtitleSegment> = Vec::new();
    while let Some(row) = rows.next()? {
        // Ordinals are unique within a version but need not be contiguous.
        let index = ordinal(row.get(3)?, 3)?;
        if segments.last().is_none_or(|s| s.ordinal != index) {
            segments.push(SubtitleSegment {
                id: row.get(0)?,
                lineage_id: row.get(1)?,
                source_segment_id: row.get(2)?,
                ordinal: index,
                start_ms: row.get(4)?,
                end_ms: row.get(5)?,
                text: row.get(6)?,
                confidence: row.get(7)?,
                issue_kind: row.get(8)?,
                words: Vec::new(),
            });
        }
        if let Some(word_index) = row.get::<_, Option<i64>>(9)? {
            let segment = segments.last_mut().expect("current subtitle segment");
            segment.words.push(SubtitleWord {
                ordinal: ordinal(word_index, 9)?,
                start_ms: row.get(10)?,
                end_ms: row.get(11)?,
                text: row.get(12)?,
                confidence: row.get(13)?,
            });
        }
    }
    Ok(segments)
}

pub fn list_subtitle_versions(
    store: &ProjectStore,
    project_id: &str,
) -> Result<Vec<SubtitleVersion>, SubtitleError> {
    read_versions(store, project_id, Selection::All)
}

pub fn get_subtitle_version(
    store: &ProjectStore,
    project_id: &str,
    version_id: &str,
) -> Result<SubtitleVersion, SubtitleError> {
    read_versions(store, project_id, Selection::Version(version_id))?
        .into_iter()
        .next()
        .ok_or_else(|| SubtitleError::VersionNotFound(version_id.to_owned()))
}

pub fn list_current_subtitle_versions(
    store: &ProjectStore,
    project_id: &str,
) -> Result<Vec<SubtitleVersion>, SubtitleError> {
    read_versions(store, project_id, Selection::Current)
}

#[derive(Clone, Copy)]
pub(super) enum Selection<'a> {
    All,
    Current,
    Version(&'a str),
}

fn read_versions(
    store: &ProjectStore,
    project_id: &str,
    selection: Selection<'_>,
) -> Result<Vec<SubtitleVersion>, SubtitleError> {
    let project = store.get_project(project_id)?;
    let connection = store.connect()?;
    let snapshot = connection.unchecked_transaction()?;
    let mut versions = read_bodies(&snapshot, &project.id, selection)?;
    if matches!(selection, Selection::Current) {
        align_translations(&snapshot, &mut versions)?;
    }
    Ok(versions)
}

pub(super) fn align_translations(
    connection: &rusqlite::Connection,
    versions: &mut [SubtitleVersion],
) -> Result<(), SubtitleError> {
    let Some(index) = versions.iter().position(|v| v.role == "original") else {
        return Ok(());
    };
    let (before, rest) = versions.split_at_mut(index);
    let (source, after) = rest.split_first_mut().unwrap();
    for translation in before
        .iter_mut()
        .chain(after)
        .filter(|v| v.role == "translation")
    {
        if !super::alignment::has_direct_references(source, translation) {
            super::align_current_translation(connection, &source.id, translation)?;
        }
    }
    Ok(())
}

pub(super) fn read_bodies(
    connection: &rusqlite::Connection,
    project_id: &str,
    selection: Selection<'_>,
) -> Result<Vec<SubtitleVersion>, SubtitleError> {
    let query = version_query(selection);
    let mut statement = connection.prepare(&query)?;
    let mut arguments = vec![project_id];
    if let Selection::Version(id) = selection {
        arguments.push(id);
    }
    let rows = statement
        .query_map(rusqlite::params_from_iter(arguments), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, String>(10)?,
                row.get::<_, i64>(11)?,
                row.get::<_, String>(12)?,
                row.get::<_, Option<String>>(13)?,
                row.get::<_, Option<String>>(14)?,
                row.get::<_, i64>(15)?,
                row.get::<_, bool>(16)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    rows.into_iter()
        .map(|row| {
            let preflight = serde_json::from_str(&row.12)?;
            let segments = load_segments(connection, &row.0)?;
            Ok(SubtitleVersion {
                id: row.0,
                track_id: row.1,
                project_id: row.2,
                role: row.3,
                version_number: row.4,
                status: row.5,
                source_kind: row.6,
                source_label: row.7,
                source_sha256: row.8,
                media_sha256: row.9,
                language_code: row.10,
                project_revision: row.11,
                parent_version_id: row.13,
                source_task_id: row.14,
                preflight,
                created_at_ms: row.15,
                is_current: row.16,
                segments,
            })
        })
        .collect()
}

pub(super) fn version_query(selection: Selection<'_>) -> String {
    // Both role branches use project indexes before looking up their current versions.
    let prefix = if matches!(selection, Selection::Current) {
        format!(
            "WITH current_tracks AS MATERIALIZED ({})",
            include_str!("current_tracks.sql")
        )
    } else {
        String::new()
    };
    let source = match selection {
        Selection::Current => {
            "FROM current_tracks t CROSS JOIN subtitle_versions v
            WHERE t.project_id = ?1 AND v.id = t.current_version_id
              AND v.track_id = t.id AND v.project_id = t.project_id"
        }
        Selection::All => {
            "FROM subtitle_versions v JOIN subtitle_tracks t ON t.id = v.track_id
            WHERE v.project_id = ?1"
        }
        Selection::Version(_) => {
            "FROM subtitle_versions v JOIN subtitle_tracks t ON t.id = v.track_id
            WHERE v.project_id = ?1 AND v.id = ?2"
        }
    };
    format!(
        "{prefix} SELECT
            v.id, v.track_id, v.project_id, t.role, v.version_number, v.status,
            v.source_kind, v.source_label, v.source_sha256, v.media_sha256,
            v.language_code, v.project_revision, v.preflight_json,
            v.parent_version_id, v.source_task_id, v.created_at_ms,
            CASE WHEN t.current_version_id = v.id THEN 1 ELSE 0 END
         {source}
         ORDER BY v.created_at_ms DESC, v.version_number DESC, v.id DESC"
    )
}
