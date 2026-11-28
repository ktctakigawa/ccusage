# Devin CLI Data Source

ccusage reads assistant model-call records from Devin CLI's local SQLite session
database and exposes the same focused and unified reports as the other supported
sources.

## Usage

```bash
ccusage devin daily
ccusage devin weekly
ccusage devin monthly
ccusage devin session
```

Use `ccusage daily`, `ccusage weekly`, `ccusage monthly`, or `ccusage session`
to include detected Devin CLI data in a unified report.

## Data Location

By default, ccusage reads:

```text
${XDG_DATA_HOME:-~/.local/share}/devin/cli/sessions.db
~/.local/share/devin-switch/*/devin/cli/sessions.db
```

On Windows, the default is `%APPDATA%\devin\cli\sessions.db`.

Accounts with their own data directory keep their own database. The
`devin-switch` launcher points `XDG_DATA_HOME` at
`~/.local/share/devin-switch/<account>` per account while the default location
keeps serving the remaining account. ccusage merges every database it finds in
these locations into one report and counts each generation once across all of
them.

Set `CHISEL_SESSION_DB` to the exact database file when you want to report on
one database alone, such as a copied or archived file outside the discovered
locations:

```bash
CHISEL_SESSION_DB=/path/to/sessions.db ccusage devin daily
```

Devin CLI exports `CHISEL_SESSION_DB` into every session shell pointing at the
running instance's database. When that file is one of the discovered locations
the variable changes nothing, so reports run inside a Devin session still merge
all databases.

The database stores session metadata in `sessions` and a branching message graph
in `message_nodes`. Assistant message rows carry usage in
`chat_message.metadata.metrics`. ccusage opens SQLite read-only, uses a busy
timeout, and does not modify the database or its journal mode.

## Token and Cost Data

Devin records uncached input separately from cache reads. ccusage maps
`input_tokens`, `output_tokens`, `cache_read_tokens`, and
`cache_creation_tokens` directly to the corresponding token buckets. The
`context_input_tokens` total is not added separately because it already combines
input and cache-read context.

Devin compaction and branch forking can copy an assistant generation into
another message node or session. Copies keep the same `message_id`, so ccusage
counts each generation once. Alternative branch generations have distinct
message IDs and remain separate model calls.

The database does not provide a trustworthy per-event cost or credit record.
`--mode display` therefore shows zero cost. `--mode calculate` and `auto`
estimate cost from the shared model pricing map using the recorded
`generation_model`. Devin-specific models that are not present in the pricing
catalog remain visible with the standard missing-pricing warning rather than a
fabricated subscription conversion.

## Configuration

The `devin` namespace supports the shared report options:

```json
{
	"devin": {
		"defaults": {
			"offline": true
		},
		"commands": {
			"daily": {
				"json": true
			}
		}
	}
}
```

## Report Views

| Command                 | Description                       | Related Report                          |
| ----------------------- | --------------------------------- | --------------------------------------- |
| `ccusage devin daily`   | Group usage by day                | [Daily Usage](/guide/daily-reports)     |
| `ccusage devin weekly`  | Group usage by week               | [Weekly Usage](/guide/weekly-reports)   |
| `ccusage devin monthly` | Group usage by month              | [Monthly Usage](/guide/monthly-reports) |
| `ccusage devin session` | Group usage by Devin CLI session  | [Session Usage](/guide/session-reports) |

These views support the standard `--json`, `--compact`, `--mode`, `--offline`,
`--since`, `--until`, and `--timezone` options. See [JSON Output](/guide/json-output)
for the machine-readable report shape.

## Troubleshooting

::: details No Devin CLI usage data found
Ensure `${XDG_DATA_HOME:-~/.local/share}/devin/cli/sessions.db` exists, or set `CHISEL_SESSION_DB` to the exact database file. Use `--debug` to see database access and row-level rejection diagnostics.
:::

::: details Costs showing as $0.00
Devin CLI does not record per-event costs. Use `--mode calculate` to estimate rows whose generation model is in the pricing map. Devin-specific models without public pricing keep a missing-pricing warning. Use `pricingOverrides` in the [configuration file](/guide/config-files) to assign prices to internal model aliases.
:::

::: details Reports taking a long time
ccusage scans every message row in the SQLite database because the schema has no index that matches report windows. Databases with long histories can grow large, so a full report may take from seconds to minutes depending on its size. Token totals are exact regardless of how long the scan takes.
:::
