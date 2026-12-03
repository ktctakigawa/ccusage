use std::sync::Arc;

use ccusage_core::{
    cost::{EntryPricing, PriceTable, UsageGranularity, price_entry},
    pricing::MatchKind,
};
use jiff::tz::TimeZone as JiffTimeZone;
use serde::Deserialize;

use crate::{LoadedEntry, TimestampMs, TokenUsageRaw, cli::CostMode, date_at, total_usage_tokens};

pub(super) struct DevinUsageRow {
    pub(super) session_id: Option<String>,
    pub(super) chat_message: Option<String>,
    pub(super) row_created_at: Option<i64>,
    pub(super) session_model: Option<String>,
    pub(super) working_directory: Option<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum RowRejection {
    Json,
    Identity,
    Timestamp,
}

#[derive(Deserialize)]
struct ChatMessage<'a> {
    #[serde(borrow)]
    role: Option<&'a str>,
    #[serde(borrow)]
    message_id: Option<&'a str>,
    #[serde(borrow)]
    metadata: Option<ChatMetadata<'a>>,
}

#[derive(Deserialize, Clone, Copy)]
struct ChatMetadata<'a> {
    #[serde(borrow)]
    created_at: Option<&'a str>,
    #[serde(borrow)]
    generation_model: Option<&'a str>,
    metrics: Option<ChatMetrics>,
}

#[derive(Deserialize, Clone, Copy)]
struct ChatMetrics {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_creation_tokens: Option<u64>,
}

pub(super) fn row_to_entry(
    row: DevinUsageRow,
    tz: &JiffTimeZone,
    mode: CostMode,
    pricing: PriceTable<'_>,
) -> std::result::Result<Option<(String, LoadedEntry)>, RowRejection> {
    let chat_message = row.chat_message.as_deref().unwrap_or_default();
    if !chat_message.trim_start().starts_with('{') {
        return Ok(None);
    }
    let message: ChatMessage<'_> =
        serde_json::from_str(chat_message).map_err(|_| RowRejection::Json)?;
    if message.role != Some("assistant") {
        return Ok(None);
    }
    let metadata = message.metadata;
    let metrics = metadata.as_ref().and_then(|metadata| metadata.metrics);
    let usage = TokenUsageRaw {
        input_tokens: metrics
            .and_then(|metrics| metrics.input_tokens)
            .unwrap_or(0),
        output_tokens: metrics
            .and_then(|metrics| metrics.output_tokens)
            .unwrap_or(0),
        cache_creation_input_tokens: metrics
            .and_then(|metrics| metrics.cache_creation_tokens)
            .unwrap_or(0),
        cache_read_input_tokens: metrics
            .and_then(|metrics| metrics.cache_read_tokens)
            .unwrap_or(0),
        speed: None,
        cache_creation: None,
    };
    if total_usage_tokens(usage) == 0 {
        return Ok(None);
    }
    let Some(message_id) = non_blank(message.message_id) else {
        return Err(RowRejection::Identity);
    };

    let timestamp = match metadata.and_then(|metadata| metadata.created_at) {
        Some(created_at) => created_at
            .parse::<jiff::Timestamp>()
            .ok()
            .map(|timestamp| TimestampMs::from_millis(timestamp.as_millisecond()))
            .ok_or(RowRejection::Timestamp)?,
        None => row
            .row_created_at
            .filter(|created_at| *created_at > 0)
            .and_then(|created_at| created_at.checked_mul(1000))
            .map(TimestampMs::from_millis)
            .ok_or(RowRejection::Timestamp)?,
    };

    let session_model = non_blank(row.session_model.as_deref());
    let raw_model = non_blank(metadata.and_then(|metadata| metadata.generation_model))
        .or(session_model)
        .unwrap_or("unknown")
        .trim()
        .to_string();
    let lower_model = raw_model.to_ascii_lowercase();
    let candidate_names = if lower_model == raw_model {
        vec![raw_model.clone()]
    } else {
        vec![raw_model.clone(), lower_model]
    };
    let candidates: Vec<_> = candidate_names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                name.as_str(),
                if index == 0 {
                    MatchKind::Exact
                } else {
                    MatchKind::Fuzzy
                },
            )
        })
        .collect();
    let priced = price_entry(
        EntryPricing {
            granularity: UsageGranularity::Request,
            usage,
            reasoning_tokens: 0,
            reported_model: Some(&raw_model),
            candidates: &candidates,
            stored_cost: None,
            timestamp: Some(timestamp),
        },
        pricing,
    );
    let cost = priced.cost;
    let estimated_pricing = priced.estimated;
    let missing_pricing = priced.missing_pricing;
    let missing_pricing_model = (mode != CostMode::Display && missing_pricing)
        .then(|| ccusage_core::model_aliases::resolve_model_name(&raw_model).into_owned());

    let session_id = non_blank(row.session_id.as_deref()).unwrap_or("unknown");
    let project_path = non_blank(row.working_directory.as_deref()).unwrap_or("Devin CLI");
    let message_id = message_id.to_string();
    Ok(Some((
        message_id.clone(),
        LoadedEntry {
            usage,
            message_id: Some(message_id),
            version: None,
            recorded_cost: None,
            date: date_at(timestamp, tz),
            timestamp,
            project: Arc::from("devin"),
            session_id: Arc::from(session_id),
            project_path: Arc::from(project_path),
            cost,
            extra_total_tokens: 0,
            credits: None,
            message_count: None,
            model: Some(raw_model),
            usage_limit_reset_time: None,
            missing_pricing_model,
            estimated_pricing,
            stored_cost: None,
        },
    )))
}

fn non_blank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests;
