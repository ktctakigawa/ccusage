# ccusage-adapter-devin

The Devin CLI adapter reads assistant model-call records from Devin CLI's local
SQLite session database and turns them into the entries used by focused and
unified reports.

## Data source

```text
$XDG_DATA_HOME/devin/cli/sessions.db   # or ~/.local/share/devin/cli/sessions.db
```

On Windows the default is `%APPDATA%\devin\cli\sessions.db`. A non-empty
`CHISEL_SESSION_DB` names the exact database file to read.

The adapter joins `message_nodes` to `sessions` and reads only the session id,
working directory/model metadata, insertion timestamp, and serialized chat
message needed to identify assistant usage. Chat contents other than the usage
metadata are not interpreted. Connections use SQLite read-only mode with a busy
timeout and do not modify the database or its journal mode.

Assistant rows carry usage in `chat_message.metadata.metrics`. The adapter uses
`metadata.created_at` as the generation time and falls back to the row insertion
time only when that embedded timestamp is absent. Devin compaction and branch
forking can copy a message into another node or session; copies keep the same
`message_id`, so entries are deduplicated globally by `message_id`. Alternative
branch generations have distinct message ids and remain separate model calls.

## Token and cost mapping

Devin reports uncached input separately from cache reads. Therefore
`input_tokens`, `output_tokens`, `cache_read_tokens`, and
`cache_creation_tokens` map directly to the corresponding ccusage buckets;
cache-read tokens are not subtracted from input. `context_input_tokens` is an
input-plus-cache-read total and is ignored to avoid double counting.

The database has no trustworthy per-event cost or credit record. `display`
therefore reports zero cost; `calculate` and `auto` estimate cost from the
shared pricing map using the raw `generation_model` first. Devin-specific model
ids that are absent from the pricing catalog keep the normal missing-pricing
warning instead of a fabricated zero or subscription conversion.

## Testing

```text
cargo test -p ccusage-adapter-devin
```

The fixture tests cover database path resolution, token mapping, fallback
metadata, malformed rows, copied-row deduplication, and focused report shapes.
