use super::*;
use crate::ai::{
    providers::test_support::{mock_service, serve_once},
    types::AiProviderId,
};
use serde_json::json;

#[test]
fn normalizes_all_protocols_without_double_counting_cached_tokens() {
    use AiProtocol::*;
    let examples = [
        (
            OpenaiResponses,
            json!({"usage":{"input_tokens":30,"output_tokens":6,
            "input_tokens_details":{"cached_tokens":10}}}),
        ),
        (
            OpenaiChatCompletions,
            json!({"usage":{"prompt_tokens":30,"completion_tokens":6,
            "prompt_tokens_details":{"cached_tokens":10}, "prompt_cache_hit_tokens":10}}),
        ),
        (
            OpenaiChatCompletions,
            json!({"usage":{"prompt_tokens":30,"completion_tokens":6,
            "prompt_cache_hit_tokens":10}}),
        ),
        (
            GeminiGenerateContent,
            json!({"usageMetadata":{"promptTokenCount":30,
            "candidatesTokenCount":4,"thoughtsTokenCount":2,"cachedContentTokenCount":10}}),
        ),
        (
            AnthropicMessages,
            json!({"usage":{"input_tokens":16,"output_tokens":6,
            "cache_read_input_tokens":10,"cache_creation_input_tokens":4}}),
        ),
    ];
    for (protocol, payload) in examples {
        assert_eq!(
            TokenUsage::read(protocol, &payload),
            Some(TokenUsage {
                input: Some(30),
                output: Some(6),
                cached: Some(10)
            })
        );
    }
}

#[test]
fn unknown_or_invalid_counts_do_not_turn_into_zero_or_leak_provider_fields() {
    let protocol = AiProtocol::OpenaiResponses;
    for payload in [
        json!({}),
        json!({"usage":null}),
        json!({"usage":{"total_tokens":15}}),
        json!({"usage":{"input_tokens":-2,"output_tokens":"bad"}}),
        json!({"usage":{"input_tokens":u64::MAX,"output_tokens":1.5}}),
    ] {
        assert_eq!(TokenUsage::read(protocol, &payload), None);
    }
    let payload = json!({"usage":{"input_tokens":0,"unknown":"private subtitle"}});
    let tokens = TokenUsage::read(protocol, &payload).unwrap();
    assert_eq!(
        serde_json::to_value(tokens).unwrap(),
        json!({"input":0,"output":null,"cached":null})
    );
}

fn summary_request(
    store: &ProjectStore,
    status: u16,
    body: &'static str,
    retry: bool,
) -> Result<ProviderOutput, ProviderFailure> {
    let server = serve_once(status, body);
    let mut service = mock_service(
        AiProviderId::Deepseek,
        AiProtocol::OpenaiChatCompletions,
        &server.url,
    );
    service.service_config_id = Some("service".into());
    let result = generate(
        store,
        Activity::Summary { retry },
        &service,
        &server.generation_input(),
    );
    assert!(server.finish().contains("POST /chat/completions"));
    result
}

#[test]
fn aggregates_only_attempts_for_the_requested_service_model_and_activity_after_upgrade() {
    let fixture = crate::understanding::test_fixture::Fixture::new();
    fixture
        .store
        .connect()
        .unwrap()
        .execute_batch(
            "DROP TABLE ai_service_usage; DELETE FROM schema_migrations WHERE version = 22;",
        )
        .unwrap();
    let path = fixture.store.database_path();
    let upgraded = ProjectStore::open(path).unwrap();
    assert!(upgraded.get_project(&fixture.project_id).is_ok());
    assert!(read(&upgraded, "service").unwrap().entries.is_empty());
    assert!(summary_request(&upgraded, 429, r#"{"error":"secret"}"#, false).is_err());
    summary_request(&upgraded,200,r#"{"choices":[{"message":{"content":"summary body"}}],"usage":{"prompt_tokens":30,"completion_tokens":6,"private":"secret"}}"#,true).unwrap();
    record(
        &upgraded,
        "service",
        "test-model",
        Activity::Summary { retry: false },
        70,
        false,
        TokenUsage {
            input: Some(5),
            output: None,
            cached: Some(0),
        },
    )
    .unwrap();
    for (service, model) in [
        ("service", "test-model"),
        ("service", "other-model"),
        ("other", "test-model"),
    ] {
        record(
            &upgraded,
            service,
            model,
            Activity::Task(AiTaskKind::Translation),
            10,
            false,
            TokenUsage::default(),
        )
        .unwrap();
    }
    let reopened = ProjectStore::open(path).unwrap();
    let usage = read(&reopened, "service").unwrap();
    assert_eq!(usage.entries.len(), 3);
    assert_eq!(read(&reopened, "other").unwrap().entries.len(), 1);
    let row = usage
        .entries
        .iter()
        .find(|row| row.activity == "summary")
        .unwrap();
    assert_eq!((row.attempts, row.failures, row.retries), (3, 1, 1));
    assert!(row.elapsed_ms >= 70);
    assert_eq!((row.input.tokens, row.input.reports), (35, 2));
    assert_eq!((row.output.tokens, row.output.reports), (6, 1));
    assert_eq!((row.cached.tokens, row.cached.reports), (0, 1));
    let encoded = serde_json::to_string(&usage).unwrap();
    for private in [
        "summary body",
        "secret",
        "test-key",
        "固定测试内容",
        "127.0.0.1",
    ] {
        assert!(!encoded.contains(private));
    }
}

#[test]
fn statistics_write_failure_never_discards_the_provider_response() {
    let fixture = crate::understanding::test_fixture::Fixture::new();
    fixture
        .store
        .connect()
        .unwrap()
        .execute_batch("DROP TABLE ai_service_usage")
        .unwrap();
    let response = summary_request(
        &fixture.store,
        200,
        r#"{"choices":[{"message":{"content":"already paid"}}]}"#,
        false,
    )
    .unwrap();
    assert_eq!(response.output_text, "already paid");
}
