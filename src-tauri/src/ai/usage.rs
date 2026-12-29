use super::{
    providers::{self, GenerationInput, ProviderFailure, ProviderOutput},
    task_persistence::AiTaskKind,
    types::{AiProtocol, ResolvedAiService},
};
use crate::store::{ProjectStore, StoreError};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::Value;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub(crate) struct TokenUsage {
    input: Option<u32>,
    output: Option<u32>,
    cached: Option<u32>,
}

impl TokenUsage {
    pub(crate) fn read(protocol: AiProtocol, payload: &Value) -> Option<Self> {
        let usage = payload.get(match protocol {
            AiProtocol::GeminiGenerateContent => "usageMetadata",
            _ => "usage",
        })?;
        let count = |path: &str| u32::try_from(usage.pointer(path)?.as_u64()?).ok();
        let tokens = match protocol {
            AiProtocol::OpenaiResponses => Self {
                input: count("/input_tokens"),
                output: count("/output_tokens"),
                cached: count("/input_tokens_details/cached_tokens"),
            },
            AiProtocol::OpenaiChatCompletions => Self {
                input: count("/prompt_tokens"),
                output: count("/completion_tokens"),
                cached: count("/prompt_tokens_details/cached_tokens")
                    .or_else(|| count("/prompt_cache_hit_tokens")),
            },
            AiProtocol::GeminiGenerateContent => Self {
                input: count("/promptTokenCount"),
                output: count("/candidatesTokenCount").and_then(|output| {
                    if usage.get("thoughtsTokenCount").is_some() {
                        output.checked_add(count("/thoughtsTokenCount")?)
                    } else {
                        Some(output)
                    }
                }),
                cached: count("/cachedContentTokenCount"),
            },
            AiProtocol::AnthropicMessages => {
                // Anthropic reports uncached input, cache writes and cache reads separately.
                let cached = count("/cache_read_input_tokens");
                let input = count("/input_tokens").and_then(|uncached| {
                    if usage.get("cache_read_input_tokens").is_none()
                        && usage.get("cache_creation_input_tokens").is_none()
                    {
                        Some(uncached)
                    } else {
                        uncached
                            .checked_add(cached?)?
                            .checked_add(count("/cache_creation_input_tokens")?)
                    }
                });
                Self {
                    input,
                    output: count("/output_tokens"),
                    cached,
                }
            }
        };
        (tokens != Self::default()).then_some(tokens)
    }
}

pub(super) enum Activity {
    Task(AiTaskKind),
    Summary { retry: bool },
}

impl Activity {
    fn kind(&self) -> &'static str {
        match self {
            Self::Task(AiTaskKind::Translation) => "translation",
            Self::Task(AiTaskKind::Explanation) => "explanation",
            Self::Task(AiTaskKind::Learning) => "learning",
            Self::Summary { .. } => "summary",
        }
    }
}

pub(super) fn generate(
    store: &ProjectStore,
    activity: Activity,
    service: &ResolvedAiService,
    input: &GenerationInput,
) -> Result<ProviderOutput, ProviderFailure> {
    let started = Instant::now();
    let result = providers::generate(service, input);
    let elapsed_ms = started.elapsed().as_millis() as i64;
    if let Some(id) = service.service_config_id.as_deref() {
        let usage = match &result {
            Ok(output) => output.usage,
            Err(failure) => failure.usage,
        }
        .unwrap_or_default();
        // Statistics must never trigger a repeat of an already issued model request.
        let _ = record(
            store,
            id,
            &input.model_id,
            activity,
            elapsed_ms,
            result.is_err(),
            usage,
        );
    }
    result
}

pub(crate) fn migrate(connection: &mut Connection, timestamp: i64) -> Result<(), StoreError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE ai_service_usage (
            service_id TEXT NOT NULL, model_id TEXT NOT NULL, activity TEXT NOT NULL,
            attempts INTEGER NOT NULL, failures INTEGER NOT NULL,
            retries INTEGER NOT NULL, elapsed_ms INTEGER NOT NULL,
            input_tokens INTEGER NOT NULL, input_reports INTEGER NOT NULL,
            output_tokens INTEGER NOT NULL, output_reports INTEGER NOT NULL,
            cached_tokens INTEGER NOT NULL, cached_reports INTEGER NOT NULL,
            PRIMARY KEY(service_id, model_id, activity)
        ) WITHOUT ROWID;",
    )?;
    transaction.execute(
        "INSERT INTO schema_migrations(version, applied_at_ms) VALUES (22, ?1)",
        [timestamp],
    )?;
    transaction.commit()?;
    Ok(())
}

fn record(
    store: &ProjectStore,
    service_id: &str,
    model_id: &str,
    activity: Activity,
    elapsed_ms: i64,
    failed: bool,
    usage: TokenUsage,
) -> Result<(), StoreError> {
    store.connect()?.execute(
        "INSERT INTO ai_service_usage (
            service_id, model_id, activity, attempts, failures, retries, elapsed_ms,
            input_tokens, input_reports, output_tokens, output_reports, cached_tokens, cached_reports
         ) VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6,
            COALESCE(?7,0), ?7 IS NOT NULL, COALESCE(?8,0), ?8 IS NOT NULL,
            COALESCE(?9,0), ?9 IS NOT NULL)
         ON CONFLICT(service_id, model_id, activity) DO UPDATE SET
            attempts = attempts + 1, failures = failures + excluded.failures,
            retries = retries + excluded.retries, elapsed_ms = elapsed_ms + excluded.elapsed_ms,
            input_tokens = input_tokens + excluded.input_tokens,
            input_reports = input_reports + excluded.input_reports,
            output_tokens = output_tokens + excluded.output_tokens,
            output_reports = output_reports + excluded.output_reports,
            cached_tokens = cached_tokens + excluded.cached_tokens,
            cached_reports = cached_reports + excluded.cached_reports",
        params![service_id, model_id, activity.kind(), failed,
            matches!(activity, Activity::Summary { retry: true }), elapsed_ms,
            usage.input, usage.output, usage.cached],
    )?;
    Ok(())
}

pub(super) fn read(store: &ProjectStore, service_id: &str) -> Result<AiServiceUsage, StoreError> {
    let connection = store.connect()?;
    let mut statement = connection.prepare(
        "SELECT model_id, activity, attempts, failures, retries, elapsed_ms,
                input_tokens, input_reports, output_tokens, output_reports, cached_tokens, cached_reports
           FROM ai_service_usage WHERE service_id = ?1 ORDER BY model_id, activity",
    )?;
    let entries = statement
        .query_map([service_id], |row| {
            Ok(UsageEntry {
                model_id: row.get(0)?,
                activity: row.get(1)?,
                attempts: row.get(2)?,
                failures: row.get(3)?,
                retries: row.get(4)?,
                elapsed_ms: row.get(5)?,
                input: ReportedTokens {
                    tokens: row.get(6)?,
                    reports: row.get(7)?,
                },
                output: ReportedTokens {
                    tokens: row.get(8)?,
                    reports: row.get(9)?,
                },
                cached: ReportedTokens {
                    tokens: row.get(10)?,
                    reports: row.get(11)?,
                },
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(AiServiceUsage { entries })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct AiServiceUsage {
    entries: Vec<UsageEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct UsageEntry {
    model_id: String,
    activity: String,
    #[cfg_attr(test, schemars(range(min = 1, max = 9007199254740991_i64)))]
    attempts: i64,
    #[cfg_attr(test, schemars(range(min = 0, max = 9007199254740991_i64)))]
    failures: i64,
    #[cfg_attr(test, schemars(range(min = 0, max = 9007199254740991_i64)))]
    retries: i64,
    #[cfg_attr(test, schemars(range(min = 0, max = 9007199254740991_i64)))]
    elapsed_ms: i64,
    input: ReportedTokens,
    output: ReportedTokens,
    cached: ReportedTokens,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct ReportedTokens {
    #[cfg_attr(test, schemars(range(min = 0, max = 9007199254740991_i64)))]
    tokens: i64,
    #[cfg_attr(test, schemars(range(min = 0, max = 9007199254740991_i64)))]
    reports: i64,
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
