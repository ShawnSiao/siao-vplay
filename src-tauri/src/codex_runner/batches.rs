use super::{
    BatchResult, BatchTranslation, CodexRunnerError, ProjectStore, RunnerSegment, StoredBatch,
    TranslationTask, now_ms, validate_batch_result,
};
use rusqlite::params;
use std::collections::BTreeSet;

#[derive(Debug)]
pub(super) struct BatchPlan {
    pub accepted: Vec<BatchTranslation>,
    pub pending: Vec<StoredBatch>,
    pub total: usize,
}

pub(super) fn load(
    store: &ProjectStore,
    task: &TranslationTask,
    segments: &[RunnerSegment],
) -> Result<BatchPlan, CodexRunnerError> {
    let ids = &task.authorized_segment_ids;
    if ids.is_empty()
        || segments.len() != task.segment_count
        || segments.iter().map(|s| &s.id).ne(ids)
        || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
    {
        return Err(CodexRunnerError::InvalidOutput(
            "任务包与已授权字幕不一致".into(),
        ));
    }

    let connection = store.connect()?;
    let mut statement = connection.prepare(
        "SELECT id, ordinal, status, segment_ids_json, result_json
         FROM agent_task_batches WHERE task_id = ?1 ORDER BY ordinal",
    )?;
    let mut rows = statement.query([&task.id])?;
    let mut accepted = Vec::new();
    let mut pending = Vec::new();
    let mut total = 0;
    let mut offset = 0;
    let mut discard_suffix = false;
    while let Some(row) = rows.next()? {
        let batch = StoredBatch {
            id: row.get(0)?,
            ordinal: usize::try_from(row.get::<_, i64>(1)?)
                .map_err(|_| CodexRunnerError::InvalidOutput("任务批次序号无效".into()))?,
            segment_ids: serde_json::from_str(&row.get::<_, String>(3)?)?,
        };
        let end = offset + batch.segment_ids.len();
        if batch.ordinal != total
            || batch.segment_ids.is_empty()
            || ids.get(offset..end) != Some(batch.segment_ids.as_slice())
        {
            return Err(CodexRunnerError::InvalidOutput(
                "任务批次字幕段范围无效".into(),
            ));
        }
        offset = end;
        total += 1;
        match row.get::<_, String>(2)?.as_str() {
            "completed" => {
                // Later prompts use earlier translations, so a gap invalidates the entire suffix.
                if pending.is_empty()
                    && let Some(raw) = row.get::<_, Option<String>>(4)?
                    && let Ok(result) = serde_json::from_str::<BatchResult>(&raw)
                    && validate_batch_result(task, &batch.segment_ids, &result).is_ok()
                {
                    accepted.extend(result.translations);
                    continue;
                }
                discard_suffix = true;
            }
            "queued" => {}
            _ => return Err(CodexRunnerError::InvalidOutput("任务批次状态不完整".into())),
        }
        pending.push(batch);
    }
    if offset != ids.len() {
        return Err(CodexRunnerError::InvalidOutput(
            "任务批次没有覆盖全部字幕段".into(),
        ));
    }
    if discard_suffix {
        connection.execute(
            "UPDATE agent_task_batches
             SET status = 'queued', result_json = NULL, started_at_ms = NULL,
                 completed_at_ms = NULL, updated_at_ms = ?3
             WHERE task_id = ?1 AND ordinal >= ?2 AND status = 'completed'",
            params![task.id, pending[0].ordinal as i64, now_ms()?],
        )?;
    }
    Ok(BatchPlan {
        accepted,
        pending,
        total,
    })
}
