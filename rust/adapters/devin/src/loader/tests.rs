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
