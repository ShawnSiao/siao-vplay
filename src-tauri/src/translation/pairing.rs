use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};
use uuid::Uuid;

use super::{
    OutputTranslationSegment, ProjectStore, SourceSubtitle, TaskSegment, TranslationError,
    TranslationTask,
};

struct PriorTranslation {
    lineage_id: String,
    text: String,
    issue_kind: Option<String>,
    same_source_text: bool,
    compatible_timing: bool,
}

// An ordinal locates a candidate, but only the same original lineage may carry edits forward.
// A source-only time shift follows the new source. Never silently undo an independent target shift.
fn pairs(
    connection: &Connection,
    source: &SourceSubtitle,
    base_id: Option<&str>,
    partial: bool,
    selected: impl Fn(&str) -> bool,
) -> Result<HashMap<String, PriorTranslation>, TranslationError> {
    let Some(base_id) = base_id else {
        return if partial {
            Err(TranslationError::MissingTranslationSubtitle)
        } else {
            Ok(HashMap::new())
        };
    };
    let mut query = connection.prepare(concat!(
        include_str!("../subtitles/segment_pairs.sql"),
        " SELECT source_id, translation_lineage, text, issue_kind, same_source_text,
                 compatible_timing FROM segment_pairs"
    ))?;
    let matched = query
        .query_map(params![source.id, base_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                PriorTranslation {
                    lineage_id: row.get(1)?,
                    text: row.get(2)?,
                    issue_kind: row.get(3)?,
                    same_source_text: row.get(4)?,
                    compatible_timing: row.get(5)?,
                },
            ))
        })?
        .collect::<Result<HashMap<_, _>, _>>()?;
    if partial {
        for (index, segment) in source.segments.iter().enumerate() {
            let Some(prior) = matched.get(&segment.id) else {
                return Err(TranslationError::InvalidSelection(
                    "当前译文与原文来源不一致，请恢复匹配的字幕版本或重新翻译整轨".into(),
                ));
            };
            if !selected(&segment.id) {
                if !prior.same_source_text {
                    return Err(TranslationError::InvalidSelection(format!(
                        "第 {} 条原文也已修改，请一并勾选后重译",
                        index + 1
                    )));
                }
                if !prior.compatible_timing {
                    return Err(TranslationError::InvalidSelection(
                        "译文时间已单独调整，请先对齐两轨时间或重新翻译整轨".into(),
                    ));
                }
            }
        }
    }
    Ok(matched)
}

pub(super) fn select(
    connection: &Connection,
    source: &mut SourceSubtitle,
    requested: &[String],
    base_id: Option<&str>,
) -> Result<(), TranslationError> {
    if requested.is_empty() {
        return Ok(());
    }
    let requested = requested.iter().map(String::as_str).collect::<HashSet<_>>();
    if requested.len() < source.segments.len() {
        pairs(connection, source, base_id, true, |id| {
            requested.contains(id)
        })?;
    }
    source
        .segments
        .retain(|s| requested.contains(s.id.as_str()));
    if source.segments.len() != requested.len() {
        return Err(TranslationError::InvalidSelection(
            "部分字幕段不属于当前原文版本".into(),
        ));
    }
    Ok(())
}

pub(super) fn merge(
    store: &ProjectStore,
    source: &SourceSubtitle,
    task: &TranslationTask,
    translations: Vec<(TaskSegment, String)>,
) -> Result<Vec<OutputTranslationSegment>, TranslationError> {
    let mut fresh = translations
        .into_iter()
        .map(|(segment, text)| (segment.id, text))
        .collect::<HashMap<_, _>>();
    let connection = store.connect()?;
    let mut matched = pairs(
        &connection,
        source,
        task.base_translation_version_id.as_deref(),
        fresh.len() < source.segments.len(),
        |id| fresh.contains_key(id),
    )?;
    source
        .segments
        .iter()
        .map(|segment| {
            let prior = matched.remove(&segment.id);
            let text = fresh
                .remove(&segment.id)
                .or_else(|| prior.as_ref().map(|s| s.text.clone()))
                .ok_or(TranslationError::ProjectChanged)?;
            let (lineage_id, issue_kind) = prior
                .map(|s| (s.lineage_id, s.issue_kind))
                .unwrap_or_else(|| (Uuid::new_v4().to_string(), None));
            Ok(OutputTranslationSegment {
                lineage_id,
                issue_kind,
                text,
                source_segment_id: segment.id.clone(),
                ordinal: segment.ordinal,
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
