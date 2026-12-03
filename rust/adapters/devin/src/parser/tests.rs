use super::*;

fn row(chat_message: &str) -> DevinUsageRow {
    DevinUsageRow {
        session_id: Some("session-1".to_string()),
        chat_message: Some(chat_message.to_string()),
        row_created_at: Some(1_786_909_042),
        session_model: Some("fallback-model".to_string()),
        working_directory: Some("/workspace/project".to_string()),
    }
}

fn convert(
    row: DevinUsageRow,
) -> std::result::Result<Option<(String, LoadedEntry)>, RowRejection> {
    row_to_entry(
        row,
        &JiffTimeZone::UTC,
        CostMode::Display,
        PriceTable::Display,
    )
}

#[test]
fn maps_assistant_metrics_without_subtracting_cache_read() {
    let (id, entry) = convert(row(r#"{
            "role":"assistant",
            "message_id":"assistant-1",
            "metadata":{
                "created_at":"2026-08-16T19:37:22.123456789Z",
                "generation_model":"swe-2-1-max",
                "metrics":{
                    "input_tokens":100,
                    "output_tokens":10,
                    "cache_read_tokens":250,
                    "cache_creation_tokens":15,
                    "context_input_tokens":350
                }
            }
        }"#))
    .unwrap()
    .expect("row has usage");

    assert_eq!(id, "assistant-1");
    assert_eq!(entry.usage.input_tokens, 100);
    assert_eq!(entry.usage.output_tokens, 10);
    assert_eq!(entry.usage.cache_read_input_tokens, 250);
    assert_eq!(entry.usage.cache_creation_input_tokens, 15);
    assert_eq!(total_usage_tokens(entry.usage), 375);
    assert_eq!(entry.model.as_deref(), Some("swe-2-1-max"));
    assert_eq!(entry.session_id.as_ref(), "session-1");
    assert_eq!(entry.project_path.as_ref(), "/workspace/project");
    assert_eq!(entry.timestamp.as_millis(), 1_786_909_042_123);
}

#[test]
fn falls_back_to_session_model_and_row_timestamp() {
    let (_, entry) = convert(row(r#"{
            "role":"assistant",
            "message_id":"assistant-1",
            "metadata":{"metrics":{"input_tokens":1,"output_tokens":2}}
        }"#))
    .unwrap()
    .expect("row has usage");

    assert_eq!(entry.model.as_deref(), Some("fallback-model"));
    assert_eq!(entry.timestamp.as_millis(), 1_786_909_042_000);
}

#[test]
fn falls_back_to_unknown_model_and_project_defaults() {
    let mut fallback = row(r#"{
            "role":"assistant",
            "message_id":"assistant-1",
            "metadata":{"metrics":{"input_tokens":1,"output_tokens":2}}
        }"#);
    fallback.session_model = Some("  ".to_string());
    fallback.working_directory = None;
    let (_, entry) = convert(fallback).unwrap().expect("row has usage");

    assert_eq!(entry.model.as_deref(), Some("unknown"));
    assert_eq!(entry.project_path.as_ref(), "Devin CLI");
}

#[test]
fn skips_non_assistant_zero_token_and_non_json_rows() {
    for json in [
        r#"{"role":"user","message_id":"user-1"}"#,
        r#"{"role":"assistant","message_id":"assistant-1","metadata":{"metrics":{"output_tokens":0}}}"#,
        r#"{"role":"assistant","message_id":"assistant-1","metadata":{"metrics":{"input_tokens":null,"output_tokens":0,"cache_read_tokens":null,"cache_creation_tokens":null}}}"#,
    ] {
        assert!(convert(row(json)).unwrap().is_none());
    }
    let mut plain = row("plain text content");
    plain.chat_message = Some("not a serialized message".to_string());
    assert!(convert(plain).unwrap().is_none());
}

#[test]
fn zero_token_rows_skip_silently_even_without_message_id() {
    assert!(
        convert(row(
            r#"{"role":"assistant","metadata":{"metrics":{"output_tokens":0}}}"#,
        ))
        .unwrap()
        .is_none()
    );
}

#[test]
fn rejects_missing_identity_invalid_json_and_invalid_embedded_timestamp() {
    assert_eq!(
        convert(row(
            r#"{"role":"assistant","metadata":{"metrics":{"input_tokens":1}}}"#
        ))
        .unwrap_err(),
        RowRejection::Identity
    );
    assert_eq!(
        convert(row(r#"{"role":"assistant","message_id":"broken""#)).unwrap_err(),
        RowRejection::Json
    );
    assert_eq!(
        convert(row(
            r#"{"role":"assistant","message_id":"assistant-1","metadata":{"created_at":"not a timestamp","metrics":{"input_tokens":1}}}"#,
        ))
        .unwrap_err(),
        RowRejection::Timestamp
    );
}
