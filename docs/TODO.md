# 待办

> 只记"下次要做"的事；做完就把该条删掉，定稿的设计写进对应的正式文档（USAGE / TECH / API），别留在这里。

## 1. 日志改造：控制台与文件双通道、级别分设、文件滚动

**状态**：未开始（下次第一件事）。约 1 个下午的量：一个 `src/logging.rs` + 配置面 + 文档，无 DB 变更。

### 现状（`server/src/main.rs:24-29`）

```rust
tracing_subscriber::fmt()
    .with_env_filter(EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "rtemp_server=debug,tower_http=debug".into()))
    .init();
```

- 只有**一个** sink：全部写 stdout，级别只有一个入口（`RUST_LOG`）。想要"屏幕上只看 warn、文件里留 debug"做不到。
- **不落文件**：`nohup`/裸进程重启就丢历史，容器外部署没有可tail 的文件。
- 写 stdout 是**同步**的，发生在请求线程上（当前日志量小所以没暴露，加了文件通道后必须换 non_blocking）。
- 没有 access log 层（`tower_http` 的 `TraceLayer` 没挂，默认 filter 里的 `tower_http=debug` 基本是空转）；每请求一行日志要靠 `http{rid=}` span 里的 handler 级 `info!`，只有创建/删除/改密这类事件才有。
- `rid` 现在是 span 字段（`api/mod.rs:240`），文本日志里长成 `http{rid=...}`，排障靠 `grep rid=`（USAGE §8）。改成 JSON 文件日志后它会变成字段 `"rid": "..."`，**这条排障口径要同步改**。

### 目标

1. 两个 sink，**级别各自独立**：控制台面向开发/容器（人读），文件面向留档与采集（机器读，JSON 每行一条）。
2. 级别可按 target 配（`rtemp_server=debug,sqlx=warn` 这种），且两个通道能给不同默认值。
3. 文件日志**按时间分割**，并且能自动回收旧文件（否则磁盘迟早写满）。
4. 磁盘写日志不阻塞请求线程。

### 设计决定（已定，实现时不必再选）

| 点 | 决定 | 理由 |
|---|---|---|
| 分层方式 | `Registry` + 两个 `fmt::Layer`，各自 `.with_filter(EnvFilter)` | 单一 `EnvFilter` 全局生效，做不到"控制台 info、文件 debug" |
| 控制台格式 | 现有 `fmt` 带 ANSI；**非 TTY 时自动关 ANSI**（`with_ansi(std::io::stdout().is_terminal())`），否则容器日志里全是 `\033[` | 零成本，且 systemd/docker 场景常见 |
| 文件格式 | `.json()`，`.with_ansi(false)`，`Rfc3339` 时间戳 | 采集侧（Loki/ES）直接吃字段，`rid`/`user`/`deleted` 都是字段 |
| 文件滚动 | `tracing_appender::rolling::daily(dir, "rtemp-server.log")` → `rtemp-server.log.YYYY-MM-DD`；`rotate: never` 时退化成单文件 | daily 是 tracing-appender 唯一自带的策略；按大小切割要自己写 rename+重建，模版阶段不值得 |
| 异步写 | `tracing_appender::non_blocking(appender)`，**`WorkerGuard` 必须存到 `main` 作用域的变量里**直到进程退出 | guard 一 drop 就刷新并停掉 worker 线程，日志会静默丢失——这是本条最大的坑 |
| 优雅停机顺序 | 先停 accept（现有 SIGTERM 分支）→ 等在途请求 → **最后** drop guard | 否则"shutting down"之后的日志丢在 buffer 里 |
| 旧文件回收 | **启动时**按文件名里的日期删超过 `file_keep_days` 的滚动文件；`0` = 不清理 | 复用 `retain.rs` 的"保留期可配 + 到期删"口径；不做常驻定时器（每天重启一次也够，且真上线更该交给 logrotate/平台） |
| `RUST_LOG` 的角色 | 保持"总闸 + 兜底"：显式配了 `console_level`/`file_level` 就以它为准，没配则回落到 `RUST_LOG`，都没有用构建默认（debug 构建 `debug`、release `info`） | 两个入口必须定优先级，否则一定打架 |
| 文件通道默认值 | **默认关闭**（`file: false`） | 模版默认跑在开发机/容器里，默认往 `server/data/logs` 写文件会让人觉得"莫名多出东西"；要留档的部署显式打开 |
| 多实例 | 文档声明：**同一 `file_dir` 只允许一个进程写**（滚动文件名不含 pid，多进程会交错） | 多实例部署请各配各的目录，或直接用 stdout + 平台采集 |

### 配置面（新增 `runtime.log` 段，env 同名 `RTP_LOG_*` 覆盖）

```yaml
runtime:
  # …现有字段…
  log:
    console: true            # 是否写 stdout（容器里保持 true）
    console_level: ""        # 空 = 回落 RUST_LOG；否则如 info / rtemp_server=debug,tower_http=warn
    file: false              # 是否写文件
    file_dir: ./data/logs    # 启动即建目录（同 upload_dir 的做法，路径不可写就启动失败）
    file_level: info         # 文件通道级别（可与控制台不同）
    file_rotate: daily       # daily | never
    file_keep_days: 14       # 启动时删掉更早的滚动文件；0 = 不清理
```

- 走现有 `deny_unknown_fields` 约定 ⇒ **老配置文件缺 `log` 段会启动失败**，这是既有行为（配置面完整优先），要在 USAGE §3 的升级说明里写一句。
- `config.rs` 的 `RuntimeFile` 加 `log: LogFile`（嵌套结构，与 `BizConfig` 同一套校验风格），`validate()` 里查：`file_rotate` 只接受 `daily|never`、`file_keep_days <= 3650`、`file: true` 时 `file_dir` 非空、级别字符串能被 `EnvFilter::try_new` 解析（**启动就报错，不要静默回落默认级别**）。
- `server/.env.example` 补 `RTP_LOG_*` 注释块。

### 改动清单

- 新增 `server/src/logging.rs`：`setup(&LogConfig) -> anyhow::Result<WorkerGuards>`（把 guard 交回 `main` 持有），内部按 `console`/`file` 组装 registry；`rotate`、级别解析、旧文件清理各留一个可单测的纯函数。
- `server/src/main.rs`：删掉现有 `fmt().init()`，改成 `let _guards = logging::setup(&config.log)?;`（放在 `Config::load()` **之后**——配置没读到就用不上文件配置；启动早期的几条错误先靠 `eprintln!`/`expect` 输出，可接受）。
- `server/src/config.rs`：`LogFile` 结构 + 校验 + 单测。
- `server/config/default.yaml`、`server/.env.example`：新增段。
- `server/Cargo.toml`：`tracing-appender = "0.2"`；`tracing-subscriber` 加 `json` feature（`registry` 随 `fmt` 已有）。
- 旧文件清理：`logging.rs` 里按文件名后缀日期比较，删除时 `info!(deleted = n, "清理过期日志文件")`，与 `retain.rs` 的日志口径一致。

### 验证清单（做完必须逐条跑）

1. **级别分设**：`console_level=warn`、`file_level=debug` → 触发一次登录，`debug!` 行只在文件里出现，stdout 没有。
2. **两个通道互不影响**：`file: false` 时行为与现在完全一致（回归现有 `grep rid=` 排障路径）。
3. **非法级别启动即失败**：`console_level=nonsense` → 进程退出并指出字段名，不是悄悄用默认级别。
4. **滚动与命名**：把系统日期跨过一天（或单测直接断言 `rolling::daily` 产出的文件名后缀）→ 出现 `rtemp-server.log.<date>`，且当天文件继续追加。
5. **旧文件回收**：目录里手造 `rtemp-server.log.2020-01-01` + `keep_days: 14` → 启动后被删；`keep_days: 0` → 不删。
6. **不丢日志**：`kill -TERM` 前打一条 `info!`，确认最后一行在文件里（验证 guard 生命周期）；再压一批请求（`ab`/`hey` 打 `/api/site`）确认 non_blocking 没丢行。
7. **不阻塞请求**：`hey -z 5s -c 50 localhost:8080/api/site`，`file: true` + `file_level: debug` 与 `file: false` 两次 p50 差异应在噪声内。
8. **非 TTY 无转义**：`cargo run | cat` → 管道里没有 `\033[`；交互终端里仍有颜色。
9. 全量回归：`cargo test`（现 60 条）、`cargo clippy --all-targets` 0 告警、`cargo fmt --check`。

### 文档同步

- `docs/USAGE.md` §3 配置项：新增 `runtime.log` 段 + 升级说明（老配置缺段会启动失败）。
- `docs/USAGE.md` §8 常见问题 / 排障那段：文件日志打开后按 `"rid"` 字段检索（`jq 'select(.rid=="…")'`），文本 stdout 仍是 `grep rid=`。
- `docs/USAGE.md` §6 部署检查单：加一条"需要留档就打开 `log.file` 并设 `file_keep_days`，或把 stdout 交给平台采集；`server/data/` 已在 .gitignore"。
- `docs/TECH.md` 依赖表：`tracing-appender`。

### 顺手可做（同一批，非必须）

- 要不要给 `/api/*` 加一行 access log（`TraceLayer` + 只给 `/api` 前缀、静态资源与 `/uploads` 不记）。**先决定再动**：加了就是"每请求一行"，文件日志量直接翻几十倍，与 `file_level` 默认值得一起定。
