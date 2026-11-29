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
mod tests {
    use ccusage_adapter_common::testing;
    use ccusage_core::cli::{CostMode, SharedArgs};
    use ccusage_test_support::{Environment, fs_fixture};

    use super::super::paths::DEVIN_DB_ENV;

    fn create_db(path: &std::path::Path) {
        let db = sqlite::open(path).unwrap();
        db.execute(
            "CREATE TABLE sessions (
                id TEXT PRIMARY KEY,
                working_directory TEXT,
                backend_type TEXT,
                model TEXT,
                agent_mode TEXT,
                created_at INTEGER,
                last_activity_at INTEGER
            );
            CREATE TABLE message_nodes (
                row_id INTEGER PRIMARY KEY,
                session_id TEXT,
                node_id INTEGER,
                parent_node_id INTEGER,
                chat_message TEXT,
                created_at INTEGER,
                metadata TEXT
            )",
        )
        .unwrap();
    }

    fn insert_session(db: &sqlite::Connection, id: &str, directory: &str, model: &str) {
        db.execute(format!(
            "INSERT INTO sessions (id, working_directory, backend_type, model, agent_mode, created_at, last_activity_at)
             VALUES ('{id}', '{directory}', 'local', '{model}', 'default', 1786900000, 1786909042)"
        ))
        .unwrap();
    }

    fn insert_assistant(
        db: &sqlite::Connection,
        row_id: i64,
        session_id: &str,
        message_id: &str,
        input: i64,
        output: i64,
        cache_read: i64,
    ) {
        let chat = format!(
            r#"{{"role":"assistant","message_id":"{message_id}","metadata":{{"created_at":"2026-08-16T19:37:22.123456789Z","generation_model":"swe-2-1-max","metrics":{{"input_tokens":{input},"output_tokens":{output},"cache_read_tokens":{cache_read},"cache_creation_tokens":null,"context_input_tokens":{}}}}}}}"#,
            input + cache_read
        );
        db.execute(format!(
            "INSERT INTO message_nodes (row_id, session_id, node_id, parent_node_id, chat_message, created_at, metadata)
             VALUES ({row_id}, '{session_id}', {row_id}, NULL, '{chat}', 1786909042, '{{}}')"
        ))
        .unwrap();
    }

    fn fixture_db(fixture: &ccusage_test_support::Fixture) -> std::path::PathBuf {
        let path = fixture.path("sessions.db");
        create_db(&path);
        let db = sqlite::open(&path).unwrap();
        insert_session(&db, "session-a", "/workspace/project-a", "");
        insert_session(&db, "session-copy", "/workspace/project-copy", "");
        insert_assistant(&db, 1, "session-a", "assistant-original", 100, 10, 250);
        insert_assistant(&db, 2, "session-a", "assistant-branch", 20, 5, 30);
        insert_assistant(&db, 3, "session-copy", "assistant-original", 100, 10, 250);
        db.execute(
            r#"INSERT INTO message_nodes (row_id, session_id, node_id, parent_node_id, chat_message, created_at, metadata)
               VALUES (4, 'session-a', 4, NULL, '{"role":"user","message_id":"user-1"}', 1786909042, '{}')"#,
        )
        .unwrap();
        drop(db);
        path
    }

    fn shared() -> SharedArgs {
        SharedArgs {
            mode: CostMode::Display,
            single_thread: true,
            timezone: Some(ccusage_core::cli::ReportTimezone::UTC),
            ..SharedArgs::default()
        }
    }

    #[test]
    fn loads_usage_and_deduplicates_copied_message_rows() {
        let fixture = fs_fixture!({});
        let db = fixture_db(&fixture);
        Environment::with_var(DEVIN_DB_ENV, db).run(|| {
            let entries =
                testing::entries(&crate::SOURCE, &shared(), Default::default(), None).unwrap();

            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].message_id.as_deref(), Some("assistant-original"));
            assert_eq!(entries[0].session_id.as_ref(), "session-a");
            assert_eq!(entries[0].project_path.as_ref(), "/workspace/project-a");
            assert_eq!(entries[0].usage.input_tokens, 100);
            assert_eq!(entries[0].usage.output_tokens, 10);
            assert_eq!(entries[0].usage.cache_read_input_tokens, 250);
            assert_eq!(entries[1].message_id.as_deref(), Some("assistant-branch"));
        });
    }

    #[test]
    fn session_model_is_used_when_generation_model_is_absent() {
        let fixture = fs_fixture!({});
        let path = fixture.path("sessions.db");
        create_db(&path);
        let db = sqlite::open(&path).unwrap();
        insert_session(
            &db,
            "session-a",
            "/workspace/project-a",
            "session-level-model",
        );
        db.execute(
            r#"INSERT INTO message_nodes (row_id, session_id, node_id, parent_node_id, chat_message, created_at, metadata)
               VALUES (1, 'session-a', 1, NULL, '{"role":"assistant","message_id":"assistant-1","metadata":{"created_at":"2026-08-16T19:37:22Z","metrics":{"input_tokens":3,"output_tokens":4}}}', 1786909042, '{}')"#,
        )
        .unwrap();
        drop(db);

        Environment::with_var(DEVIN_DB_ENV, path).run(|| {
            let entries =
                testing::entries(&crate::SOURCE, &shared(), Default::default(), None).unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].model.as_deref(), Some("session-level-model"));
        });
    }

    #[test]
    fn unsupported_schema_is_reported_without_entries() {
        let fixture = fs_fixture!({});
        let path = fixture.path("sessions.db");
        let db = sqlite::open(&path).unwrap();
        db.execute("CREATE TABLE unrelated (id TEXT)").unwrap();
        drop(db);

        Environment::with_var(DEVIN_DB_ENV, path).run(|| {
            let entries =
                testing::entries(&crate::SOURCE, &shared(), Default::default(), None).unwrap();
            assert!(entries.is_empty());
        });
    }

    #[test]
    fn merges_and_deduplicates_entries_across_discovered_databases() {
        let fixture = fs_fixture!({});
        let default_db = fixture.path("home/.local/share/devin/cli/sessions.db");
        let variant_db = fixture.path("home/.local/share/devin-switch/max/devin/cli/sessions.db");
        for path in [&default_db, &variant_db] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            create_db(path);
        }
        let db = sqlite::open(&default_db).unwrap();
        insert_session(&db, "session-a", "/workspace/project-a", "");
        insert_assistant(&db, 1, "session-a", "assistant-a", 100, 10, 250);
        insert_assistant(&db, 2, "session-a", "assistant-shared", 7, 3, 11);
        drop(db);
        let db = sqlite::open(&variant_db).unwrap();
        insert_session(&db, "session-b", "/workspace/project-b", "");
        insert_assistant(&db, 1, "session-b", "assistant-b", 200, 20, 500);
        insert_assistant(&db, 2, "session-b", "assistant-shared", 7, 3, 11);
        drop(db);

        Environment::with_vars([
            (DEVIN_DB_ENV, None),
            ("XDG_DATA_HOME", None),
            ("HOME", Some(fixture.path("home").into_os_string())),
            ("USERPROFILE", None),
            ("HOMEDRIVE", None),
            ("HOMEPATH", None),
        ])
        .run(|| {
            let entries =
                testing::entries(&crate::SOURCE, &shared(), Default::default(), None).unwrap();

            assert_eq!(entries.len(), 3);
            let mut ids: Vec<_> = entries
                .iter()
                .map(|entry| entry.message_id.as_deref().unwrap())
                .collect();
            ids.sort_unstable();
            assert_eq!(ids, ["assistant-a", "assistant-b", "assistant-shared"]);
            let input_total: u64 = entries.iter().map(|entry| entry.usage.input_tokens).sum();
            assert_eq!(input_total, 307);
            let shared_entry = entries
                .iter()
                .find(|entry| entry.message_id.as_deref() == Some("assistant-shared"))
                .unwrap();
            assert_eq!(shared_entry.usage.input_tokens, 7);
            let variant_entry = entries
                .iter()
                .find(|entry| entry.message_id.as_deref() == Some("assistant-b"))
                .unwrap();
            assert_eq!(variant_entry.project_path.as_ref(), "/workspace/project-b");
        });
    }
}
