-- Checkpoints belong to this task. Cross-task reuse is limited to an earlier,
-- text-only API summary with a pinned model and the same prompt snapshot.
WITH previous AS (
    SELECT prior.id
    FROM summary_tasks AS target
    JOIN summary_tasks AS prior ON prior.project_id = target.project_id
    WHERE target.id = ?1
      AND target.scope = 'current_progress' AND prior.scope = target.scope
      AND prior.playback_cutoff_ms < target.playback_cutoff_ms
      AND prior.status = 'completed'
      AND prior.visual_material_authorized = 0 AND target.visual_material_authorized = 0
      AND prior.subtitle_version_id = target.subtitle_version_id
      AND prior.analysis_mode = target.analysis_mode
      AND prior.prompt_snapshot_sha256 = target.prompt_snapshot_sha256
      AND prior.prompt_snapshot_json = target.prompt_snapshot_json
      AND target.execution_kind = 'api' AND prior.execution_kind = target.execution_kind
      AND prior.service_config_id = target.service_config_id
      AND prior.service_revision = target.service_revision
      AND prior.provider_id = target.provider_id
      AND prior.model_id = target.model_id
    ORDER BY prior.playback_cutoff_ms DESC, prior.created_at_ms DESC
    LIMIT 1
)
SELECT target.id, saved.result_json, saved.result_sha256
FROM summary_chunks AS target
JOIN summary_chunks AS saved
  ON saved.task_id = CASE WHEN target.status = 'completed' THEN target.task_id
                          ELSE (SELECT id FROM previous) END
 AND saved.ordinal = target.ordinal
 AND saved.material_sha256 = target.material_sha256
 AND saved.segment_ids_json = target.segment_ids_json
 AND saved.context_segment_ids_json = target.context_segment_ids_json
WHERE target.task_id = ?1 AND saved.status = 'completed'
