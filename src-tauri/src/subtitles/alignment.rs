use rusqlite::{Connection, params};

use super::{SubtitleError, SubtitleVersion};
use crate::store::ProjectStore;

enum Alignment {
    Playback,
    BilingualExport,
}

pub(super) fn has_direct_references(
    source: &SubtitleVersion,
    translation: &SubtitleVersion,
) -> bool {
    translation
        .segments
        .iter()
        .enumerate()
        .all(|(index, target)| {
            target.source_segment_id.as_deref().is_none_or(|id| {
                source
                    .segments
                    .get(index)
                    .is_some_and(|segment| segment.id == id)
            })
        })
}

pub(crate) fn align_current_translation(
    connection: &Connection,
    source_id: &str,
    translation: &mut SubtitleVersion,
) -> Result<(), SubtitleError> {
    align(connection, source_id, translation, Alignment::Playback)
}

pub(crate) fn align_for_bilingual_export(
    store: &ProjectStore,
    source: &SubtitleVersion,
    translation: &mut SubtitleVersion,
) -> Result<(), SubtitleError> {
    if !source.is_current || !translation.is_current || has_direct_references(source, translation) {
        return Ok(());
    }
    let connection = store.connect()?;
    align(
        &connection,
        &source.id,
        translation,
        Alignment::BilingualExport,
    )
}

fn align(
    connection: &Connection,
    source_id: &str,
    translation: &mut SubtitleVersion,
    view: Alignment,
) -> Result<(), SubtitleError> {
    if !translation.is_current
        || translation.role != "translation"
        || translation.segments.is_empty()
    {
        return Ok(());
    }
    let mut query = connection.prepare_cached(concat!(
        include_str!("segment_pairs.sql"),
        " SELECT ordinal, translation_id, source_id, start_ms, end_ms
          FROM segment_pairs
          WHERE previous_id <> source_id AND same_source_text AND compatible_timing
          ORDER BY ordinal"
    ))?;
    let mut rows = query.query(params![source_id, translation.id])?;
    // Ordinals are unique per version, but gaps and changed lines are valid.
    let mut segments = translation.segments.iter_mut();
    while let Some(row) = rows.next()? {
        let ordinal = super::read::ordinal(row.get(0)?, 0)?;
        let Some(target) = segments.find(|segment| segment.ordinal >= ordinal) else {
            break;
        };
        if target.id != row.get::<_, String>(1)? {
            continue;
        }
        target.source_segment_id = Some(row.get(2)?);
        // Playback uses the source clock for bilingual cues and the saved clock for
        // translation-only cues. Only the confirmed bilingual export needs both clocks aligned.
        if matches!(view, Alignment::BilingualExport) {
            target.start_ms = row.get(3)?;
            target.end_ms = row.get(4)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/alignment.rs"]
mod tests;
