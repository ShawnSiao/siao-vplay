WITH segment_pairs AS (
    SELECT src.id AS source_id, src.start_ms, src.end_ms, src.ordinal,
           tr.id AS translation_id, tr.source_segment_id AS previous_id,
           COALESCE(tr.lineage_id, tr.id) AS translation_lineage,
           tr.text, tr.issue_kind,
           prev.text = src.text AS same_source_text,
           ((tr.start_ms = prev.start_ms AND tr.end_ms = prev.end_ms)
             OR (tr.start_ms = src.start_ms AND tr.end_ms = src.end_ms)) AS compatible_timing
    FROM subtitle_segments tr
    JOIN subtitle_segments prev ON prev.id = tr.source_segment_id
    JOIN subtitle_segments src ON src.version_id = ?1 AND src.ordinal = tr.ordinal
    JOIN subtitle_versions original ON original.id = src.version_id
    JOIN subtitle_versions prior ON prior.id = prev.version_id
    JOIN subtitle_versions target ON target.id = tr.version_id
    WHERE tr.version_id = ?2 AND prev.ordinal = src.ordinal
      AND COALESCE(prev.lineage_id, prev.id) = COALESCE(src.lineage_id, src.id)
      AND prior.track_id = original.track_id
      AND prior.project_id = original.project_id AND target.project_id = original.project_id
      AND prior.media_sha256 = original.media_sha256
      AND target.media_sha256 = original.media_sha256
)
