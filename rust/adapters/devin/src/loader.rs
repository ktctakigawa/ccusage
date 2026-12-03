use std::{collections::HashSet, path::PathBuf};

use ccusage_adapter_common::{
    SqliteStage,
    dedupe::dedupe_first_wins,
    source::LoadContext,
    sqlite::{read_i64, sqlite_units},
    units::UnitError,
};
use ccusage_core::{Diagnostics, SkipKind, cost::PriceTable};
use jiff::tz::TimeZone as JiffTimeZone;

use crate::{LoadedEntry, Result, cli::SharedArgs, debug_log};

use super::{
    parser::{DevinUsageRow, RowRejection, row_to_entry},
    paths::db_paths,
};

// NOTE: Devin CLI records model calls as serialized chat messages in message_nodes and the
// project directory/model in sessions. Rows are scanned in row_id order so that copied
// generations deduplicate to their first occurrence.
const REQUIRED_MESSAGE_COLUMNS: &[&str] = &["row_id", "session_id", "chat_message", "created_at"];
const REQUIRED_SESSION_COLUMNS: &[&str] = &["id", "model", "working_directory"];

pub(crate) fn load_entries_for_context(cx: &LoadContext<'_>) -> Result<Vec<LoadedEntry>> {
    let shared = cx.shared;
    let pricing = cx.pricing.table(cx.shared.mode);
    let tz = cx.window.timezone();
    let db_paths = db_paths(shared, cx.diagnostics)?;
    let loaded = load_entries_from_databases(&db_paths, tz, shared, pricing, cx.diagnostics);
    let mut entries: Vec<_> = dedupe_first_wins(loaded, |(id, _)| id.clone())
        .into_iter()
        .map(|(_, entry)| entry)
        .collect();
    LoadedEntry::sort_by_timestamp(&mut entries);
    Ok(entries)
}

fn load_entries_from_databases(
    db_paths: &[PathBuf],
    tz: &JiffTimeZone,
    shared: &SharedArgs,
    pricing: PriceTable<'_>,
    diagnostics: &Diagnostics,
) -> Vec<(String, LoadedEntry)> {
    sqlite_units(
        db_paths,
        shared.single_thread,
        diagnostics,
        |connection, db_path| prepare_usage_query(connection, db_path, shared),
        |statement, _, _| {
            row_to_entry(read_usage_row(statement), tz, shared.mode, pricing).map_err(|rejection| {
                match rejection {
                    RowRejection::Json => UnitError::new(
                        SkipKind::InvalidData,
                        "Devin CLI message row contains invalid chat JSON",
                    ),
                    RowRejection::Identity => UnitError::new(
                        SkipKind::InvalidData,
                        "Devin CLI assistant row has no message id",
                    ),
                    RowRejection::Timestamp => UnitError::new(
                        SkipKind::InvalidTimestamp,
                        "Devin CLI assistant row has an invalid timestamp",
                    ),
                }
            })
        },
    )
}

fn prepare_usage_query<'a>(
    connection: &'a sqlite::Connection,
    db_path: &std::path::Path,
    shared: &SharedArgs,
) -> std::result::Result<sqlite::Statement<'a>, UnitError> {
    validate_schema(connection)?;
    debug_log(
        shared,
        format!("Reading Devin CLI SQLite database at {}", db_path.display()),
    );
    connection
        .prepare(
            "SELECT m.session_id, m.chat_message, m.created_at, s.model, s.working_directory \
             FROM message_nodes m LEFT JOIN sessions s ON s.id = m.session_id \
             WHERE m.chat_message IS NOT NULL ORDER BY m.row_id",
        )
        .map_err(|error| UnitError::sqlite(SqliteStage::Setup, error.code))
}

fn validate_schema(connection: &sqlite::Connection) -> std::result::Result<(), UnitError> {
    let message_columns = table_columns(connection, "message_nodes")?;
    let session_columns = table_columns(connection, "sessions")?;
    let missing_message = missing_columns(&message_columns, REQUIRED_MESSAGE_COLUMNS);
    let missing_session = missing_columns(&session_columns, REQUIRED_SESSION_COLUMNS);
    if missing_message.is_empty() && missing_session.is_empty() {
        return Ok(());
    }
    let mut details = Vec::new();
    if !missing_message.is_empty() {
        details.push(format!("message_nodes: {}", missing_message.join(", ")));
    }
    if !missing_session.is_empty() {
        details.push(format!("sessions: {}", missing_session.join(", ")));
    }
    Err(UnitError::new(
        SkipKind::Invariant,
        format!(
            "database schema is not supported: missing {}",
            details.join("; ")
        ),
    ))
}

fn table_columns(
    connection: &sqlite::Connection,
    table: &str,
) -> std::result::Result<HashSet<String>, UnitError> {
    let statement = connection
        .prepare(format!("SELECT * FROM \"{table}\" LIMIT 0"))
        .map_err(|error| UnitError::sqlite(SqliteStage::Setup, error.code))?;
    Ok(statement.column_names().iter().cloned().collect())
}

fn missing_columns(columns: &HashSet<String>, required: &[&str]) -> Vec<String> {
    required
        .iter()
        .filter(|column| !columns.contains(**column))
        .map(|column| (*column).to_string())
        .collect()
}

fn read_usage_row(statement: &sqlite::Statement<'_>) -> DevinUsageRow {
    DevinUsageRow {
        session_id: read_text_column(statement, 0),
        chat_message: read_text_column(statement, 1),
        row_created_at: read_i64(statement, 2),
        session_model: read_text_column(statement, 3),
        working_directory: read_text_column(statement, 4),
    }
}

fn read_text_column(statement: &sqlite::Statement<'_>, index: usize) -> Option<String> {
    statement.read::<Option<String>, _>(index).ok().flatten()
}

#[cfg(test)]
mod tests;
