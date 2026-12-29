use super::super::{
    AiError, connection,
    providers::GenerationInput,
    request_coordinator::global_request_coordinator,
    task_cancellation,
    task_persistence::AiTaskKind,
    task_types::AiTaskError,
    types::AiExecutionTarget,
    usage::{self, Activity},
};
use super::{
    policy,
    repository::{self, Receiver},
};
use crate::{
    agent_result,
    store::ProjectStore,
    translation::{self, TranslationTask},
    translation_dispatch,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, time::Duration};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResultEnvelope {
    protocol_version: String,
    task_id: String,
    source_version_id: String,
    target_language_code: String,
    translations: Vec<Item>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    segment_id: String,
    translated_text: String,
}

pub(super) fn run(store: &ProjectStore, id: &str, receiver: &Receiver) -> Result<(), AiTaskError> {
    let policy = policy::load()?;
    let cancelled = task_cancellation::for_task(store, id);
    run_with(store, id, |prompt, schema| {
        let _permit = global_request_coordinator()
            .acquire_summary_cancellable(&receiver.service_config_id, || cancelled())?
            .ok_or(AiError::Cancelled)?;
        let service = connection::resolve_execution(
            &AiExecutionTarget::Api {
                service_config_id: receiver.service_config_id.clone(),
                model_id: receiver.model_id.clone(),
            },
            Some(receiver.service_revision),
        )?;
        let output = usage::generate(
            store,
            Activity::Task(AiTaskKind::Translation),
            &service,
            &GenerationInput {
                model_id: receiver.model_id.clone(),
                system: policy.system.clone(),
                prompt: serde_json::to_string(prompt)?,
                schema_name: "subtitle_translation_batch".into(),
                schema: schema.clone(),
                image_data_urls: vec![],
                max_output_tokens: policy.max_output_tokens,
                timeout: Duration::from_secs(policy.timeout_seconds),
                cancellation: Some(cancelled.clone()),
            },
        )?;
        Ok(output.output_text)
    })
}

pub(super) fn run_with(
    store: &ProjectStore,
    id: &str,
    mut generate: impl FnMut(&Value, &Value) -> Result<String, AiTaskError>,
) -> Result<(), AiTaskError> {
    let task = translation::get_translation_task(store, id)?;
    let segments = repository::segments(store, id)?;
    let batches = repository::batches(store, id)?;
    if segments.len() != task.segment_count
        || batches.iter().any(|batch| batch.segment_ids.is_empty())
        || segments.iter().map(|segment| &segment.id).ne(&task.authorized_segment_ids)
        || batches.iter().flat_map(|batch| &batch.segment_ids).ne(&task.authorized_segment_ids)
    {
        return Err(repository::invalid("翻译批次没有完整覆盖已授权字幕"));
    }
    let policy = policy::load()?;
    let context: Value = translation_dispatch::read_json(store, id, "input/context.json")?;
    let glossary: Value = translation_dispatch::read_json(store, id, "input/glossary.json")?;
    let cancelled = task_cancellation::for_task(store, id);
    let mut accepted = Vec::with_capacity(task.segment_count);
    for (position, batch) in batches.iter().enumerate() {
        // Check before replay, before each request and again before applying the result.
        if (position == 0 || batch.result.is_none()) && cancelled()? {
            return Err(AiError::Cancelled.into());
        }
        if let Some(raw) = &batch.result {
            accepted.extend(validate(&task, &batch.segment_ids, raw)?.translations);
            continue;
        }
        translation::baseline::verify(store, &task)?;
        let start = accepted.len();
        let selected = &segments[start..start + batch.segment_ids.len()];
        let mut prompt = json!({"protocolVersion": task.protocol_version, "taskId": id,
            "sourceVersionId": task.source_version_id, "sourceLanguageCode": task.source_language_code,
            "targetLanguageCode": task.target_language_code, "segments": selected,
            "context": context, "glossary": glossary});
        let lines = previous_lines(&segments[..start], selected, &policy);
        if !lines.is_empty() {
            prompt["previousLines"] = json!(lines);
        }
        let raw = generate(&prompt, &schema(&task, &batch.segment_ids))?;
        let result = validate(&task, &batch.segment_ids, &raw)?;
        repository::save_batch(
            store,
            id,
            &batch.id,
            &result,
            (position + 1) as f64 / batches.len() as f64 * 0.9,
        )?;
        accepted.extend(result.translations);
    }
    if cancelled()? {
        return Err(AiError::Cancelled.into());
    }
    let result = ResultEnvelope {
        protocol_version: task.protocol_version,
        task_id: id.into(),
        source_version_id: task.source_version_id,
        target_language_code: task.target_language_code,
        translations: accepted,
    };
    translation::apply_api_result(store, id, &serde_json::to_string(&result)?)?;
    Ok(())
}

fn previous_lines<'a>(
    authorized_prefix: &'a [repository::Segment],
    current: &[repository::Segment],
    policy: &policy::Policy,
) -> Vec<&'a str> {
    let used = current.iter().map(|line| line.text.chars().count()).sum();
    let mut remaining = policy.max_source_characters_per_batch
        .saturating_sub(used)
        .min(policy.max_context_characters);
    let mut lines = Vec::new();
    for line in authorized_prefix.iter().rev().take(policy.max_context_segments) {
        let Some(rest) = remaining.checked_sub(line.text.chars().count()) else { break };
        remaining = rest;
        lines.push(line.text.as_str());
    }
    lines.reverse();
    lines
}

#[test]
fn context_is_a_complete_suffix_within_both_character_budgets() {
    let line = |text: &str| repository::Segment {
        id: text.to_owned(), text: text.to_owned(), start_ms: 0, end_ms: 1,
    };
    let prefix = [line("一"), line("二三"), line("四五六")];
    let mut policy = policy::load().unwrap();
    policy.max_source_characters_per_batch = 12;
    for cap in 0..=12 {
        policy.max_context_characters = cap;
        for used in 1..=12 {
            let current = [line(&"字".repeat(used))];
            let lines = previous_lines(&prefix, &current, &policy);
            let expected = match cap.min(12 - used) {
                0..=2 => vec![],
                3..=4 => vec!["四五六"],
                _ => vec!["二三", "四五六"],
            };
            assert_eq!(lines, expected);
        }
    }
}

fn validate(
    task: &TranslationTask,
    ids: &[String],
    raw: &str,
) -> Result<ResultEnvelope, AiTaskError> {
    let normalized = agent_result::normalize_external_result(raw)
        .map_err(|message| repository::invalid(&message))?;
    let result: ResultEnvelope = serde_json::from_str(&normalized)
        .map_err(|error| repository::invalid(&format!("翻译批次 JSON 无效：{error}")))?;
    if result.protocol_version != task.protocol_version
        || result.task_id != task.id
        || result.source_version_id != task.source_version_id
        || result.target_language_code != task.target_language_code
    {
        return Err(repository::invalid("翻译批次的任务、版本或目标语言不匹配"));
    }
    let returned = result
        .translations
        .iter()
        .map(|item| &item.segment_id)
        .collect::<BTreeSet<_>>();
    if result.translations.len() != ids.len()
        || returned.len() != ids.len()
        || returned != ids.iter().collect()
    {
        return Err(repository::invalid("翻译批次缺行、重复或包含未授权字幕"));
    }
    if result.translations.iter().any(|item| {
        item.translated_text.trim().is_empty()
            || item.translated_text.chars().count() > 4000
            || item
                .translated_text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    }) {
        return Err(repository::invalid(
            "翻译批次包含空文本、超长文本或非法控制字符",
        ));
    }
    Ok(result)
}

fn schema(task: &TranslationTask, ids: &[String]) -> Value {
    json!({"type": "object", "additionalProperties": false,
    "required": ["protocolVersion", "taskId", "sourceVersionId", "targetLanguageCode", "translations"],
    "properties": {
        "protocolVersion": {"type": "string", "enum": [task.protocol_version]},
        "taskId": {"type": "string", "enum": [task.id]},
        "sourceVersionId": {"type": "string", "enum": [task.source_version_id]},
        "targetLanguageCode": {"type": "string", "enum": [task.target_language_code]},
        "translations": {"type": "array", "minItems": ids.len(), "maxItems": ids.len(), "items": {
            "type": "object", "additionalProperties": false, "required": ["segmentId", "translatedText"],
            "properties": {"segmentId": {"type": "string", "enum": ids}, "translatedText": {"type": "string", "minLength": 1, "maxLength": 4000}}
        }}
    }})
}
