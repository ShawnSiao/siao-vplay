use super::{
    SubtitleError, SubtitleVersion, align_current_translation,
    metadata::{SubtitleTrackRole, SubtitleVersionMetadata, read_metadata_selection},
    read::{Selection, align_translations, read_bodies},
};
use crate::{commands::CommandError, store::ProjectStore};
use tauri::State;

// The inventory and the selected bodies must describe the same SQLite snapshot.
type PlaybackSubtitles = (Vec<SubtitleVersionMetadata>, Vec<SubtitleVersion>);

pub(super) fn load(
    store: &ProjectStore,
    project_id: &str,
    language: &str,
    known_original_id: Option<&str>,
) -> Result<PlaybackSubtitles, SubtitleError> {
    let project = store.get_project(project_id)?;
    let connection = store.connect()?;
    let snapshot = connection.unchecked_transaction()?;
    let tracks = read_metadata_selection(&snapshot, &project.id, None, true)?;
    let original = tracks
        .iter()
        .find(|v| matches!(v.role, SubtitleTrackRole::Original));
    let translation = tracks
        .iter()
        .filter(|v| matches!(v.role, SubtitleTrackRole::Translation))
        .min_by_key(|v| {
            if v.language_code.eq_ignore_ascii_case(language) {
                0
            } else if v.language_code.eq_ignore_ascii_case("zh-cn") {
                1
            } else {
                2
            }
        });
    let mut versions = Vec::with_capacity(2);
    let read = |track: &SubtitleVersionMetadata| {
        read_bodies(&snapshot, &project.id, Selection::Version(&track.id))
    };
    if let Some(id) = known_original_id {
        if original.is_none_or(|v| v.id != id) {
            return Err(SubtitleError::VersionNotFound(id.to_owned()));
        }
    } else if let Some(track) = original {
        versions.extend(read(track)?);
    }
    if let Some(track) = translation {
        versions.extend(read(track)?);
        if let Some(id) = known_original_id {
            if let Some(body) = versions.first_mut() {
                align_current_translation(&snapshot, id, body)?;
            }
        } else {
            align_translations(&snapshot, &mut versions)?;
        }
    }
    Ok((tracks, versions))
}

#[tauri::command]
pub async fn get_playback_subtitles(
    store: State<'_, ProjectStore>,
    project_id: String,
    language: String,
    known_original_id: Option<String>,
) -> Result<PlaybackSubtitles, CommandError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        load(&store, &project_id, &language, known_original_id.as_deref())
            .map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::background_task_failed)?
}
