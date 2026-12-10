# signoz-cli

[English](README.md) · **简体中文**

在终端按服务和时间窗口查询 SigNoz 日志、链路、指标与异常。CLI 只读，可把同一条查询用于排障、CI 或 JSON 管道。具名 profile 可分别保存测试和生产环境的连接配置。

[安装](#安装) · [认证与多环境](#认证与多环境) · [查询 SigNoz](#查询-signoz) · [Shell 补全](#shell-补全) · [离线编写和审阅查询](#离线编写和审阅查询)

## 快速开始

使用 Node.js 18+ 安装。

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

```sh
signoz-cli config set credential-store security --migrate
```

`--migrate` 可迁移已有 profile 的密钥；省略时已有密钥仍在旧存储中，直至重新登录。`SIGNOZ_CLI_CREDENTIAL_STORE` 可临时覆盖配置，`doctor` 会显示实际密钥来源。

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
skills install [--target all|codex|claude]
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

当前 zsh 会话可直接加载：

```zsh
autoload -Uz compinit && compinit
source <(signoz-cli completion zsh)
```

要持久化，可把生成的脚本放入已有的 `fpath` 目录。例如使用 `~/.zfunc`：

```zsh
mkdir -p ~/.zfunc
signoz-cli completion zsh > ~/.zfunc/_signoz-cli
```

若该目录尚未加入 `fpath`，应在现有 `compinit` 之前加入。升级后重新生成脚本并在当前 shell 加载，或启动新 shell。补全使用本地静态命令定义，不会查询远端的 profile、指标或其他资源。

```sh
# 在当前 bash 会话中加载
source <(signoz-cli completion bash)
# 生成其他 shell 的脚本，按对应 shell 的启动方式加载
signoz-cli completion fish > signoz-cli.fish
signoz-cli completion powershell > signoz-cli.ps1
signoz-cli completion elvish > signoz-cli.elv
```

## Agent Skill 和插件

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
# 只安装到 Codex
signoz-cli skills install --target codex
# 只安装到 Claude Code
signoz-cli skills install --target claude
```

`skills install` 默认安装到 Codex 和 Claude Code；用 `--target` 可只选其中之一。Skill 随程序分发，安装可离线重复执行。也可通过插件安装。Codex：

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

离线生成请求计划。

```sh
signoz-cli --dry-run logs search --limit 20 --out-file plan.json
```

配置连接后，执行实际查询并保存结果。

```sh
signoz-cli logs search --limit 20 --out-file result.json
```

Tab 补全配置见[Shell 补全](#shell-补全)。
