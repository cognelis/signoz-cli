# signoz-cli

**English** · [简体中文](README.zh-CN.md)

`signoz-cli` is a Rust command-line client for repeatable, read-only SigNoz queries in terminals, CI jobs, and JSON pipelines. The repository also ships one Agent Skill and plugin manifests so Codex and Claude Code can use the CLI without inventing commands or exposing credentials.

For general agent-led observability work, use the official [SigNoz Agent Skills](https://github.com/SigNoz/agent-skills) with the official [SigNoz MCP server](https://github.com/SigNoz/signoz-mcp-server). This repository's `signoz-cli` skill is deliberately narrow: it activates for explicit CLI, shell, CI, and JSON automation requests.

[Build and install](#build-and-install) · [Authenticate](#authenticate) · [Query SigNoz](#query-signoz) · [Shell completion](#shell-completion) · [Draft and review log/trace queries](#draft-and-review-logtrace-queries)

## Quick start

On macOS and Linux, install with [Homebrew](https://github.com/cognelis/homebrew-tools) to include Bash, Zsh and Fish completions.

```sh
brew install cognelis/tools/signoz-cli
signoz-cli --version
```

Alternatively, install with npm using Node.js 18 or later.

```sh
npm install -g @cognelis/signoz-cli
signoz-cli --version
```

Before connecting, you can [generate an offline request plan](#offline-preview-and-file-output) without a profile or credentials.

Enter the SigNoz URL and API key at the prompts. After the connection check succeeds, read up to five logs from the last hour.

```sh
signoz-cli init
signoz-cli doctor --output json
signoz-cli logs search --since 1h --limit 5
```

## Everyday CLI commands

| Task | Commands |
|---|---|
| Get help or the version | `help`, `help profile`, `version`, `--version` |
| Set up and diagnose | `init`, `doctor` |
| Manage a profile | `profile add/update/list/show/use/remove` |
| Check authentication | `auth status` inspects local settings. `auth check` verifies identity with the service. Use `auth login/logout` to manage the saved credential. |
| Inspect configuration | `config path`, `config show`, `config use NAME`, `config set` (settings vary by CLI) |
| Read or maintain the Agent Skill | `skill show` prints bundled Markdown. `skill status/install --target NAME` inspects or refreshes installed copies. The plural `skills` works too. |

Prefix each command with `signoz-cli`. For example, `signoz-cli skill show` works before login. Use `signoz-cli profile list --output json` in a script and `signoz-cli completion zsh` for shell completion.

`--config-file PATH` selects a configuration file for this invocation, overriding `SIGNOZ_CONFIG`. Scripts can read `data.current` and iterate over `data.profiles[]` from either `profile list` or `config show`. Each row has a `name`. Select the default with `config set default-profile NAME`. New names start with an ASCII letter or digit and accept letters, digits, periods, underscores and hyphens up to 64 characters.

After verification, `init` saves the profile first. If optional Skill installation fails, the profile stays active and the result gives the target-specific retry command.

Use `--json` for the JSON envelope, `--output text` for the terminal view, `--raw` or `--output raw` for the payload, and `--timeout-seconds N` for the timeout in seconds. `--out-file PATH` creates missing directories and atomically replaces the destination. Completion scripts and Skill Markdown are written as plain text.

### Scripting quick reference

| Command | Result to read |
| --- | --- |
| `signoz-cli --version` | Bare package version. |
| `signoz-cli version --json` | Package version in `.data.version`. |
| `signoz-cli profile list --json`, `signoz-cli config show --json` | An empty configuration returns `.data.current` as `null` and `.data.profiles` as `[]`. |
| `signoz-cli skills status --json` | Read `.data[].status` for each installation. A `missing` entry can accompany exit code 0 when inspection succeeds. |

## Build and install

The npm installer verifies the matching release binary's SHA-256. macOS, Windows,
and glibc-based Linux builds are provided for x64 and ARM64; see the
[npm package requirements](build/npm/README.md). No Rust toolchain is required.

To build from source:

Rust stable is required.

```sh
cargo build --release
cargo install --path crates/signoz-cli
signoz-cli version --output json
```

The binary is named `signoz-cli`.

See [CHANGELOG.md](CHANGELOG.md) for version history and migration notes, and
[CONTRIBUTING.md](CONTRIBUTING.md) for the versioning and release workflow.
The [publishing guide](docs/releasing.md) covers release assets, npm permissions,
and trusted publishing.

## Shell completion

To keep zsh completion across sessions, save the generated function in a user-owned directory:

```zsh
mkdir -p ~/.zsh/completions && signoz-cli completion zsh --out-file ~/.zsh/completions/_signoz-cli
```

If this directory is new to your `fpath`, add this line to `${ZDOTDIR:-$HOME}/.zshrc` before the existing `compinit` call or the framework that runs it:

```zsh
fpath=(~/.zsh/completions $fpath)
```

If your startup file does not initialize completion yet, add `autoload -Uz compinit && compinit` immediately after that line. Open a new zsh, type `signoz-cli profile li` and press Tab to complete `list`. If a cached setup misses the new function, run `autoload -Uz compinit && compinit` once in that shell. Regenerate the file after upgrading the CLI.

For the current zsh session only, run `autoload -Uz compinit && compinit`, then `source <(signoz-cli completion zsh)`. The CLI also generates completion for bash, fish, powershell and elvish.

Completion descriptions default to English. Choose English or Chinese during `signoz-cli init`, or run `signoz-cli config set language zh` later. Use `en` to switch back and `signoz-cli config show` to see the setting. The language applies to all profiles in this CLI.

The generated scripts use the CLI command definitions. They cover subcommands, aliases, options,
declared enum values (such as `--output`), and query `--file` paths. Generation
requires no configuration, API key, or SigNoz connection.

```sh
# bash, current session
source <(signoz-cli completion bash)
# Generate scripts for other shells, then load them using that shell's startup setup
signoz-cli completion fish > signoz-cli.fish
signoz-cli completion powershell > signoz-cli.ps1
signoz-cli completion elvish > signoz-cli.elv
```

In zsh, Tab reads saved profile names locally.
Menu candidates use short descriptions; detailed explanations remain available
through `--help`. After regenerating a saved zsh script, source that file again
in the current shell or start a new shell to replace its previously loaded functions.
Arbitrary filters and other free-form values do not gain semantic completion.
Without `--out-file`, `completion` writes shell code to stdout, even with `--output json` or
`--raw`; it must not be parsed as a JSON response. Run `signoz-cli completion --help`
for supported shells and a quick zsh setup example.

## Authenticate

For a workstation, start the guided setup. It creates or repairs a profile, masks the API key while typing, verifies the connection before saving, stores the key in the [credential store](#credential-store), activates the profile, and installs the bundled Skill for Codex and Claude Code by default.

```sh
signoz-cli init
```

The setup is deliberately terminal-only and never starts implicitly. If input or output is redirected it exits without changing configuration and prints the equivalent non-interactive commands.

For CI and short-lived shells, use environment variables. Keep the API key in the CI provider's secret store and disable shell tracing.

```sh
set +x
export SIGNOZ_URL="https://your-signoz.example.com"
export SIGNOZ_API_KEY="...from a secret store..."
signoz-cli doctor --output json
```

For scripts that intentionally persist a profile, profiles store only the instance URL in the operating-system config directory. API keys are verified before they are stored in the [credential store](#credential-store).

```sh
signoz-cli profile add production --url https://your-signoz.example.com --description "Production observability"
signoz-cli profile use production
printf '%s' "$SIGNOZ_API_KEY" | signoz-cli auth login --api-key-stdin
signoz-cli doctor --output json
```

Running `signoz-cli auth login` without `--api-key-stdin` opens a masked prompt. Use `--no-verify` only for an intentional offline setup; the JSON result records a warning. There is intentionally no `--api-key` flag, so the secret does not enter shell history or process listings. `signoz-cli config show` never includes credentials, and `signoz-cli config path` remains usable even if the config file is malformed.

Keep test and production instances in separate profiles. Select a profile for one command with `--profile`, or change the default with `profile use`:

```sh
signoz-cli --profile test init
signoz-cli --profile prod init
signoz-cli profile use test
signoz-cli --profile prod profile show
signoz-cli --profile prod doctor --output json
```

`profile show <name>` selects the positional name first, then `--profile`, then the default profile. Connection URLs follow `--url`, `--profile`, `SIGNOZ_URL`, then the default profile. `SIGNOZ_API_KEY` overrides the selected profile's saved key; unset it to use that profile's credential.

Changing an instance address with `profile update <name> --url <url>` clears its saved API key before saving the new URL. Authenticate again with `signoz-cli --profile <name> auth login`. An equivalent normalized URL preserves the key. If the credential store cannot clear the old key, the URL is not changed.

`profile add` and `profile update` accept `--description` to record what an environment is for; `profile list` and `profile show` return it. A description is trimmed and must be one line of at most 200 characters, `--description ""` clears it, and changing only the description keeps the saved API key. The bundled skill chooses a profile by its name and description: it uses a profile the user names, uses a production profile only when the request names production, matches the request against `profile list`, asks the user when several profiles or none could match one instance, answers a question about a whole environment from each of its profiles, and otherwise keeps the environment already in use or the default profile.

### Credential store

`signoz-cli config set credential-store <store>` chooses where saved API keys live:

| Store | Where keys live | Notes |
| --- | --- | --- |
| `keychain` (default) | macOS Keychain, Windows Credential Manager, or the Linux Secret Service | On macOS each key trusts the binary that saved it, so a rebuilt or upgraded binary asks for approval again |
| `security` (macOS) | The same login keychain, read through `/usr/bin/security` | Each key asks once for that Apple-signed tool; choose Always Allow and upgrades stay quiet |
| `file` | `credentials.toml` beside the config file, readable only by its owner | Never prompts, but keeps keys in plain text; switching to it needs confirmation in an interactive terminal |

For long API keys, pipe a single line to `auth login --api-key-stdin`. The 64 KiB limit excludes a trailing LF or CRLF. When a value exceeds the macOS `security` command buffer, the CLI writes the same Keychain item through the native API. macOS may request additional approval.

```sh
signoz-cli config set credential-store security --migrate
```

Changing `credential-store` selects the default for new profiles. Existing accounts retain their saved backend until moved with `--migrate`. A migration reads each destination credential back, saves all new references together, and then removes the old entries. If source cleanup is pending, rerun the same command with `--migrate`. The receipt includes `data.credentialStore` and `data.migrated`. The credential-store environment override applies to accounts without a saved source.

The operating-system default config keeps the existing keychain service and `credentials.toml`. A custom config selected with `--config-file` or `SIGNOZ_CONFIG` has its own keychain service and a private, path-specific credentials file beside it. Two configs in one directory can use the same profile name independently. A copied, renamed, or moved config gets a separate credential namespace. After upgrading a custom config that used the formerly shared store, run `signoz-cli --config-file PATH --profile NAME auth login` for each profile containing a secret. Existing shared entries are left intact. Unix file reads require a regular file owned by the current user with no group or other permissions. Symbolic links are rejected.

## Diagnose a connection

Run the read-only diagnostic before remote automation or when a connection fails:

```sh
signoz-cli doctor --output json
```

It checks the CLI version, connection configuration, credential availability, API connectivity, and service-account authentication in order. It sends one request to the same identity endpoint used by `auth check` and never emits the API key.

A completed doctor run without `--out-file` writes its ordered `pass`/`fail`/`skipped` check array to stdout. An unhealthy result still exits with the matching nonzero code below, so scripts should capture stdout before testing the status. In JSON and raw modes, stderr stays empty unless `--verbose` is explicitly requested. `auth check` remains available when only the authenticated service-account identity is needed.

On a failed check, `doctor --no-update-check --json --out-file report.json` preserves the previous file and still prints the diagnostic report to stdout. Check the exit code and read the ordered checks in `.data`.

## Query SigNoz

A nested `data` field in dashboard or query details belongs to the record. Use the JSON result to inspect its full path.

```sh
# Discover metrics
signoz-cli --output json metrics list

# Query a metric for the last hour
signoz-cli --output json metrics query http.server.duration \
  --since 1h --filter 'service.name = "checkout"' \
  --group-by service.name --step 60

# Search logs
signoz-cli --output json logs search \
  --since 1h --filter "severity_text IN ('ERROR', 'error')"

# Find traces for a service
signoz-cli --output json traces search \
  --since 30m --filter 'service.name = "checkout"'

# Group exceptions and inspect infrastructure
signoz-cli --output json exceptions list --service checkout --since 24h
signoz-cli --output json infra list hosts --status inactive --since 1h

# Summarize all five Cost Meter ingestion metrics
signoz-cli --output json meters summary --since 7d --group-by service.name

# Validate, then run a complete Query Builder v5 request
signoz-cli --output json query preview --file request.json
signoz-cli --output json query run --file request.json
printf '%s' "$QUERY_JSON" | signoz-cli --output json query run --file -
```

Use `--since` with `ms`, `s`, `m`, `h`, or `d` (optionally anchored with `--end`), or provide both `--start` and `--end` as RFC3339 timestamps or `@<unix-ms>`. The metric query command reads the metric catalog first and derives safe time/spatial aggregation from its type, temporality, and monotonicity; `--aggregation` only overrides the spatial aggregation. Metrics, log aggregates, and trace aggregates support filtering and grouping; aggregate `--step` switches scalar/grouped output to a time series. Raw searches and ordinary resource lists accept `--limit` and `--offset`; the JSON `meta` reports the resolved time window and pagination state. Alert-rule history uses `--cursor`/`meta.nextCursor` instead of offsets. The time-windowed metrics and field catalogs have a limit but no offset; narrow an incomplete response with their search/context/type/source/time filters. Run `signoz-cli --help` and `signoz-cli <group> <command> --help` for the exact command surface.

`metrics query --source meter` uses the meter source for both catalog metadata and the query. `metrics inspect` defaults to the last 30 minutes and rejects any time range longer than 30 minutes.

Successful JSON output has a stable versioned envelope:

```json
{
  "schemaVersion": "1",
  "command": "metrics.list",
  "data": {},
  "meta": {
    "status": 200,
    "elapsedMs": 42
  }
}
```

`--raw` emits only the command data payload without the versioned envelope (direct commands keep the upstream shape; composite and client-paginated commands may combine or slice it). Normal diagnostics and errors are written to stderr; stdout remains clean for pipelines. The exception is `doctor`: a completed unhealthy diagnosis writes its report to stdout before exiting nonzero. `--output auto` uses a table only when stdout is a terminal.

Table output reports the selected profile, partial-result status, pagination hints, and warnings on stderr. JSON retains these fields in `meta`; `--raw` emits only the data. When a downstream consumer such as `head` closes stdout early, successful commands exit cleanly without a broken-pipe panic.

The terminal display expands nested result collections into rows and sections. Columns follow a predictable order and include fields that appear only in later rows. Configuration uses key/value details; profile lists mark the default with `*`. Column widths account for Chinese and other wide characters. The display follows `COLUMNS` or the terminal width (100 columns when unavailable), and switches to per-record details when columns cannot fit. Multiline text and control characters are escaped for display. Shortened values end in `…` and produce a hint to use `--output json` for the full values; JSON and raw payloads are never shortened by the display.

`--output auto` selects both success and error formatting from whether stdout is a terminal. Explicit `--output table` keeps human-readable output even when captured, while `--output json` keeps structured output. `--raw` always selects JSON data output. Scripts and agents should request `--output json` and read the exit code and metadata instead of parsing table layout or treating all stderr text as a failure.

## Command groups

```text
version
completion <bash|elvish|fish|powershell|zsh>
init
doctor
config path|show
skills targets
skills install [--target NAME | --dir ROOT] [--dry-run]
skills status [--target NAME | --dir ROOT] [--check]
auth login|check|logout
profile add|update|list|show|use|remove
metrics list|query|top|cardinality|usage|metadata|highlights|inspect
fields keys|values
logs search|aggregate
traces search|aggregate|get
services list|operations|dependencies
exceptions list|count|group|get|navigate
infrastructure (infra) check|list
meters summary|query
alerts list
rules list|get|history|history-stats|history-status|history-contributors
dashboards list|get
views list|get
channels list|get
query build|validate|retime|run|preview
```

The client retries replay-safe requests on transport failures (including interrupted response bodies), HTTP 429, 502, 503, and 504, for at most three attempts within the original timeout. Oversized responses and complete responses containing invalid JSON are not retried. Responses are capped at 64 MiB. Feature-specific 404 responses report an unsupported server capability instead of pretending that a resource is missing. Public v2/v5 routes are used for dashboards, metrics, Query Builder, rule history, and infrastructure; services, dependency maps, exceptions, and Explorer views are explicitly maintained as first-party UI/MCP compatibility adapters because SigNoz has not published equivalent stable read contracts for those views.

Exit codes are stable:

| Code | Meaning |
| ---: | --- |
| 0 | Success |
| 2 | Invalid arguments, time range, or input |
| 3 | Configuration, authentication, or authorization failure |
| 4 | Network or timeout failure |
| 5 | Non-authentication 4xx or exhausted rate-limit failure |
| 6 | Upstream 5xx or retry exhaustion |
| 7 | Unsupported feature, oversized, or incompatible response |

## Install the agent skill

The default installs to the shared `~/.agents/skills/` directory and Claude Code’s `~/.claude/skills/`. Both `all` and `both` select just these two destinations. Set `CLAUDE_CONFIG_DIR` to use its `skills/` subdirectory for Claude. The `skill` alias also works.

```sh
signoz-cli skills targets
signoz-cli skills install --target agents --dry-run
signoz-cli skills install --target agents
signoz-cli skills install --target trae-cn
signoz-cli skills install --dir "$PWD/.agents/skills"
signoz-cli skills status --dir "$PWD/.agents/skills" --check --json
```

Use `--check` in CI. It exits 0 when every selected Skill is `current`, or 1 with the full report if any is missing, different or unreadable. Without this flag, a completed inspection still exits 0. Save status, install and preview reports separately from managed files.

- `agents`, `codex`, `cursor`, `gemini`, `copilot`, `opencode`, `kimi` and `qwen` share a directory. Other local agents that read this directory can see the same files. `skills targets` lists names and resolved roots without probing for installed clients.
- `claude`, `antigravity`, `trae`, `trae-cn`, `codebuddy`, `hermes`, `qoder` and `windsurf` use dedicated directories. Select them individually when needed to avoid duplicate discovery.
- `--dir ROOT` writes only to `<skill-name>/` under that root. Relative paths work. Omit `--target` and pass the same root again to check or refresh it.
- `skills install --dry-run` compares files without installing them. Its JSON command is `skills.plan`. Review differences before dropping `--dry-run`. Installation replaces edited managed files and preserves extra files. Reload the agent afterward. `current` means the files match the bundle.

The bundle records its CLI version in `metadata.cli-version`. Older copies with a top-level `version` remain readable.

Shared targets include `agents/openai.yaml`. Dedicated and custom targets omit it. If the Claude and shared roots coincide, separate the paths or select one target.

Read the bundled guide offline with `signoz-cli skills show`.

### Inspect Skill installations

```sh
signoz-cli skills status --target codex --output json
signoz-cli skills status --target claude --output json
```

`--target all` is the default. This read-only, offline command inspects the same
managed global installation locations as `skills install`, honoring
`CLAUDE_CONFIG_DIR`, and works without valid connection configuration. It does
not call the service, open the credential store, create directories, or change
files.

Each result includes `bundledVersion`, `installedVersion` (null when unknown),
`changedFiles`, `missingFiles`, and `unreadableFiles`. Status is `current` when
all managed bytes match, `missing` when SKILL.md is absent, `unreadable` when a
managed path cannot be read as a regular file, and `different` for other changes
or missing references. Even same-version edits are detected. Unmanaged files
are outside this comparison and remain untouched.

Without `--check`, exit 0 means inspection completed. Scripts can inspect the result statuses.
Review local customizations before an intended `skills install`, verify status
again afterward, then reload the agent context. File alignment does not prove
that the running agent loaded the new Skill. Doctor remains the connection and
version overview; this command provides per-file installation detail.

### Install for your agent

```sh
# Install for both Codex and Claude Code (default)
signoz-cli skills install
# Use the shared root via the codex alias
signoz-cli skills install --target codex
# Install only for Claude Code
signoz-cli skills install --target claude
```

The operation is local and idempotent: it needs no SigNoz URL or API key, updates embedded managed files when rerun, and preserves unrelated files in the target skill directory.

### Advanced: plugin lifecycle alternatives

The same skill directory is packaged for both agents at `plugins/signoz-cli/skills/signoz-cli`. Use the plugin lifecycle instead when you want the repository marketplace installation.

For Codex, add this repository as a marketplace and install `signoz-cli` in the Plugins UI:

```sh
codex plugin marketplace add /absolute/path/to/signoz-cli
```

For Claude Code:

```text
/plugin marketplace add /absolute/path/to/signoz-cli
/plugin install signoz-cli@signoz-cli
```

The Codex manifest is `plugins/signoz-cli/.codex-plugin/plugin.json`; the Claude Code manifest is `plugins/signoz-cli/.claude-plugin/plugin.json`. Codex may invoke the skill implicitly only when its narrow description matches an explicit CLI, shell, CI, or JSON-automation request, so ordinary SigNoz investigations remain with the official workflows.

For agent-driven investigations, install the official SigNoz integration instead:

```sh
codex plugin marketplace add SigNoz/agent-skills
```

In Codex, open `/plugins` and install `signoz` from the SigNoz marketplace. In that session, ask the `signoz-mcp-setup` Skill to configure your Cloud region (for example, `eu`) or your self-hosted MCP URL. For SigNoz Cloud or a self-hosted endpoint with OAuth enabled, authenticate from the terminal with `codex mcp login signoz`. [Official Codex setup](https://github.com/SigNoz/agent-skills#codex)

In Claude Code, use `/plugin marketplace add SigNoz/agent-skills` followed by `/plugin install signoz@signoz-skills`.

## Compatibility and safety

- Alert history requires SigNoz 0.118 or newer.
- Alert rules require SigNoz 0.120 or newer.
- Metric usage requires SigNoz 0.131 or newer.
- Metric inspect accepts at most a 30-minute window.
- Cost Meter queries default to seven days, use the documented `meter` source, and enforce a minimum one-hour step.
- Time arithmetic that exceeds signed 64-bit milliseconds, including Cost Meter
  hourly alignment, returns a validation error (exit code 2).
- Service, dependency, exception, and Explorer-view commands may be unavailable when an internal SigNoz compatibility endpoint changes; the CLI returns exit code 7 in that case.
- The CLI accepts self-hosted HTTP origins but does not provide an insecure TLS bypass.
- Reverse-proxy base paths such as `https://example.com/observability/signoz` are preserved.
- Telemetry can contain secrets or personal data. Review logs and traces before storing them as CI artifacts.

The route map and behavior were derived from current first-party SigNoz documentation, OpenAPI, frontend code, MCP server, and Agent Skills. See the [TUI and API coverage research](docs/research/2026-07-23-tui-and-signoz-api-coverage.md), the main [integration design](docs/superpowers/specs/2026-07-22-signoz-rust-cli-agent-integration-design.md), and the [`doctor` design](docs/superpowers/specs/2026-07-22-signoz-cli-doctor-design.md).

### Doctor version checks

Doctor appends `package` and `skill` checks without changing the existing report
layout, connection health, or exit codes. The package check compares the running
CLI with the latest stable `cognelis/signoz-cli` GitHub release, with a five-second
limit (or the command timeout if shorter). `doctor --no-update-check` skips
that request; offline, malformed, oversized, or unavailable release responses
are reported as skipped. No service credentials are sent to the release API.

The Skill check compares the bundled version with installed Codex/Agents and
Claude copies in global and current-project skill directories, honoring
`CLAUDE_CONFIG_DIR`. `SIGNOZ_CLI_SKILL` carries the version actually loaded
by the agent; without it, installed files do not prove the agent loaded them.
Messages distinguish current, outdated, unknown, not installed, installed but
not loaded, and reload-required states. Refresh with `signoz-cli skills install`
and reload the agent context after upgrading. Legacy Skills without a version
are reported as unknown; reinstall them to establish version alignment.

`SIGNOZ_CLI_RELEASE_API` can select a trusted GitHub-compatible release
metadata mirror (JSON with `tag_name`). It is independent of service profiles.

## Contributors

Maintained by **dnvyrn**, with Codex and Claude available as AI collaborators. Actual participation is recorded per commit. See [Contributors](https://github.com/cognelis/signoz-cli/blob/main/CONTRIBUTORS.md) and the [commit policy](https://github.com/cognelis/signoz-cli/blob/main/docs/commit-conventions.md).

For the informational `package` and `skill` rows, `pass` means the inspection
completed; the message states whether an update or reload is needed.

## Draft and review log/trace queries

Find the first incident records with `signoz-cli logs search --service checkout --order asc --since 30m --search timeout`. Use `--service` for an exact service name on log and trace searches, aggregations and `query build`. It combines with existing filters using AND. Raw searches accept `--order asc|desc` (default newest first). Keep the same time window, order and filters when paging.

Build a fixed query payload locally, before selecting a connection:

```sh
signoz-cli --raw query build --signal logs --since 30m --search 'timeout' --filter "service.name = 'checkout'" > request.json
signoz-cli --raw query build --signal traces --start '2026-11-11T00:00:00Z' --end '2026-11-11T01:00:00Z' --filter "service.name = 'checkout'" > traces.json
```

The same builders power normal log/trace search. `--limit` and `--offset` are
supported, and `--search` is log-only. The generated v5 payload freezes the time
range; it contains no connection credentials. Filter syntax and server
compatibility are not validated locally.

After reviewing the payload, select a configured profile by its name and
purpose, run its doctor preflight, and use the existing server preview/run flow:

```sh
signoz-cli --profile <chosen-profile> query preview --file request.json --explain
signoz-cli --profile <chosen-profile> query run --file request.json
```

Reuse the reviewed file so the relative time window does not move between
steps. Payloads contain supplied filter/search values; review them before sharing.

### Validate a saved query offline

```sh
signoz-cli --raw query validate --file request.json > validated.json
cat request.json | signoz-cli --output json query validate --file -
```

This checks JSON and the top-level Query Builder v5 structure without loading
configuration or contacting SigNoz. It shares validation with preview/run and
adds `schemaVersion: "v1"` if omitted; other fields are preserved. Invalid input
exits 2 with empty stdout. It does not check filter/SQL syntax, field existence,
or server compatibility. Use server `query preview` after the normal preflight.
Use a different output filename: shell redirection to the input file truncates
it before the CLI starts. `--raw` prints a reusable payload; normal JSON wraps it
in the `query.validate` envelope.

### Draft aggregations and time series offline

```sh
signoz-cli --raw query build --signal logs --aggregation count --group-by service.name --since 1h > counts.json
signoz-cli --raw query build --signal traces --aggregation p99 --aggregate-on duration_nano --group-by service.name --step 60 --since 1h > latency.json
```

With `--aggregation`, the builder uses the same validation and payloads as
`logs aggregate` / `traces aggregate`. All functions except `count` and `rate`
require `--aggregate-on`. Without `--step` the request is scalar (grouped when
`--group-by` is supplied); `--step` requests a time series in seconds.
`--limit` limits groups, not raw records. `--aggregate-on`, `--group-by` and
`--step` require an explicit aggregation; `--search` and `--offset` are raw-only
and cannot be combined with it. Use `--filter` for aggregation predicates.
Review the fixed time window, grouping and units, then reuse the same file for
`query validate`, server preview and execution. Building does not validate
field availability or filter syntax against a server.

### Save a query without shell redirection

```sh
signoz-cli query build --signal logs --since 1h --out request.json
signoz-cli query validate --file request.json --out request.json
```

`--out` saves the raw payload, independent of `--output`/`--raw`; stdout still
uses the normal output format. `--out -` keeps stdout-only behavior. The entire
query is built or validated before a temporary file beside the destination is
renamed into place, allowing safe in-place normalization. Invalid input leaves
the destination unchanged. Parent directories must exist; Unix files are 0600.
A destination symlink is replaced, not followed. The file can be passed directly
to `query preview/run --file` after normal preflight; local validation is not
server validation. Do not use shell redirection over the input file.

### Reproduce a historical lookback

```sh
signoz-cli query build --signal logs --since 30m --end '2026-11-12T09:00:00+08:00' --out incident.json
signoz-cli logs search --since 30m --end '2026-11-12T09:00:00+08:00' --output json
```

The window ends at the supplied RFC3339 or `@unix-ms` timestamp and starts one
specified duration earlier; rerunning does not move it with the clock. The same
pair works on commands using the shared time-window options. `--since` without
`--end` still ends at now; `--start`/`--end` remains supported. Do not combine
`--since` with `--start`, and do not provide `--end` alone. Duration and overflow
checks apply normally. Cost Meter narrows an anchored window to complete hourly
buckets inside it and rejects windows containing none. For pagination, reuse
resolved `meta.start`/`meta.end` when available.

### Reuse a saved query with another time window

```sh
signoz-cli query retime --file incident.json --since 30m --end '2026-11-12T10:00:00+08:00' --out comparison.json
signoz-cli --raw query retime --file incident.json --start '@1000' --end '@61000'
```

`query retime` requires an explicit new window: `--since` (optionally with `--end`)
or `--start` plus `--end`. Input must already be a structurally valid Query Builder
v5 payload. The usual missing-schemaVersion normalization applies; otherwise only
top-level `start` and `end` change. Filters, aggregations, groupings, variables and
step intervals are preserved. Relative windows end at now unless anchored.

This is local; stdin (`--file -`) and atomic `--out` saving work as with validate.
Use a separate output file for before/after comparison. Review the result before
server preview/run: nested timestamps, SQL literals, variables and interval/window
compatibility are not rewritten or validated against the service.

## Offline preview and file output

Use separate regular files for `--out` and `--out-file`. Keep both clear of the configuration, its lock and managed credentials. Query commands reject overlapping output paths before saving. If a server reports the last page before the stated total, check the warning and narrow the time window.

Metric queries preview their metadata lookup; the final aggregation depends on the response. The existing query preview command contacts the server unless --dry-run is present.

Preview the request offline.

```sh
signoz-cli --dry-run logs search --limit 20 --out-file plan.json
```

With a configured connection, run the query and save its result.

```sh
signoz-cli logs search --limit 20 --out-file result.json
```

For Tab completion, see [Shell completion](#shell-completion).

## License

The project's original code and documentation are available under the [MIT License](LICENSE). Upstream code and third-party components retain their original licenses and copyright notices.
