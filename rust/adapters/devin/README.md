# ccusage-adapter-devin

The Devin CLI adapter reads assistant model-call records from Devin CLI's local
SQLite session database and turns them into the entries used by focused and
unified reports.

## Data source

```text
$XDG_DATA_HOME/devin/cli/sessions.db            # or ~/.local/share/devin/cli/sessions.db
```

On Windows the default is `%APPDATA%\devin\cli\sessions.db`.

Focused reports automatically combine stores ending in `devin/cli/sessions.db` under the user data directories (XDG data home and the default local share directory on Unix, application data on Windows). Discovery skips nested directory symlinks.

Set `DEVIN_DATA_DIR` to a comma-separated list of directories containing `sessions.db` to combine accounts or archives. Reports count a shared `message_id` once across the selected databases.

```bash
DEVIN_DATA_DIR="/archive/personal,/archive/work" ccusage devin daily
```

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
