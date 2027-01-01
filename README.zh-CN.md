# signoz-cli

[English](README.md) · **简体中文**

在终端按服务和时间窗口查询 SigNoz 日志、链路、指标与异常。CLI 只读，可把同一条查询用于排障、CI 或 JSON 管道。具名 profile 可分别保存测试和生产环境的连接配置。

[安装](#安装) · [认证与多环境](#认证与多环境) · [查询 SigNoz](#查询-signoz) · [Shell 补全](#shell-补全) · [离线编写和审阅查询](#离线编写和审阅查询)

## 快速开始

在 macOS 或 Linux 上可通过 [Homebrew](https://github.com/cognelis/homebrew-tools) 安装，包含 Bash、Zsh 和 Fish 补全。

```sh
brew install cognelis/tools/signoz-cli
signoz-cli --version
```

也可以通过 npm 安装，需要 Node.js 18 或更高版本。

```sh
npm install -g @cognelis/signoz-cli
signoz-cli --version
```

连接前可以先[生成离线请求计划](#离线预览与文件导出)，无需配置 profile 或凭据。

按提示输入 SigNoz 地址和 API Key。连接检查通过后，查询最近一小时内的日志，最多返回五条。

```sh
signoz-cli init
signoz-cli doctor --output json
signoz-cli logs search --since 1h --limit 5
```

## 日常管理命令

| 用途 | 命令 |
|---|---|
| 查看帮助或版本 | `help`、`help profile`、`version`、`--version` |
| 初次配置和诊断 | `init`、`doctor` |
| 管理连接配置 | `profile add/update/list/show/use/remove` |
| 管理认证 | `auth status` 查看本地凭据来源，`auth check` 向服务验证身份。用 `auth login/logout` 保存或移除登录。 |
| 管理配置文件 | `config path`、`config show`、`config use NAME`、`config set`（可设置的项目因 CLI 而异） |
| 阅读或维护 Agent Skill | `skill show` 输出内置 Markdown；`skill status/install --target NAME` 检查或更新已安装的副本。也可以用复数 `skills`。 |

命令前加 `signoz-cli`。例如，首次登录前就能运行 `signoz-cli skill show`。脚本可用 `signoz-cli profile list --output json`，生成补全脚本可用 `signoz-cli completion zsh`。

`--config-file PATH` 为本次调用指定配置文件，优先于 `SIGNOZ_CONFIG`。脚本可从 `profile list` 和 `config show` 的 `data.current` 读取当前 profile，从 `data.profiles[]` 逐项读取 `name`。使用 `config set default-profile NAME` 选择默认 profile。新名称以 ASCII 字母或数字开头，可含字母、数字、点、下划线和连字符，长度最多 64 个字符。

验证通过后，`init` 会先保存并启用 profile；若可选的 Skill 安装失败，回执会给出对应目标的重试命令。

使用 `--json` 输出 JSON 信封，`--output text` 输出终端视图，`--raw` 或 `--output raw` 输出数据本身，`--timeout-seconds N` 按秒指定超时。`--out-file PATH` 会创建父目录并原子替换目标。补全脚本和 Skill Markdown 始终写作纯文本。

### 脚本速查

| 命令 | 脚本读取的结果 |
| --- | --- |
| `signoz-cli --version` | 仅包版本号。 |
| `signoz-cli version --json` | 包版本号在 `.data.version`。 |
| `signoz-cli profile list --json`、`signoz-cli config show --json` | 空配置的 `.data.current` 为 `null`，`.data.profiles` 为 `[]`。 |
| `signoz-cli skills status --json` | 逐项读取 `.data[].status`。检查成功返回 0，其中仍可有 `missing` 项。 |

## 安装

npm 启动器需要 Node.js 18 或更高版本。它下载对应平台的原生程序并校验 SHA-256，无需安装 Rust。预编译包支持 macOS 12+、使用 glibc 2.35+ 和 `libdbus-1` 的 Linux，以及 Windows，架构均为 x64 或 ARM64。Alpine/musl 需要从源码构建。[npm 安装要求](build/npm/README.md) · [独立程序下载](https://github.com/cognelis/signoz-cli/releases)

从源码安装需使用稳定版 Rust：

```sh
cargo build --release
cargo install --path crates/signoz-cli
signoz-cli version --output json
```

## 认证与多环境

`signoz-cli init` 在交互终端中创建或修复 profile，隐藏输入的 API Key，验证连接后保存并激活。默认同时安装 Codex 和 Claude Code 的 Skill。输入或输出重定向时，会显示相应的非交互命令。

CI 可从密钥管理中注入 `SIGNOZ_URL` 和 `SIGNOZ_API_KEY`。持久化 profile 的脚本可以通过标准输入登录：

```sh
signoz-cli profile add production --url https://your-signoz.example.com --description "Production observability"
signoz-cli profile use production
printf '%s' "$SIGNOZ_API_KEY" | signoz-cli auth login --api-key-stdin
signoz-cli doctor --output json
```

交互运行 `auth login` 会隐藏输入。`--no-verify` 用于有意离线的配置。`config show` 隐藏密钥；配置损坏时仍可用 `config path` 找到文件。

```sh
signoz-cli --profile test init
signoz-cli --profile prod init
signoz-cli profile use test
signoz-cli --profile prod profile show
signoz-cli --profile prod doctor --output json
```

`--profile` 只选择本次命令的环境，`profile use` 切换默认环境。连接地址依次取自 `--url`、`--profile`、`SIGNOZ_URL`、默认 profile。`SIGNOZ_API_KEY` 会覆盖该 profile 已保存的 Key。更换 profile 的实例 URL 会先清除旧密钥，需要重新登录。用 `--description` 记录环境用途，最多 200 个字符；Skill 会根据 profile 的名称和说明选择目标，存在歧义时询问用户。

### 凭据存储

| 存储选项 | 行为 |
|---|---|
| `keychain`（默认） | 使用 macOS 钥匙串、Windows 凭据管理器或 Linux Secret Service。macOS 升级二进制后可能再次要求批准。 |
| `security`（macOS） | 通过系统的 `/usr/bin/security` 读取同一登录钥匙串。可按条目选择“始终允许”。 |
| `file` | 密钥以明文存入配置目录的 `credentials.toml`，仅当前用户可读。切换时需在交互终端确认。 |

可通过 `auth login --api-key-stdin` 传入单行长凭据。64 KiB 上限不计末尾的 LF 或 CRLF。如果超过 macOS `security` 命令的缓冲区，CLI 会通过原生接口写入同一个钥匙串条目，系统可能再次请求授权。

```sh
signoz-cli config set credential-store security --migrate
```

更改 `credential-store` 会为新 profile 设置默认后端。已有账号保留原存储引用，可加 `--migrate` 迁移。迁移会逐项读回新凭据，统一保存引用后才清理源端；若出现待清理提示，重新执行同一条带 `--migrate` 的命令。回执包含 `data.credentialStore` 和 `data.migrated`。尚无已保存来源的账号可使用环境变量指定存储后端。

系统默认配置沿用既有的钥匙串服务和 `credentials.toml`。通过 `--config-file` 或 `SIGNOZ_CONFIG` 选择的自定义配置按完整路径隔离钥匙串和本地凭据文件，即使两个配置位于同目录且 profile 同名，也可分别登录和退出。复制、移动或重命名配置后会使用独立存储。升级前使用共享存储的自定义配置，需要逐个执行 `signoz-cli --config-file PATH --profile NAME auth login` 重新保存含密钥的账号。旧共享凭据保留原样。Unix 下仅读取当前用户拥有、组和其他用户均无权限的普通文件。符号链接会被拒绝。

## 连接诊断

```sh
signoz-cli doctor --output json
```

`doctor` 依次检查 CLI 版本、连接配置、凭据、API 连通性及服务账号身份。检查报告使用 `pass`、`fail`、`skipped`。诊断失败时报告仍在 stdout，退出码表明失败类别。只需验证服务账号身份时用 `auth check`。

检查失败时，`doctor --no-update-check --json --out-file report.json` 会保留原文件，诊断报告仍输出到 stdout。脚本应检查退出码，并读取 `.data` 中按顺序排列的检查项。

## 查询 SigNoz

以下示例从指标目录、日志和链路入手，再按需查询异常、基础设施或 Cost Meter：

```sh
# 列出指标
signoz-cli --output json metrics list

# 查询最近一小时的指标
signoz-cli --output json metrics query http.server.duration \
  --since 1h --filter 'service.name = "checkout"' \
  --group-by service.name --step 60

# 搜索日志
signoz-cli --output json logs search \
  --since 1h --filter "severity_text IN ('ERROR', 'error')"

# 按服务查找链路
signoz-cli --output json traces search \
  --since 30m --filter 'service.name = "checkout"'

# 按组查看异常和基础设施
signoz-cli --output json exceptions list --service checkout --since 24h
signoz-cli --output json infra list hosts --status inactive --since 1h

# 汇总 Cost Meter 的五项摄入指标
signoz-cli --output json meters summary --since 7d --group-by service.name

# 预览后运行完整的 Query Builder v5 请求
signoz-cli --output json query preview --file request.json
signoz-cli --output json query run --file request.json
printf '%s' "$QUERY_JSON" | signoz-cli --output json query run --file -
```

`--since` 支持 `ms`、`s`、`m`、`h`、`d`，可用 `--end` 固定终点，或传一对 `--start`、`--end`（RFC3339 或 `@unix-ms`）。原始搜索和普通列表用 `--limit`、`--offset` 分页，告警规则历史用 `--cursor` 和 `meta.nextCursor`；时间范围内的指标和字段目录需通过筛选缩小结果。翻页时复用 `meta` 中的起止时间，避免窗口随时钟移动。

指标查询根据目录中的类型、时序和单调性选择聚合；`--aggregation` 覆盖空间聚合。`--source meter` 同时用于查询和目录。`metrics inspect` 最多检查 30 分钟。`--step` 指定聚合时间序列的步长（秒）。

### 输出和退出码

详情中的嵌套 `data` 字段属于业务记录；可用 JSON 查看完整路径。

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

终端默认显示表格；管道或 `--output json` 返回带版本的 JSON。`data` 是结果，`meta` 保留分页、耗时、时间窗口和警告。`--raw` 只输出数据。窄终端会改用逐条显示，表格里的长值可能以省略号结尾，JSON 保留完整值。脚本应检查退出码；表格模式下的提示也可能写到 stderr。

| 码 | 含义 |
|---:|---|
| 0 | 成功 |
| 2 | 参数、时间窗口或输入无效 |
| 3 | 配置、认证或授权失败 |
| 4 | 网络错误或超时 |
| 5 | 非认证类 4xx 或限流重试耗尽 |
| 6 | 上游 5xx 或重试耗尽 |
| 7 | 功能不受支持、响应过大或格式不兼容 |

## 命令分组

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

可安全重放的请求遇到传输错误、HTTP 429、502、503 或 504 时，会在原超时内最多尝试三次。响应上限为 64 MiB。服务、依赖图、异常及 Explorer 视图的部分功能依赖 SigNoz 的兼容接口，接口变化会以退出码 7 报告。

## 离线编写和审阅查询

### 构建日志和链路查询

```sh
signoz-cli --raw query build --signal logs --since 30m --search 'timeout' --filter "service.name = 'checkout'" > request.json
signoz-cli --raw query build --signal traces --start '2026-11-11T00:00:00Z' --end '2026-11-11T01:00:00Z' --filter "service.name = 'checkout'" > traces.json
```

用 `signoz-cli logs search --service checkout --order asc --since 30m --search timeout` 从最早的异常开始排查。日志和调用链的检索、聚合以及 `query build` 均支持用 `--service` 精确匹配服务名，与现有筛选条件同时生效。查询原始记录时可指定 `--order asc|desc`，默认最新在前。翻页时请保持时间窗、顺序和筛选条件一致。

`query build` 在本地生成固定时间窗口的 Query Builder v5 请求，不读取连接凭据。`--search` 仅适用于日志。检查筛选条件后，选择目标 profile，运行 `doctor`，再用同一文件进行服务端预览和查询：

```sh
signoz-cli --profile <chosen-profile> query preview --file request.json --explain
signoz-cli --profile <chosen-profile> query run --file request.json
```

### 校验已有请求

```sh
signoz-cli --raw query validate --file request.json > validated.json
cat request.json | signoz-cli --output json query validate --file -
```

`query validate` 检查 JSON 和 v5 顶层结构，必要时补上 `schemaVersion: "v1"`。无效输入以 2 退出且 stdout 为空。字段是否存在、过滤表达式或 SQL 语义须在目标服务上验证。`--raw` 输出可复用的请求。使用 shell 重定向时请选择不同文件名，避免截断输入文件。

### 聚合与时间序列

```sh
signoz-cli --raw query build --signal logs --aggregation count --group-by service.name --since 1h > counts.json
signoz-cli --raw query build --signal traces --aggregation p99 --aggregate-on duration_nano --group-by service.name --step 60 --since 1h > latency.json
```

`count` 和 `rate` 之外的聚合需要 `--aggregate-on`。可用 `--group-by` 分组、`--step` 生成时间序列。聚合模式的 `--limit` 限制组数；`--offset`、`--search` 仅用于原始记录。

### 保存、复现和调整时间窗口

```sh
signoz-cli query build --signal logs --since 1h --out request.json
signoz-cli query validate --file request.json --out request.json
```

`--out` 在校验后原子写入原始请求，可安全地用同一路径规范化文件。父目录必须存在；Unix 权限为 0600。目标是符号链接时会替换链接本身。文件可能包含查询中提供的业务值，分享前请核对内容。

```sh
signoz-cli query build --signal logs --since 30m --end '2026-11-12T09:00:00+08:00' --out incident.json
signoz-cli logs search --since 30m --end '2026-11-12T09:00:00+08:00' --output json
```

`--since` 搭配固定的 `--end` 可复现历史窗口。`--start` 不能与 `--since` 合用。Cost Meter 取窗口内完整的小时桶；没有完整小时则返回校验错误。

```sh
signoz-cli query retime --file incident.json --since 30m --end '2026-11-12T10:00:00+08:00' --out comparison.json
signoz-cli --raw query retime --file incident.json --start '@1000' --end '@61000'
```

`query retime` 仅替换顶层起止时间，保留过滤、聚合、分组、变量和步长。嵌套时间戳、SQL 字面量和区间兼容性仍需自行核对。

## Shell 补全

要让新开的 zsh 都能用 Tab 补全，先把脚本保存到自己的补全目录：

```zsh
mkdir -p ~/.zsh/completions && signoz-cli completion zsh --out-file ~/.zsh/completions/_signoz-cli
```

如果这个目录还没加入 `fpath`，在 `${ZDOTDIR:-$HOME}/.zshrc` 里加入下面这行，放在已有的 `compinit` 或调用它的框架之前：

```zsh
fpath=(~/.zsh/completions $fpath)
```

如果启动文件还没有初始化补全，就在下一行加上 `autoload -Uz compinit && compinit`。新开 zsh，输入 `signoz-cli profile li` 再按 Tab，应补全为 `list`。如果缓存漏掉了新脚本，在这个终端运行一次 `autoload -Uz compinit && compinit` 即可刷新。升级 CLI 后重新执行生成脚本的命令。

只想在当前 zsh 临时使用时，执行 `autoload -Uz compinit && compinit`，再执行 `source <(signoz-cli completion zsh)`。也支持为 bash、fish、powershell 和 elvish 生成脚本。

补全说明默认使用英文。在 `signoz-cli init` 中可以选择英文或中文，也可以随时运行 `signoz-cli config set language zh` 切换到中文。用 `en` 切回英文，用 `signoz-cli config show` 查看当前设置。该设置适用于此 CLI 的所有 profile。

补全使用本地静态命令定义，不会查询远端的 profile、指标或其他资源。

```sh
# 在当前 bash 会话中加载
source <(signoz-cli completion bash)
# 生成其他 shell 的脚本，按对应 shell 的启动方式加载
signoz-cli completion fish > signoz-cli.fish
signoz-cli completion powershell > signoz-cli.ps1
signoz-cli completion elvish > signoz-cli.elv
```

## Agent Skill 和插件

默认安装到共享目录 `~/.agents/skills/` 和 Claude Code 的 `~/.claude/skills/`。`all` 与 `both` 都只选这两处。设置 `CLAUDE_CONFIG_DIR` 后，Claude 副本改用该目录下的 `skills/`。`skill` 和 `skills` 两种命令写法都可用。

```sh
signoz-cli skills targets
signoz-cli skills install --target agents --dry-run
signoz-cli skills install --target agents
signoz-cli skills install --target trae-cn
signoz-cli skills install --dir "$PWD/.agents/skills"
signoz-cli skills status --dir "$PWD/.agents/skills" --check --json
```

在 CI 中加上 `--check`。所有选中的 Skill 都是 `current` 时返回 0。只要有一项缺失、内容不同或不可读，就返回 1 并保留完整报告。省略该选项时，检查完成仍返回 0。状态检查、安装和预览的报告请保存到托管文件之外。

- `agents`、`codex`、`cursor`、`gemini`、`copilot`、`opencode`、`kimi` 和 `qwen` 等名称共用一个目录。其他读取该目录的本地 Agent 也能看到这些文件。`skills targets` 列出每个名称和解析后的根目录，不检测客户端是否已安装。
- `claude`、`antigravity`、`trae`、`trae-cn`、`codebuddy`、`hermes`、`qoder`、`windsurf` 各用专属目录。按需指定，避免在同一客户端中重复加载。
- `--dir ROOT` 只写指定根目录下的 `<Skill 名>/`，可以使用相对路径。不要同时传 `--target`。检查或更新自定义目录时需再次指定该路径。
- `skills install --dry-run` 只比较文件，JSON 命令名为 `skills.plan`。确认差异后，去掉 `--dry-run` 执行安装。安装会替换有改动的托管文件，保留额外文件。`current` 只说明内容匹配，更新后请重新加载 Agent。

随包版本写在 `metadata.cli-version` 中，旧副本的顶层 `version` 仍可读取。

共享目标带有 `agents/openai.yaml`。专属目录和自定义目录省略此文件。共享和 Claude 目录重合时，请拆分路径或只选择一个目标。

运行 `signoz-cli skills show` 可离线阅读随包指南。

### 检查 Skill 和 CLI 版本

```sh
signoz-cli skills status --target codex --output json
signoz-cli skills status --target claude --output json
```

`skills status` 默认检查两个 Agent 的全局目录，列出版本及改动、缺失、不可读的受管文件；不访问服务，退出 0 表示检查完成。先审阅本地定制，再运行 `skills install` 并重新加载 Agent。`doctor` 的 `package` 和 `skill` 行提供版本概览，`pass` 表示检查完成，具体更新建议在消息里。`--no-update-check` 跳过发布版本请求。`SIGNOZ_CLI_RELEASE_API` 可指向可信镜像，`SIGNOZ_CLI_SKILL` 表示 Agent 实际载入的版本。

### 安装到目标 Agent

```sh
# 默认安装到 Codex 和 Claude Code
signoz-cli skills install
# 安装到共享目录
signoz-cli skills install --target codex
# 只安装到 Claude Code
signoz-cli skills install --target claude
```

`skills install` 默认安装到 Codex 和 Claude Code；用 `--target` 可选择其他目录。Skill 随程序分发，安装可离线重复执行。也可通过插件安装。Codex：

```sh
codex plugin marketplace add /absolute/path/to/signoz-cli
```

Claude Code：

```text
/plugin marketplace add /absolute/path/to/signoz-cli
/plugin install signoz-cli@signoz-cli
```

该 Skill 面向明确需要 CLI、shell 或 JSON 的任务。通用可观测性排障可使用 [SigNoz 官方 Agent Skills](https://github.com/SigNoz/agent-skills) 和 [MCP server](https://github.com/SigNoz/signoz-mcp-server)。

要在 Codex 中使用官方集成，先在终端添加插件市场。

```sh
codex plugin marketplace add SigNoz/agent-skills
```

在 Codex 中打开 `/plugins`，从 SigNoz 市场安装 `signoz`。在该会话中请 `signoz-mcp-setup` Skill 配置你的云区域（如 `eu`）或自托管 MCP 地址。使用 SigNoz Cloud 或启用 OAuth 的自托管服务时，在终端运行 `codex mcp login signoz` 完成认证。[官方 Codex 安装说明](https://github.com/SigNoz/agent-skills#codex)

## 兼容性与维护

告警历史需要 SigNoz 0.118+，告警规则需要 0.120+，指标用量需要 0.131+。Cost Meter 默认查询七天，最小步长为一小时。支持自托管 HTTP 地址和反向代理路径，HTTPS 会验证证书。日志和链路可能包含个人信息或密钥，保存为 CI 产物前请先检查。

[API 覆盖范围](docs/research/2026-07-23-tui-and-signoz-api-coverage.md) · [变更记录](CHANGELOG.md) · [贡献指南](CONTRIBUTING.md) · [发布指南](docs/releasing.md) · [贡献者](CONTRIBUTORS.md)

## 离线预览与文件导出

请为 `--out` 和 `--out-file` 指定不同的普通文件，避开配置、配置锁和托管凭据。查询命令在写入前拒绝相互冲突的导出路径。若服务器标记已到末页，但返回数量尚未达到总数，请查看警告并缩小时间范围。

指标查询先预览元数据请求，最终聚合取决于返回的元数据。原有 query preview 默认仍会访问服务端，加 --dry-run 即可离线查看请求。

离线生成请求计划。

```sh
signoz-cli --dry-run logs search --limit 20 --out-file plan.json
```

配置连接后，执行实际查询并保存结果。

```sh
signoz-cli logs search --limit 20 --out-file result.json
```

Tab 补全配置见[Shell 补全](#shell-补全)。

## 许可证

本项目的原创代码和文档采用 [MIT 许可证](LICENSE)。上游代码及第三方组件保留各自原有的许可和版权声明。
