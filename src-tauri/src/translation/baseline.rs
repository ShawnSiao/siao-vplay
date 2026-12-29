use super::{ProjectStore, TranslationError, TranslationTask};
use rusqlite::{OptionalExtension, params};

/// Avoid spending a request on work that cannot be applied. The write transaction
/// still checks its own snapshot after the provider returns.
pub(crate) fn verify(store: &ProjectStore, task: &TranslationTask) -> Result<(), TranslationError> {
    let (revision, source, target, media, expected_media) = store
        .connect()?
        .query_row(
            "SELECT p.revision, original.current_version_id, target.current_version_id,
                    m.source_sha256, t.expected_media_sha256
             FROM agent_tasks t
             JOIN projects p ON p.id = t.project_id
             LEFT JOIN media_sources m ON m.project_id = p.id AND m.is_primary = 1
             LEFT JOIN subtitle_tracks original
               ON original.project_id = p.id AND original.role = 'original'
             LEFT JOIN subtitle_tracks target
               ON target.project_id = p.id AND target.role = 'translation'
              AND target.language_code = t.target_language_code
             WHERE t.id = ?1 AND p.id = ?2",
            params![task.id, task.project_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?
        .ok_or(TranslationError::ProjectChanged)?;
    if revision != task.expected_project_revision
        || source.as_deref() != Some(task.source_version_id.as_str())
        || target != task.base_translation_version_id
    {
        return Err(TranslationError::ProjectChanged);
    }
    if media
        .as_deref()
        .is_none_or(|v| !v.eq_ignore_ascii_case(&expected_media))
    {
        return Err(TranslationError::MediaChanged);
    }
    Ok(())
}
