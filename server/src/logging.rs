//! 日志：控制台与文件两条通道，级别各自独立（docs/USAGE.md §3.2）。
//!
//! 为什么分两条：控制台给人看（容器/systemd 前台、开发时 `cargo run`），文件给
//! 事后翻档。两边**格式相同**（纯文本，只差颜色），**级别各自独立**——"屏幕上
//! 只看 warn、文件里留 debug 备查"是常态需求，单个全局 `EnvFilter` 做不到，
//! 因此走 `Registry` + 两个 `fmt::Layer`，每个 layer 各带一个 filter。
//!
//! 三条硬约定（改动前先看）：
//! - **`WorkerGuard` 必须活到进程退出**。`non_blocking` 的后台写线程随 guard 一起
//!   消失，guard 一 drop 之后的文件日志静默丢失（不报错、不 panic）。所以 `setup`
//!   把 guard 包在 `Logging`（`#[must_use]`）里交回 `main`，由它持有；写成
//!   `let _ = setup(..)` 会当场 drop，是本模块最容易踩的坑。drop 时 guard 会等
//!   队列排空（有超时上限），但**不 join 线程**：积压极深时尾部仍可能来不及落盘。
//! - **级别字符串在启动期就校验**（`config.rs` 调 `validate_filter`），非法值直接
//!   启动失败，不静默回落到默认级别——静默回落会让人以为开了 debug 其实没开。
//! - **文件通道默认关闭**（`runtime.log.file: false`）。模版默认跑在开发机/容器里，
//!   默认往磁盘写文件会让使用者莫名其妙。

use std::io::IsTerminal;
use std::path::Path;

use tracing::Subscriber;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::{Context, Filter, SubscriberExt};
use tracing_subscriber::registry::{LookupSpan, Registry};
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::LogConfig;
use crate::error::{AppError, AppResult};

/// 只过滤事件、不拦 span 的 filter 包装。**两层都必须用它。**
///
/// `EnvFilter` 直接挂到某一层时，级别更严的那一层会把 INFO 级的 `http` span 判成
/// `Interest::never`：span 本身仍会被 `Registry` 创建（另一层要它），但这一层的
/// scope 迭代跳过它——结果 `console_level=warn` 时控制台上的 WARN 行**没有
/// `http{rid=…}` 前缀**，而文件里有，"两边 `grep rid=` 一致"当场破产。
/// 这里让 span 一律放行（跟踪开销只是注册一次），级别只在事件这一侧各管各的。
struct EventsOnly(EnvFilter);

impl<S> Filter<S> for EventsOnly
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    // 不覆盖 `callsite_enabled`（默认 `Interest::sometimes`），span 才会被注册
    fn enabled(&self, meta: &tracing::Metadata<'_>, cx: &Context<'_, S>) -> bool {
        // 走 trait 方法而非 `EnvFilter::enabled`（后者收的是它自己的 FilterContext）
        meta.is_span() || <EnvFilter as Filter<S>>::enabled(&self.0, meta, cx)
    }
}

/// 文件通道的主文件名。`Rotation::DAILY` 会在后面追加 `.YYYY-MM-DD`（UTC 日期），
/// 所以下面的 `ROTATED_PREFIX` 必须与它一致，否则旧文件清理认不出来。
const FILE_BASE: &str = "rtemp-server.log";
const ROTATED_PREFIX: &str = "rtemp-server.log.";

/// access log 的 target：`api/access.rs` 用它打，本模块按它把 access 行分流到
/// 独立文件（主日志文件不收，控制台照收——前台部署时人就想看一眼请求行）。
pub const ACCESS_TARGET: &str = "rtemp_server::access";
/// access 通道的兜底级别：`access=true` 就是要看请求行，默认 info 别让人再配一遍
const ACCESS_DEFAULT: &str = "info";

/// 只放行 access 事件的 filter（span 一律放行，理由同 [`EventsOnly`]）。
struct OnlyAccess(EnvFilter);

impl<S> Filter<S> for OnlyAccess
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn enabled(&self, meta: &tracing::Metadata<'_>, cx: &Context<'_, S>) -> bool {
        // span 一律放行（同 EventsOnly），否则 access 文件里的 WARN 行会缺 http{rid=} 前缀
        (meta.is_span() || meta.target().starts_with(ACCESS_TARGET))
            && <EnvFilter as Filter<S>>::enabled(&self.0, meta, cx)
    }
}

/// 主日志文件层的 filter：access 行有自己家的文件，混进来只会把业务日志冲散
/// （控制台不过滤，所以前台仍能看到）。span 一律放行，理由同 [`EventsOnly`]。
struct ExcludeAccess(EnvFilter);

impl<S> Filter<S> for ExcludeAccess
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn enabled(&self, meta: &tracing::Metadata<'_>, cx: &Context<'_, S>) -> bool {
        !(meta.is_event() && meta.target().starts_with(ACCESS_TARGET))
            && <EnvFilter as Filter<S>>::enabled(&self.0, meta, cx)
    }
}

/// 级别没配、`RUST_LOG` 也没设时的兜底：debug 构建吵一点（开发用），release 安静。
const CONSOLE_DEFAULT_DEBUG: &str = "rtemp_server=debug,tower_http=debug";
const CONSOLE_DEFAULT_RELEASE: &str = "rtemp_server=info,tower_http=warn";
/// 文件是留档用的，默认 info：`debug!` 那些细节要显式调级别才进文件
const FILE_DEFAULT: &str = "rtemp_server=info,tower_http=warn";

type BoxedLayer = Box<dyn Layer<Registry> + Send + Sync + 'static>;

/// 订阅者句柄，见模块头关于 `WorkerGuard` 生命周期的说明。
/// `#[must_use]`：`let _ = setup(..)` 会当场 drop guard、文件日志从此静默，
/// 这正是本模块最容易踩的坑，交给编译器拦。
#[must_use = "WorkerGuard 一 drop 文件日志就停，句柄必须持有到进程退出"]
pub struct Logging {
    _file_guard: Option<tracing_appender::non_blocking::WorkerGuard>,
    /// access 通道自己的 guard：同样必须持有到进程退出，否则 access.log 静默停写
    _access_file_guard: Option<tracing_appender::non_blocking::WorkerGuard>,
}

/// 级别串归一化：按 `,` 拆段、逐段 `trim`、丢掉空段再拼回。
///
/// `EnvFilter` 自己只丢空段、**不 trim 其余片段**，所以 `"debug, info"` 会被解析成
/// target 名为 `" info"` 的指令——合法、不报错、永远不匹配，正是本模块要消灭的
/// "以为开了其实没开"。校验与实际装配必须走同一个归一化，否则两边接受集不一致。
fn normalize_spec(spec: &str) -> String {
    spec.split(',')
        .map(|seg| match seg.split_once('=') {
            Some((target, level)) => format!("{}={}", target.trim(), level.trim()),
            None => seg.trim().to_string(),
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

/// 只校验不消费：给 `config.rs` 启动期 fail-fast 用。空串合法（表示"回落到
/// `RUST_LOG`"），非空必须能解析成 `EnvFilter`。
pub fn validate_filter(spec: &str, field: &str) -> AppResult<()> {
    let spec = normalize_spec(spec);
    if spec.is_empty() {
        return Ok(());
    }
    EnvFilter::try_new(&spec)
        .map_err(|e| AppError::Internal(anyhow::anyhow!("{field} 无效: {spec}（{e}）")))?;
    Ok(())
}

/// 某个通道的最终级别：显式配置 > `RUST_LOG` > 构建默认。
///
/// 优先级必须定死，否则两个入口一定打架（`RUST_LOG` 保留"总闸 + 兜底"的角色，
/// 单通道配置是更精确的那一层）。
/// 返回（过滤器，实际生效的级别串）——级别串留着给"两条通道都是 off"的自检用。
fn resolve_filter(explicit: &str, build_default: &str) -> AppResult<(EnvFilter, String)> {
    let explicit = normalize_spec(explicit);
    let from_env = normalize_spec(&std::env::var("RUST_LOG").unwrap_or_default());
    let spec = if !explicit.is_empty() {
        explicit
    } else if !from_env.is_empty() {
        from_env
    } else {
        build_default.to_string()
    };
    let filter = EnvFilter::try_new(&spec).map_err(|e| {
        AppError::Internal(anyhow::anyhow!(
            "日志级别 \"{spec}\" 无效: {e}（docs/USAGE.md §3.2）"
        ))
    })?;
    Ok((filter, spec))
}

/// 启动时清理过期滚动文件：文件名后缀日期早于 `today - keep_days` 的删掉。
///
/// - `keep_days = 0` 一律不动（与业务配置 `audit.retention_days` 同口径）。
/// - 只认带日期后缀的滚动文件；`file_rotate: never` 那个不带后缀的主文件永不删
///   （它可能还在写，删了进程会一直往已 unlink 的 inode 里写）。
/// - 任何异常都只记进 `Cleanup::problems`（由 `setup` 在订阅者就绪后补 warn），
///   不挡启动：日志回收是维护动作，不该让服务起不来。
#[derive(Default)]
pub struct Cleanup {
    pub removed: u32,
    /// 没能处理的异常（目录列不出来、单个文件删不掉）。**不挡启动**：日志回收是
    /// 维护动作，服务起不来比留几个旧文件严重得多。此时订阅者还没装好，
    /// 只能带回 `setup` 在 `init()` 之后补打。
    pub problems: Vec<String>,
}

/// `prefix` 是滚动文件名前缀（主日志 `rtemp-server.log.`，access 是 `access.log.`）：
/// 同一目录里躺着两种文件，各认各的前缀才不会互相删。
pub fn cleanup_old_files(dir: &Path, keep_days: u32, prefix: &str) -> Cleanup {
    let mut report = Cleanup::default();
    if keep_days == 0 {
        return report;
    }
    let Some(delta) = chrono::TimeDelta::try_days(keep_days as i64) else {
        return report;
    };
    let cutoff = chrono::Utc::now().date_naive() - delta;
    let Ok(entries) = std::fs::read_dir(dir) else {
        // 目录能建能写但列不出来（权限 0733 之类）：写日志没事，清理做不了而已
        report.problems.push(format!(
            "读取日志目录 {} 失败，跳过旧文件清理",
            dir.display()
        ));
        return report;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(suffix) = name.strip_prefix(prefix) else {
            continue;
        };
        let Ok(day) = chrono::NaiveDate::parse_from_str(suffix, "%Y-%m-%d") else {
            continue;
        };
        if day >= cutoff {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => report.removed += 1,
            Err(e) => report.problems.push(format!(
                "过期日志文件删除失败 {}: {e}",
                entry.path().display()
            )),
        }
    }
    report
}

/// 按配置装配订阅者。返回的 `Logging` 必须由 `main` 持有到进程退出。
pub fn setup(cfg: &LogConfig) -> AppResult<Logging> {
    let mut layers: Vec<BoxedLayer> = Vec::new();
    let mut guard = None;
    let mut access_file_guard = None;
    let mut cleanup = Cleanup::default();
    let mut access_problems: Vec<String> = Vec::new();
    let mut access_removed = 0u32;
    // 两条通道实际生效的级别串，留着做"全都 off"的自检
    let mut specs: Vec<String> = Vec::new();

    if cfg.console {
        let (filter, spec) = resolve_filter(
            &cfg.console_level,
            if cfg!(debug_assertions) {
                CONSOLE_DEFAULT_DEBUG
            } else {
                CONSOLE_DEFAULT_RELEASE
            },
        )?;
        specs.push(spec);
        layers.push(Box::new(
            fmt::layer()
                // 非 TTY（管道、systemd journal、docker logs）必须关 ANSI，
                // 否则日志里全是 \033[2m 这类转义序列
                .with_ansi(std::io::stdout().is_terminal())
                .with_filter(EventsOnly(filter)),
        ));
    }

    if cfg.file {
        let dir = Path::new(&cfg.file_dir);
        // 与 upload_dir 同一套做法：目录不可用要在启动时就炸，而不是第一条日志才丢
        std::fs::create_dir_all(dir).map_err(|e| {
            AppError::Internal(anyhow::anyhow!("日志目录 {} 不可用: {e}", dir.display()))
        })?;
        cleanup = cleanup_old_files(dir, cfg.file_keep_days, ROTATED_PREFIX);
        // 用 builder 而不是 `rolling::daily`：后者内部是 `expect`，只读卷/属主不对
        // 这类情况只会甩出 "initializing rolling file appender failed"，路径与 errno
        // 全丢，连 main 里那句 expect 文案都印不出来
        let rotation = if cfg.file_rotate == "never" {
            Rotation::NEVER
        } else {
            // 配置校验已把取值限死在 daily|never，daily 之外的一律按 daily
            Rotation::DAILY
        };
        let appender = RollingFileAppender::builder()
            .rotation(rotation)
            .filename_prefix(FILE_BASE)
            .build(dir)
            .map_err(|e| {
                AppError::Internal(anyhow::anyhow!("日志文件 {} 不可用: {e}", dir.display()))
            })?;
        // 磁盘 IO 交给后台线程：请求线程不该为写日志排队。
        // `lossy(false)`：队列（默认 12.8 万行）满时宁可反压，也不要像默认那样
        // 静默丢行——丢掉的正好是出事那一段，而且没有任何提示
        let (writer, file_guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
            .lossy(false)
            .finish(appender);
        guard = Some(file_guard);
        let (filter, spec) = resolve_filter(&cfg.file_level, FILE_DEFAULT)?;
        specs.push(spec);
        layers.push(Box::new(
            // 与控制台同一种文本格式（时间戳 + 级别 + target + span 字段），只差
            // 没有颜色：`grep rid=` 这一条排障口径在 stdout 和文件里完全一致，
            // 不用为文件日志再学一套 jq 语法
            // access 行有独立文件，主日志不混（控制台那份照旧，见 ACCESS_TARGET 说明）
            fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(ExcludeAccess(filter)),
        ));
    }

    // access log：独立文件、独立级别，轮转与保留沿用主日志那两个键
    // （同一份磁盘、同一套回收策略，再配一遍只会配漏）
    if cfg.access {
        let path = Path::new(&cfg.access_file);
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let base = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "access.log".to_string());
        std::fs::create_dir_all(dir).map_err(|e| {
            AppError::Internal(anyhow::anyhow!(
                "access 日志目录 {} 不可用: {e}",
                dir.display()
            ))
        })?;
        let access_cleanup = cleanup_old_files(dir, cfg.file_keep_days, &format!("{base}."));
        let appender = RollingFileAppender::builder()
            .rotation(if cfg.file_rotate == "never" {
                Rotation::NEVER
            } else {
                Rotation::DAILY
            })
            .filename_prefix(&base)
            .build(dir)
            .map_err(|e| {
                AppError::Internal(anyhow::anyhow!(
                    "access 日志文件 {} 不可用: {e}",
                    path.display()
                ))
            })?;
        let (writer, access_guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
            .lossy(false)
            .finish(appender);
        access_file_guard = Some(access_guard);
        let (filter, spec) = resolve_filter(&cfg.access_level, ACCESS_DEFAULT)?;
        specs.push(spec);
        layers.push(Box::new(
            fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(OnlyAccess(filter)),
        ));
        for problem in &access_cleanup.problems {
            access_problems.push(problem.clone());
        }
        access_removed = access_cleanup.removed;
    }

    tracing_subscriber::registry().with(layers).init();

    // 订阅者就绪后才说得上话：清理结果、通道状态各一条，方便确认"到底开没开"
    // 两条通道的级别都是 off 时连这条自证日志都发不出来，只能走 stderr 说一声
    if !specs.is_empty() && specs.iter().all(|s| s == "off") {
        eprintln!(
            "警告：两条通道的级别都是 off（runtime.log.console_level / file_level），\
             进程不会输出任何日志"
        );
    }
    for problem in cleanup.problems.iter().chain(access_problems.iter()) {
        tracing::warn!("{problem}");
    }
    if access_removed > 0 {
        tracing::info!(
            deleted = access_removed,
            days = cfg.file_keep_days,
            "清理过期 access 日志文件"
        );
    }
    if cleanup.removed > 0 {
        tracing::info!(
            deleted = cleanup.removed,
            days = cfg.file_keep_days,
            "清理过期日志文件"
        );
    }
    tracing::info!(
        console = cfg.console,
        file = cfg.file,
        file_dir = if cfg.file { &cfg.file_dir } else { "-" },
        rotate = if cfg.file { &cfg.file_rotate } else { "-" },
        access = cfg.access,
        access_file = if cfg.access { &cfg.access_file } else { "-" },
        "logging initialized"
    );
    Ok(Logging {
        _file_guard: guard,
        _access_file_guard: access_file_guard,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 级别优先级：显式配置 > RUST_LOG > 构建默认
    #[test]
    fn filter_precedence_is_explicit_then_rust_log() {
        let prev = std::env::var("RUST_LOG").ok();
        unsafe { std::env::set_var("RUST_LOG", "warn") };

        // 显式配置赢
        let f = resolve_filter("rtemp_server=trace", CONSOLE_DEFAULT_RELEASE)
            .unwrap()
            .0;
        assert!(f.to_string().contains("trace"), "{f}");
        // 显式留空 → RUST_LOG
        let f = resolve_filter("", CONSOLE_DEFAULT_RELEASE).unwrap().0;
        assert_eq!(f.to_string(), "warn");
        // 两者都没有 → 构建默认
        unsafe { std::env::remove_var("RUST_LOG") };
        let f = resolve_filter(" ", CONSOLE_DEFAULT_RELEASE).unwrap().0;
        assert_eq!(f.to_string(), CONSOLE_DEFAULT_RELEASE);

        match prev {
            Some(v) => unsafe { std::env::set_var("RUST_LOG", v) },
            None => unsafe { std::env::remove_var("RUST_LOG") },
        }
    }

    /// 写坏的级别必须报错（启动期由 config 调用它 fail-fast）；空串表示回落、合法。
    ///
    /// 注意 `EnvFilter` 的语义边界：裸词是 **target 名**不是级别，所以 `nfo` 这种
    /// 拼错的级别合法但一条都不打（`EnvFilter` 自己不会拦）。这一条写进
    /// docs/USAGE.md §3.2，比在这里猜用户想写什么更诚实。
    #[test]
    fn validate_filter_rejects_garbage() {
        assert!(validate_filter("", "runtime.log.console_level").is_ok());
        assert!(validate_filter("info", "runtime.log.console_level").is_ok());
        assert!(validate_filter("rtemp_server=debug,sqlx=warn", "x").is_ok());
        // 有 target 但级别名不存在 → EnvFilter 解析失败
        let err = validate_filter("rtemp_server=nonsense", "runtime.log.file_level").unwrap_err();
        assert!(
            err.to_string().contains("runtime.log.file_level"),
            "报错要指出是哪个字段: {err}"
        );
        assert!(
            validate_filter("rtemp_server", "x").is_ok(),
            "裸 target 名合法（该 target 全开）"
        );
    }

    /// 逗号后的空格必须被吃掉：`EnvFilter` 不 trim，不归一化就会变成
    /// `" info"` 这种永不匹配的 target，静默失效（`normalize_spec` 的注释）。
    #[test]
    fn filter_spec_normalizes_whitespace_around_commas() {
        assert_eq!(normalize_spec("debug, info"), "debug,info");
        assert_eq!(normalize_spec(" a = debug ,, b=warn "), "a=debug,b=warn");
        assert_eq!(normalize_spec("  ,  "), "");
        // 归一化前会被 EnvFilter 收成"合法但不匹配"的指令，归一化后必须真能用
        assert!(validate_filter("rtemp_server=debug, sqlx=warn", "x").is_ok());
        let (f, spec) = resolve_filter("rtemp_server=debug, sqlx=warn", "off").unwrap();
        assert_eq!(spec, "rtemp_server=debug,sqlx=warn", "归一化后的串要可见");
        assert!(f.to_string().contains("sqlx=warn"), "{f}");
    }

    /// 级别更严的那一层不能顺手把 span 也拦掉：`console_level=warn` 时 WARN 行必须
    /// 还带着 `http{rid=…}`，否则"两边 `grep rid=` 一致"就是空话（见 `EventsOnly`）。
    #[test]
    fn strict_filter_keeps_span_context() {
        use std::io::Write;
        use std::sync::{Arc, Mutex};

        #[derive(Clone, Default)]
        struct Buf(Arc<Mutex<Vec<u8>>>);
        impl Write for Buf {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().write(b)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.0.lock().unwrap().flush()
            }
        }

        let buf = Buf::default();
        let strict = fmt::layer()
            .with_ansi(false)
            .with_writer({
                let buf = buf.clone();
                move || buf.clone()
            })
            .with_filter(EventsOnly(EnvFilter::try_new("warn").unwrap()));
        let subscriber = tracing_subscriber::registry().with(strict);
        tracing::subscriber::with_default(subscriber, || {
            let rid = "abc123";
            let span = tracing::info_span!("http", rid = %rid);
            let _entered = span.enter();
            tracing::warn!("boom");
            tracing::info!("below level");
        });
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        assert!(
            text.contains("boom") && text.contains("http{rid=abc123}"),
            "严格级别那层的 WARN 行丢了 span 上下文: {text}"
        );
        assert!(!text.contains("below level"), "级别还是要各管各的: {text}");
    }

    /// 旧文件清理：按文件名日期删，主文件与不认识的名字不动，0 = 全不清
    #[test]
    fn cleanup_removes_only_expired_rotated_files() {
        let dir = std::env::temp_dir().join(format!("rtemp-log-cleanup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let today = chrono::Utc::now().date_naive();
        let touch = |name: &str| {
            std::fs::write(dir.join(name), b"x").unwrap();
        };
        let stale = format!(
            "{ROTATED_PREFIX}{}",
            today - chrono::TimeDelta::try_days(60).unwrap()
        );
        let fresh = format!(
            "{ROTATED_PREFIX}{}",
            today - chrono::TimeDelta::try_days(1).unwrap()
        );
        touch(&stale);
        touch(&fresh);
        touch(FILE_BASE); // never 模式的主文件
        touch(&format!("{ROTATED_PREFIX}not-a-date"));

        // keep_days=0：一条不动
        assert_eq!(cleanup_old_files(&dir, 0, ROTATED_PREFIX).removed, 0);
        assert!(dir.join(&stale).exists());

        // keep_days=14：只有 60 天前的那条该消失
        let report = cleanup_old_files(&dir, 14, ROTATED_PREFIX);
        assert_eq!(report.removed, 1, "problems: {:?}", report.problems);
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert!(!dir.join(&stale).exists(), "过期滚动文件应被删除");
        assert!(dir.join(&fresh).exists(), "未过期的不能动");
        assert!(dir.join(FILE_BASE).exists(), "主文件永远不删");
        assert!(dir.join(format!("{ROTATED_PREFIX}not-a-date")).exists());

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 滚动命名必须与 `cleanup_old_files` 认的前缀一致，否则清理永远认不出文件
    #[test]
    fn rotated_name_matches_cleanup_prefix() {
        let dir = std::env::temp_dir().join(format!("rtemp-log-rotate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 必须与 setup 里用的是同一条构造路径，否则命名对齐测的是个假想敌
        let mut appender = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix(FILE_BASE)
            .build(&dir)
            .unwrap();
        use std::io::Write;
        writeln!(appender, "line").unwrap();
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names.len(), 1, "实际文件: {names:?}");
        let name = &names[0];
        let suffix = name
            .strip_prefix(ROTATED_PREFIX)
            .unwrap_or_else(|| panic!("滚动文件名应以 {ROTATED_PREFIX} 开头，实际 {name}"));
        assert!(
            chrono::NaiveDate::parse_from_str(suffix, "%Y-%m-%d").is_ok(),
            "后缀必须是 YYYY-MM-DD，实际 {suffix}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
