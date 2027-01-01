# Changelog

User-visible changes are recorded here. Versions follow the project policy in
[CONTRIBUTING.md](CONTRIBUTING.md). Entries without a date are historical development
baselines, not evidence of a published release.

## [Unreleased]

## [0.17.2] - 2027-01-01

### Fixed

- Preserve long API keys in the macOS `security` store and when pasting at the hidden prompt. A trailing LF or CRLF no longer counts against the 64 KiB stdin limit. If an earlier login failed, run `auth login` again.

## [0.17.1] - 2026-12-22

### Fixed

- Ignore whitespace-only filter expressions in log and trace queries so optional filters from scripts cannot produce an empty `AND ()` clause.

### Documentation

- Document `brew install cognelis/tools/signoz-cli` in both the English and Simplified Chinese READMEs.

## [0.17.0] - 2026-12-22

### Added

- Scope log and trace searches, aggregations and local query builds to an exact `--service`. Use `--order asc` to read raw records from the start of an incident. Logs also sort the ID in the chosen direction to break timestamp ties.

## [0.16.0] - 2026-12-22

### Added

- Run `skills status --check` in CI. It keeps the full report and exits 1 if any selected Skill is missing, different or unreadable. Plain `skills status` keeps its existing exit behavior.

### Fixed

- Reject status, preview and installation reports that would overwrite managed Skill files. The check runs before writing to any selected target.

## [0.15.3] - 2026-12-16

### Fixed

- Check export destinations before running commands. Reject directories, special files and paths that conflict with configuration, locks or managed credentials. For pipes, redirect standard output instead of passing a FIFO as an output file.

## [0.15.2] - 2026-12-15

### Fixed

- Reject exports to the active configuration file before executing the command.
- Check query payload and receipt destinations before saving. Warn if a server marks a page as final before its reported total.

## [0.15.1] - 2026-12-11

### Changed

- License the original CLI, client library, plugins and Skill under MIT. Third-party components retain their own licenses.

## [0.15.0] - 2026-12-11

### Added

- List local Skill roots with `skills targets`. Use `skills install` or `skills status` with `--target agents`, a named client, or `--dir ROOT`. Preview installation with `--dry-run`. Existing `codex`, `claude` and default two-destination calls remain supported. `all` and `both` select only those two destinations. The bundled Skill now records the CLI version in `metadata.cli-version`. Older top-level `version` fields remain readable.

## [0.14.0] - 2026-11-30

### Changed

- Check all selected Skill destinations for unreadable managed files before replacing local edits.
- Isolate custom configuration files by path for file, native keyring, and macOS security storage. The default configuration keeps its historical entries. Re-run `auth login` for old custom configurations. Ambiguous old entries remain untouched. File reads reject links and Unix files with non-private permissions.
- Preserve existing credential backends per account when changing the default. Migrations verify destination reads, restore overwritten destination entries on failure, and retry deferred source cleanup. Existing config files remain readable.
- Align bilingual zsh descriptions for configuration, authentication, profile management, and Skill commands, including their shared options and enum values.
- Save the verified profile before optional Skill installation. A separate Skill installation failure now returns the active profile and a targeted retry command.
- Inspect only regular managed Skill files and reject links or special files within the skill directory during installation or repair.

## [0.13.0] - 2026-11-30

### Changed

- Standardize script output, profile selection, timeout and version flags. Running without arguments prints help. Output files create missing parent directories.
- Add `--config-file PATH` for per-invocation settings and shell completion. Concurrent profile and credential changes in the same configuration directory are serialized.
- Migration: use `data.profiles[].name` for profile names and `data.current` for the selected profile in `profile list` and `config show`. Use `--version` directly for the bare version. Existing configuration files remain readable.

## [0.12.0] - 2026-11-30

### Added

- Choose English (default) or Chinese completion descriptions during `init`, or change them with `config set language en|zh`.

## [0.11.1] - 2026-11-30

### Fixed

- Show each zsh completion candidate on its own line, including enum values and saved profiles.

## [0.11.0] - 2026-11-30

### Added

- Preview data requests without configuration or credentials, export successful results atomically with --out-file, and complete saved local profiles in zsh.

## [0.10.0] - 2026-11-30

### Added

- Print the bundled Skill as Markdown with skill show or skills show. Add auth status and config use.

## [0.9.2] - 2026-11-29

### Changed

- Preserve nested domain fields named data when rendering terminal record details.
- Recognize Skill versions with inline YAML comments in local diagnostics and provide bilingual README guides.

## [0.9.1] - 2026-11-28

### Changed

- Published package and plugin metadata omit the maintainer email; development examples use portable paths. Native release builds remap local compiler paths.

## [0.9.0] - 2026-11-12

### Added

- `skills status [--target all|codex|claude]` inspects installed Skill files offline,
  reporting missing, changed and unreadable files, including same-version drift.
- `query build --signal logs|traces` constructs raw searches, grouped aggregations
  and time series offline with the same builders and validation as execution.
- `query validate --file <path|->` checks Query Builder v5 structure locally.
  `query build` and `query validate` support atomic `--out` saving; validation
  completes before replacement, including when input and output share a path.
- `--since DURATION --end TIMESTAMP` anchors a historical lookback. Cost Meter
  keeps only complete hourly buckets inside explicitly anchored ranges.
- `query retime --file <path|->` reuses a saved query with an explicit new time
  window, preserving its filters, aggregations, groupings, variables and intervals.
  It supports stdin and atomic `--out` saving.

### Fixed

- Offset pagination no longer advertises repeated or overflowed continuation
  offsets. Partial-result warnings explain when callers must narrow the query.
- Views and channels reject incompatible list shapes instead of reporting false
  empty results; supported missing/null/empty legacy responses remain accepted.

### Changed

- Skills distinguish offline composition and installation checks from remote
  execution, and document environment selection, review, pagination completeness,
  fixed-window reuse and installation refresh checks.
- Saved query files use private Unix permissions (0600); destination symlinks are
  replaced rather than followed. Pass the actual target path to update a linked file.
  `retime` changes only top-level start/end (plus normal schemaVersion normalization),
  not nested timestamps, SQL literals or variables. Local checks do not establish
  server compatibility or authorization. The JSON envelope version remains unchanged.

## [0.7.0] - 2026-11-11

### Changed

- Record the maintainer as `dnvyrn` and document Codex/Claude
  collaboration. Future commits include meaningful rationale and validation,
  with AI co-author trailers only for actual participants; history is unchanged.

### Added

- Doctor now appends informational package-release and companion-Skill version
  checks, preserving connection health, exit codes, existing check order, and
  display layout. Release lookup is bounded to five seconds and can be skipped
  with `doctor --no-update-check`.
- Bundled Skills carry synchronized version metadata. Doctor distinguishes
  loaded and installed versions, detects stale or legacy unversioned copies,
  and suggests CLI upgrade, Skill refresh, and agent-context reload in order.
  Refresh legacy installations with `skills install` after upgrading.

## [0.6.5] - 2026-11-11

### Fixed

- Service and exception compatibility requests preserve exact millisecond-to-
  nanosecond conversion across the full input range instead of silently clamping
  timestamps to signed 64-bit limits. Server-side range restrictions still apply.

## [0.6.4] - 2026-11-11

### Fixed

- Resource identifiers encode spaces as `%20` in URL paths, keeping spaces
  distinct from literal `+` characters for rules, dashboards, views, and channels.
- Update the locked transitive `chacha20` dependency from the yanked 0.10.1 to
  0.10.2, matching the compatible dependency fix validated in mongodb-cli.

## [0.6.3] - 2026-11-11

### Fixed

- Replay-safe requests now retry interrupted response body reads within the
  existing three-attempt limit and total timeout. Non-replay-safe requests,
  oversized responses, and complete but invalid JSON responses are not retried.

## [0.6.2] - 2026-11-11

### Fixed

- Relative time windows reject integer underflow instead of panicking or wrapping.
  Cost Meter queries safely align extreme timestamps to complete hours and return
  validation errors when hourly boundaries cannot be represented, rather than
  overflowing or silently clamping the requested range.

## [0.6.1] - 2026-10-12

### Changed

- `alerts list --help` says it returns the alert instances Alertmanager holds now,
  not rule definitions or past alerts.
- The bundled skill explains how to answer questions about recent alerts with
  `rules list` and `rules history-stats`, and that `services list` shows only
  services that send traces.

## [0.6.0] - 2026-10-12

### Added

- A choice of credential store: `config set credential-store keychain|security|file`,
  or `SIGNOZ_CLI_CREDENTIAL_STORE`. `security` uses macOS `/usr/bin/security`, so
  keychain approvals survive CLI upgrades. `file` keeps API keys in an owner-only
  file and needs confirmation in an interactive terminal. `--migrate` moves existing
  API keys to the new store.

### Changed

- `doctor` reports where the API key came from.
- The bundled skill triggers for SigNoz investigations unless the SigNoz MCP server
  is configured, with a description short enough for agents' skill lists. It uses a
  production profile only when the request names production, answers questions
  about a whole environment from each of its profiles, runs `doctor` once per
  profile in a session, matches both spellings of log severities, and documents the
  result paths of common commands and the units of `services list`.

## [0.5.0] - 2026-10-12

### Added

- Profile descriptions: `profile add|update --description` records what an
  environment is for, and `profile list` and `profile show` return it. `profile
  update` now needs `--url`, `--description`, or both, and a description change
  keeps the saved API key. The bundled skill chooses a profile by its name and
  description, and asks the user when several profiles or none could match.

## [0.4.2] - 2026-10-12

### Changed

- Release binaries no longer include a symbol table, which makes them about a
  quarter smaller. Panic messages still name the source file and line; only
  `RUST_BACKTRACE` call stacks lose their function names.

### Fixed

- The npm installer no longer fails on slow connections. A binary download now
  fails only after 30 seconds without receiving data or 10 minutes in total,
  instead of having to finish within 30 seconds.

## [0.4.1] - 2026-10-12

### Fixed

- On a terminal, usage errors and the help shown for a missing subcommand, such as
  `signoz-cli` alone, keep their line breaks instead of printing as one line with
  escaped newlines.

## [0.4.0] - 2026-09-06

### Added

- npm distribution as `@cognelis/signoz-cli`, with a native launcher, strict
  SHA-256 verification, bounded HTTPS downloads, and cache-corruption detection.
- Native release builds and smoke checks for macOS, Linux, and Windows on x64
  and ARM64, plus a complete-assets gate before npm publishing.
- GitHub Actions validation and release workflows, a first-publish guide, and
  version synchronization for the npm package alongside the Rust crates and plugins.

## [0.3.1] - 2026-09-06

### Fixed

- Completion menus now give every command and option a concise description, so
  zsh no longer packs undescribed commands into an uneven grid or pushes long
  explanations off-screen. Detailed help remains available through `--help`.
- Shortened generated help-command descriptions and documented how to reload
  saved zsh scripts after upgrading.

## [0.3.0] - 2026-09-06

### Added

- `completion <shell>` generates zsh, bash, fish, PowerShell, and elvish completion
  scripts for subcommands, aliases, options, declared enum values, and query file
  paths. It works without configuration, credentials, or network access.
- Documented current-session and persistent zsh setup, static completion limits,
  and the need to regenerate saved scripts after upgrades.

### Changed

- Completion generation always emits shell code directly on stdout, including
  with `--output json` or `--raw`. Other commands retain their output contracts.

## [0.2.0] - 2026-09-06

### Added

- Human-readable terminal tables with nested result sections, predictable column
  ordering, Unicode-aware alignment, narrow-terminal record details, and visible
  shortening hints. JSON and raw data remain complete at the display layer.
- Default-profile markers in profile lists and key/value configuration displays.
- Release preparation and consistency checks, with a documented versioning and
  changelog workflow for contributors and coding agents.

### Changed

- Success and error formatting now both use stdout's terminal status in automatic
  mode. Explicit `--output table` remains human-readable when captured;
  `--output json` and `--raw` provide structured output for automation.
- Table mode shows the selected profile, time window, pagination status, and
  warnings on stderr. Multiline and terminal control characters are escaped.
- `metrics inspect` defaults to the last 30 minutes, matching its maximum window.
- The bundled Skill documents environment selection, credential overrides,
  output parsing, fixed time windows for pagination, and display shortening.

### Fixed

- Changing a profile's normalized URL clears its saved API key before saving the
  new destination. Credential-store failure prevents the URL change, while an
  equivalent URL preserves the credential.
- `profile show` honors selection in the order positional name, `--profile`, then
  persisted default.
- `metrics query --source meter` passes the source to both metadata discovery and
  the final query.
- Downstream consumers closing stdout early no longer cause a broken-pipe panic.
- Tables retain fields appearing only in later rows and display completeness
  warnings instead of silently omitting them.

### Migration notes

- After changing a profile URL, run `signoz-cli --profile <name> auth login` to
  store a key for the new instance. `SIGNOZ_API_KEY` still explicitly overrides
  saved credentials.
- Scripts should use `--output json`, inspect the exit code, and retain `meta`
  when completeness matters. Human-readable table layout is not a parsing API.
- Rust callers must adapt to `Operation::metrics_search`'s new source argument,
  `ConfigFile::update_profile`'s credential-store argument and result type, and
  `emit_success` returning `io::Result<()>`. The onboarding-only `upsert_profile`
  helper is now crate-private.
- JSON envelope `schemaVersion` remains `1`; it is versioned independently from
  the executable and plugin release number.

## [0.1.0]

- Historical development baseline: authenticated read-only SigNoz commands,
  named profiles, guided setup, connection diagnostics, JSON envelopes, and
  bundled Codex/Claude Code Skill installation. No release tag or publication
  date was recorded for this baseline.
