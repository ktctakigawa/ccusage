use std::ffi::OsString;
use std::path::Path;

use ccusage_test_support::instant;

fn insert_session(
    db: &sqlite::Connection,
    id: &str,
    directory: &str,
    created_at: i64,
    last_activity_at: i64,
) {
    db.execute(format!(
        "INSERT INTO sessions (id, working_directory, backend_type, model, agent_mode, created_at, last_activity_at)
         VALUES ('{id}', '{directory}', 'local', '', 'default', {created_at}, {last_activity_at})"
    ))
    .expect("failed to insert Devin session");
}

#[expect(
    clippy::too_many_arguments,
    reason = "Fixture rows specify each token bucket independently"
)]
fn insert_assistant(
    db: &sqlite::Connection,
    row_id: i64,
    session_id: &str,
    message_id: &str,
    created_at: &str,
    model: &str,
    input: i64,
    output: i64,
    cache_creation: i64,
    cache_read: i64,
) {
    let chat = format!(
        r#"{{"role":"assistant","message_id":"{message_id}","content":[],"metadata":{{"created_at":"{created_at}","generation_model":"{model}","metrics":{{"input_tokens":{input},"output_tokens":{output},"cache_read_tokens":{cache_read},"cache_creation_tokens":{cache_creation},"context_input_tokens":{}}}}}}}"#,
        input + cache_read
    );
    db.execute(format!(
        "INSERT INTO message_nodes (row_id, session_id, node_id, parent_node_id, chat_message, created_at, metadata)
         VALUES ({row_id}, '{session_id}', {row_id}, NULL, '{chat}', {}, '{{}}')",
        instant(created_at).secs()
    ))
    .expect("failed to insert Devin assistant row");
}

pub(crate) fn seed(root: &Path) -> Vec<(&'static str, Vec<OsString>)> {
    let path = root.join("devin/sessions.db");
    std::fs::create_dir_all(path.parent().expect("database path has a parent"))
        .expect("failed to create Devin database directory");
    let db = sqlite::open(&path).expect("failed to create Devin database");
    db.execute(
        "CREATE TABLE sessions (
            id TEXT PRIMARY KEY,
            working_directory TEXT,
            backend_type TEXT,
            model TEXT,
            agent_mode TEXT,
            created_at INTEGER,
            last_activity_at INTEGER,
            title TEXT,
            main_chain_id TEXT,
            cogs_json TEXT,
            workspace_dirs TEXT,
            hidden INTEGER,
            metadata TEXT
        );
        CREATE TABLE message_nodes (
            row_id INTEGER PRIMARY KEY,
            session_id TEXT,
            node_id INTEGER,
            parent_node_id INTEGER,
            chat_message TEXT,
            created_at INTEGER,
            metadata TEXT
        );
        CREATE INDEX idx_message_nodes_session ON message_nodes(session_id);
        CREATE INDEX idx_sessions_activity ON sessions(last_activity_at);",
    )
    .expect("failed to create Devin schema");

    insert_session(
        &db,
        "session-alpha",
        "/work/alpha",
        instant("2025-12-30T09:00:00Z").secs(),
        instant("2026-01-01T10:00:00Z").secs(),
    );
    insert_session(
        &db,
        "session-copy",
        "/work/copy",
        instant("2026-01-01T11:00:00Z").secs(),
        instant("2026-01-01T11:00:00Z").secs(),
    );
    insert_assistant(
        &db,
        1,
        "session-alpha",
        "assistant-before",
        "2025-12-30T10:00:00.123456789Z",
        "claude-sonnet-4-20250514",
        1000,
        200,
        100,
        300,
    );
    insert_assistant(
        &db,
        2,
        "session-alpha",
        "assistant-boundary",
        "2025-12-31T14:30:00.987654321Z",
        "swe-2-1-max",
        2000,
        300,
        0,
        5000,
    );
    insert_assistant(
        &db,
        3,
        "session-alpha",
        "assistant-new-year",
        "2026-01-01T10:00:00Z",
        "gpt-5",
        3000,
        400,
        50,
        1000,
    );
    // Compaction/fork copies keep the generation id and must not double count.
    insert_assistant(
        &db,
        4,
        "session-copy",
        "assistant-new-year",
        "2026-01-01T10:00:00Z",
        "gpt-5",
        3000,
        400,
        50,
        1000,
    );
    db.execute(
        r#"INSERT INTO message_nodes (row_id, session_id, node_id, parent_node_id, chat_message, created_at, metadata)
           VALUES (5, 'session-alpha', 5, NULL, '{"role":"user","message_id":"user-1","content":[]}', 1767223200, '{}')"#,
    )
    .expect("failed to insert Devin user row");
    drop(db);

    vec![("DEVIN_DATA_DIR", vec![root.join("devin").into_os_string()])]
}
