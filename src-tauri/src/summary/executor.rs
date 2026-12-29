use std::{
    collections::{HashMap, HashSet},
    fs, thread,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::{
    ai::{
        providers::ProviderFailure,
        summary_provider::{self, SummaryProviderInput},
    },
    codex_runner,
    store::{ProjectStore, StoreError},
};

use super::{
    codex_executor, execution_prompts,
    model::{SummaryExecutionKind, SummaryResult, SummaryTask},
    result_repository::{ChunkCheckpoint, SummaryResultRepository},
    result_validation::{result_schema, validate_chunk_result, validate_final_result},
    task_repository::SummaryTaskRepository,
    verified_materials::{self, VerifiedFrame},
};

const REPORT_OUTPUT_TOKENS: u32 = 12_288;
const SYSTEM: &str = "只使用任务提供的授权材料。视频主张不等于外部事实。直接证据必须引用有效字幕 ID；无直接依据的内容只能标为 AI 推导或待外部验证。只返回符合 Schema 的 JSON。";

#[derive(Debug, thiserror::Error)]
pub(crate) enum SummaryExecutionError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("AI 服务调用失败：{message}")]
    Provider { code: &'static str, message: String },
    #[error("Codex 执行失败：{0}")]
    Codex(#[from] codex_runner::CodexRunnerError),
}

impl SummaryExecutionError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Store(StoreError::Validation(_)) => "summary_result_invalid",
            Self::Store(_) => "summary_store_failed",
            Self::Provider { code, .. } => code,
            Self::Codex(error) => error.code(),
        }
    }
}

pub(crate) fn start_or_resume(
    store: &ProjectStore,
    task_id: &str,
) -> Result<SummaryTask, StoreError> {
    let repository = SummaryTaskRepository::new(store);
    let task = repository.get(task_id)?;
    let project_operation = crate::project_operations::Operation::acquire(store, &task.project_id)?;
    let materials = verified_materials::load(store, &task)?;
    if repository.translation_is_active(&task.project_id)? {
        return Err(StoreError::Validation(
            "此视频正在翻译，完成或取消翻译后才能启动视频总结".to_owned(),
        ));
    }
    if !matches!(
        task.status.as_str(),
        "prepared" | "interrupted" | "failed" | "paused"
    ) && !(task.execution_kind == SummaryExecutionKind::Manual
        && task.status == "awaiting_external_result")
    {
        return Err(StoreError::Validation(format!(
            "总结任务当前状态不可启动：{}",
            task.status
        )));
    }
    repository.claim_for_execution(task_id)?;
    if task.execution_kind == SummaryExecutionKind::Manual {
        return resume_manual(store, &task, &materials).inspect_err(|error| {
            let _ = repository.fail(task_id, "summary_result_invalid", &error.to_string());
        });
    }
    launch_worker(store, task_id, project_operation, |worker| {
        thread::Builder::new().spawn(worker).map(|_| ())
    })?;
    repository.get(task_id)
}

fn launch_worker(
    store: &ProjectStore,
    task_id: &str,
    project_operation: crate::project_operations::Operation,
    spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
) -> Result<(), StoreError> {
    let worker_store = store.clone();
    let worker_task_id = task_id.to_owned();
    let launched = spawn(Box::new(move || {
        let _project_operation = project_operation;
        if let Err(error) = execute(&worker_store, &worker_task_id) {
            let repository = SummaryTaskRepository::new(&worker_store);
            if repository
                .get(&worker_task_id)
                .is_ok_and(|task| task.cancel_requested)
            {
                let _ = repository.finish_cancelled(&worker_task_id);
            } else {
                let _ = repository.fail(&worker_task_id, error.code(), &error.to_string());
            }
        }
    }));
    if let Err(error) = launched {
        let message = format!("无法启动总结任务，请稍后重试：{error}");
        SummaryTaskRepository::new(store).fail(task_id, "summary_worker_start_failed", &message)?;
        return Err(std::io::Error::new(error.kind(), message).into());
    }
    Ok(())
}

fn execute(store: &ProjectStore, task_id: &str) -> Result<(), SummaryExecutionError> {
    execute_with_request(store, task_id, run_request)
}

fn execute_with_request(store: &ProjectStore, task_id: &str, mut request: impl FnMut(
    &ProjectStore, &SummaryTask, &str, Option<&str>, Vec<VerifiedFrame>, String, u32,
) -> Result<String, SummaryExecutionError>) -> Result<(), SummaryExecutionError> {
    let tasks = SummaryTaskRepository::new(store);
    tasks.set_task_state(task_id, "running", "analyzing_chunks", 0.0)?;
    let mut task = tasks.get(task_id)?;
    let materials = verified_materials::load(store, &task)?;
    let by_id = materials
        .segments
        .iter()
        .map(|segment| (segment.id.clone(), segment))
        .collect::<HashMap<_, _>>();
    let cues = |ids: &[String]| ids.iter().map(|id| by_id[id]).collect::<Vec<_>>();
    let results = SummaryResultRepository::new(store);
    let mut candidates = results.reusable_chunks(task_id)?;
    let total = task.chunks.len();
    let direct_report = total == 1
        && task.execution_kind == SummaryExecutionKind::Api
        && !task.visual_material_authorized;
    let progress = total as f64 / (total + 1) as f64;
    let mut chunk_results = Vec::with_capacity(total);
    for chunk in &task.chunks {
        let images = materials
            .frames
            .iter()
            .filter(|frame| frame.metadata.ordinal == chunk.ordinal)
            .cloned()
            .collect::<Vec<_>>();
        let timestamps = images.iter().map(|frame| frame.metadata.timestamp_ms).collect();
        let body_ids = chunk.segment_ids.iter().cloned().collect();
        let validate = |result: &SummaryResult| validate_chunk_result(
            result, &body_ids, &chunk.context_segment_ids, &timestamps,
            task.playback_cutoff_ms, chunk.ordinal,
        );
        let saved = candidates.remove(&chunk.id).filter(|saved| validate(&saved.result).is_ok());
        let checkpoint = if let Some(saved) = saved {
            if chunk.status != "completed" {
                results.save_chunk(&chunk.id, &saved)?;
            }
            saved
        } else {
            results.begin_chunk(&chunk.id)?;
            let body = cues(&chunk.segment_ids);
            let prompt = if direct_report {
                execution_prompts::single_text_report(&task, &body)?
            } else {
                execution_prompts::chunk(&task, chunk.ordinal, &cues(&chunk.context_segment_ids), &body)?
            };
            let raw = request(
                store, &task, &format!("chunk-{}", chunk.ordinal), Some(&chunk.id),
                images, prompt, if direct_report { REPORT_OUTPUT_TOKENS } else { 4_096 },
            )?;
            if tasks.cancellation_requested(task_id)? {
                tasks.finish_cancelled(task_id)?;
                return Ok(());
            }
            let result = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
                .map_err(|error| StoreError::Validation(format!("分块结果 JSON 无效：{error}")))?;
            validate(&result)?;
            let generated = ChunkCheckpoint { result, direct_report };
            results.save_chunk(&chunk.id, &generated)?;
            generated
        };
        let report = checkpoint.result;
        if direct_report && checkpoint.direct_report
            && validate_report(&task, &materials, &report, !report.examples_and_scenarios.is_empty()).is_ok()
        {
            tasks.set_task_state(task_id, "validating", "validating", progress)?;
            results.save_summary(task_id, &report, false)?;
            return Ok(());
        }
        chunk_results.push(report);
        if chunk.status != "completed" && !direct_report {
            let progress = chunk_results.len() as f64 / (total + 1) as f64;
            tasks.set_task_state(task_id, "running", "analyzing_chunks", progress)?;
        }
    }
    task = tasks.get(task_id)?;
    let require_examples = chunk_results
        .iter()
        .any(|chunk| !chunk.examples_and_scenarios.is_empty());
    tasks.set_task_state(task_id, "validating", "synthesizing", progress)?;
    let final_prompt = execution_prompts::final_synthesis(&task, &chunk_results)?;
    let raw = request(
        store,
        &task,
        "final",
        None,
        Vec::new(),
        final_prompt,
        REPORT_OUTPUT_TOKENS,
    )?;
    if tasks.cancellation_requested(task_id)? {
        tasks.finish_cancelled(task_id)?;
        return Ok(());
    }
    let result: SummaryResult = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|error| StoreError::Validation(format!("最终总结 JSON 无效：{error}")))?;
    validate_report(&task, &materials, &result, require_examples)?;
    results.save_summary(task_id, &result, !materials.frames.is_empty())?;
    Ok(())
}

fn run_request(
    store: &ProjectStore,
    task: &SummaryTask,
    run_name: &str,
    chunk_id: Option<&str>,
    images: Vec<VerifiedFrame>,
    prompt: String,
    budget: u32,
) -> Result<String, SummaryExecutionError> {
    if crate::codex_task_state::cancellation_requested(store, &task.id)? {
        return Err(StoreError::Validation("总结任务已取消".to_owned()).into());
    }
    match task.execution_kind {
        SummaryExecutionKind::Api => run_api(store, task, chunk_id, images, prompt, budget),
        SummaryExecutionKind::Codex => {
            let directory = SummaryTaskRepository::new(store)
                .materials_directory(&task.id)
                .join("runs")
                .join(run_name);
            fs::create_dir_all(&directory).map_err(StoreError::from)?;
            let isolated_images = images
                .iter()
                .enumerate()
                .map(|(index, source)| {
                    let target = directory.join(format!("frame-{:03}.jpg", index + 1));
                    fs::write(&target, source.bytes.as_slice())?;
                    Ok(target)
                })
                .collect::<Result<Vec<_>, StoreError>>()?;
            Ok(codex_executor::invoke(
                store,
                &task.id,
                &directory,
                prompt,
                &result_schema(),
                &isolated_images,
            )?)
        }
        SummaryExecutionKind::Manual => {
            Err(StoreError::Validation("手动任务不应进入自动执行器".to_owned()).into())
        }
    }
}

fn run_api(
    store: &ProjectStore,
    task: &SummaryTask,
    chunk_id: Option<&str>,
    images: Vec<VerifiedFrame>,
    prompt: String,
    budget: u32,
) -> Result<String, SummaryExecutionError> {
    let service = task
        .service_config_id
        .as_deref()
        .ok_or_else(|| StoreError::Validation("总结任务缺少 AI 服务".to_owned()))?;
    let revision = task
        .service_revision
        .ok_or_else(|| StoreError::Validation("总结任务缺少服务版本".to_owned()))?;
    let model = task
        .model_id
        .as_deref()
        .ok_or_else(|| StoreError::Validation("总结任务缺少模型".to_owned()))?;
    let image_data_urls = images
        .iter()
        .map(|frame| {
            format!(
                "data:image/jpeg;base64,{}",
                STANDARD.encode(frame.bytes.as_slice())
            )
        })
        .collect::<Vec<_>>();
    let policy = super::retry_policy::load()?;
    let mut retry = 0;
    loop {
        let response = summary_provider::generate(
            SummaryProviderInput {
                retry: retry > 0,
                service_config_id: service,
                service_revision: revision,
                model_id: model,
                system: SYSTEM,
                prompt: prompt.clone(),
                schema_name: "video_summary",
                schema: result_schema(),
                max_output_tokens: budget,
                image_data_urls: image_data_urls.clone(),
            },
            store,
            &task.id,
        );
        match response {
            Ok(output) => return Ok(output.output_text),
            Err(failure) => {
                let Some(delay) = policy.delay_for(&failure.error, retry) else {
                    return Err(provider_error(failure));
                };
                if SummaryTaskRepository::new(store).cancellation_requested(&task.id)?
                {
                    return Err(StoreError::Validation("总结任务已请求取消".to_owned()).into());
                }
                retry += 1;
                if let Some(chunk_id) = chunk_id {
                    SummaryResultRepository::new(store).update_retry(
                        chunk_id,
                        retry as u8,
                        failure.error.code(),
                        &failure.error.to_string(),
                    )?;
                }
                policy.wait(delay, || {
                    SummaryTaskRepository::new(store).cancellation_requested(&task.id)
                })?;
            }
        }
    }
}

fn provider_error(failure: ProviderFailure) -> SummaryExecutionError {
    SummaryExecutionError::Provider {
        code: failure.error.code(),
        message: failure.error.to_string(),
    }
}

fn resume_manual(store: &ProjectStore, task: &SummaryTask, materials: &verified_materials::VerifiedMaterials) -> Result<SummaryTask, StoreError> {
    let repository = SummaryTaskRepository::new(store);
    let result_path = repository.materials_directory(&task.id).join("result.json");
    if !result_path.is_file() {
        repository.set_task_state(
            &task.id,
            "awaiting_external_result",
            "awaiting_external_result",
            task.progress,
        )?;
        return repository.get(&task.id);
    }
    repository.set_task_state(&task.id, "validating", "validating", task.progress)?;
    let result: SummaryResult = serde_json::from_slice(&fs::read(result_path)?)
        .map_err(|error| StoreError::Validation(format!("手动总结结果无效：{error}")))?;
    validate_report(task, materials, &result, false)?;
    SummaryResultRepository::new(store).save_summary(&task.id, &result, false)?;
    repository.get(&task.id)
}

fn validate_report(
    task: &SummaryTask,
    materials: &verified_materials::VerifiedMaterials,
    result: &SummaryResult,
    require_examples: bool,
) -> Result<(), StoreError> {
    let allowed = task
        .chunks
        .iter()
        .flat_map(|chunk| chunk.segment_ids.iter().cloned())
        .collect();
    let required_chunk_ids = task
        .chunks
        .iter()
        .map(|chunk| chunk.segment_ids.iter().cloned().collect())
        .collect::<Vec<HashSet<String>>>();
    validate_final_result(
        result,
        &allowed,
        &materials.frames.iter().map(|frame| frame.metadata.timestamp_ms).collect(),
        task.playback_cutoff_ms,
        &required_chunk_ids,
        require_examples,
        task.analysis_mode,
    )
}

#[cfg(test)]
#[path = "executor_tests.rs"]
mod tests;
