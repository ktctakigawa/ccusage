#[cfg(test)]
mod tests {
    use crate::*;
    use ccusage_core::cli::AgentReportKind;
    use ccusage_core::{TimestampMs, TokenUsageRaw};
    use std::sync::Arc;

    fn entry() -> LoadedEntry {
        let timestamp = TimestampMs::from_millis(1_786_909_042_123);
        LoadedEntry {
            usage: TokenUsageRaw {
                input_tokens: 100,
                output_tokens: 10,
                cache_creation_input_tokens: 15,
                cache_read_input_tokens: 250,
                speed: None,
                cache_creation: None,
            },
            message_id: Some("assistant-1".to_string()),
            version: None,
            recorded_cost: None,
            timestamp,
            date: ccusage_core::cli::IsoDate::parse("2026-08-16").unwrap(),
            project: Arc::from("devin"),
            session_id: Arc::from("session-1"),
            project_path: Arc::from("/workspace/project"),
            cost: 0.0,
            extra_total_tokens: 0,
            credits: None,
            message_count: None,
            model: Some("swe-2-1-max".to_string()),
            usage_limit_reset_time: None,
            missing_pricing_model: None,
            stored_cost: None,
            estimated_pricing: false,
        }
    }

    #[test]
    fn reports_daily_and_session_totals() {
        let entries = [entry()];
        let daily = ccusage_adapter_common::source::EntrySource::summarize(
            &crate::SOURCE,
            &entries,
            ccusage_adapter_common::source::SummaryKind::for_report(
                AgentReportKind::Daily,
                ccusage_core::cli::WeekDay::Monday,
            ),
        )
        .unwrap();
        let report = ccusage_adapter_common::source::EntrySource::report_json(
            &crate::SOURCE,
            &daily,
            AgentReportKind::Daily,
        );
        assert_eq!(report["daily"][0]["totalTokens"], 375);
        assert_eq!(report["totals"]["totalTokens"], 375);

        let sessions = ccusage_adapter_common::source::EntrySource::summarize(
            &crate::SOURCE,
            &entries,
            ccusage_adapter_common::source::SummaryKind::for_report(
                AgentReportKind::Session,
                ccusage_core::cli::WeekDay::Monday,
            ),
        )
        .unwrap();
        assert_eq!(sessions[0].session_id.as_deref(), Some("session-1"));
        assert_eq!(
            sessions[0].project_path.as_deref(),
            Some("/workspace/project")
        );
    }
}
