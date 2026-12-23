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
//!   把 guard 包在 `Logging` 里交回 `main`，由它持有；写成 `let _ = setup(..)`
//!   会当场 drop，是本模块最容易踩的坑。
//! - **级别字符串在启动期就校验**（`config.rs` 调 `validate_filter`），非法值直接
//!   启动失败，不静默回落到默认级别——静默回落会让人以为开了 debug 其实没开。
//! - **文件通道默认关闭**（`runtime.log.file: false`）。模版默认跑在开发机/容器里，
//!   默认往磁盘写文件会让使用者莫名其妙。

use std::io::IsTerminal;
use std::path::Path;

use tracing_subscriber::Layer;
use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::Registry;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::LogConfig;
use crate::error::{AppError, AppResult};

/// 文件通道的主文件名。`rolling::daily` 会在后面追加 `.YYYY-MM-DD`（UTC 日期），
/// 所以下面的 `ROTATED_PREFIX` 必须与它一致，否则旧文件清理认不出来。
const FILE_BASE: &str = "rtemp-server.log";
const ROTATED_PREFIX: &str = "rtemp-server.log.";

/// 级别没配、`RUST_LOG` 也没设时的兜底：debug 构建吵一点（开发用），release 安静。
const CONSOLE_DEFAULT_DEBUG: &str = "rtemp_server=debug,tower_http=debug";
const CONSOLE_DEFAULT_RELEASE: &str = "rtemp_server=info,tower_http=warn";
/// 文件是留档用的，默认 info：`debug!` 那些细节要显式调级别才进文件
const FILE_DEFAULT: &str = "rtemp_server=info,tower_http=warn";

type BoxedLayer = Box<dyn Layer<Registry> + Send + Sync + 'static>;

/// 订阅者句柄，见模块头关于 `WorkerGuard` 生命周期的说明。
pub struct Logging {
    _file_guard: Option<tracing_appender::non_blocking::WorkerGuard>,
}

/// 只校验不消费：给 `config.rs` 启动期 fail-fast 用。空串合法（表示"回落到
/// `RUST_LOG`"），非空必须能解析成 `EnvFilter`。
pub fn validate_filter(spec: &str, field: &str) -> AppResult<()> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Ok(());
    }
    EnvFilter::try_new(spec)
        .map_err(|e| AppError::Internal(anyhow::anyhow!("{field} 无效: {spec}（{e}）")))?;
    Ok(())
}

/// 某个通道的最终级别：显式配置 > `RUST_LOG` > 构建默认。
///
/// 优先级必须定死，否则两个入口一定打架（`RUST_LOG` 保留"总闸 + 兜底"的角色，
/// 单通道配置是更精确的那一层）。
fn resolve_filter(explicit: &str, build_default: &str) -> AppResult<EnvFilter> {
    let explicit = explicit.trim();
    let spec = if !explicit.is_empty() {
        explicit.to_string()
    } else {
        std::env::var("RUST_LOG")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| build_default.to_string())
    };
    EnvFilter::try_new(&spec).map_err(|e| {
        AppError::Internal(anyhow::anyhow!(
            "日志级别 \"{spec}\" 无效: {e}（docs/USAGE.md §3.2）"
        ))
    })
}

/// 启动时清理过期滚动文件：文件名后缀日期早于 `today - keep_days` 的删掉。
///
/// - `keep_days = 0` 一律不动（与业务配置 `audit.retention_days` 同口径）。
/// - 只认带日期后缀的滚动文件；`file_rotate: never` 那个不带后缀的主文件永不删
///   （它可能还在写，删了进程会一直往已 unlink 的 inode 里写）。
/// - 单个文件删不掉只 warn，不挡启动：日志回收是维护动作，不该让服务起不来。
pub fn cleanup_old_files(dir: &Path, keep_days: u32) -> AppResult<u32> {
    if keep_days == 0 {
        return Ok(0);
    }
    let Some(delta) = chrono::TimeDelta::try_days(keep_days as i64) else {
        return Ok(0);
    };
    let cutoff = chrono::Utc::now().date_naive() - delta;
    let mut removed = 0u32;
    let entries = std::fs::read_dir(dir).map_err(|e| {
        AppError::Internal(anyhow::anyhow!("读取日志目录 {} 失败: {e}", dir.display()))
    })?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(suffix) = name.strip_prefix(ROTATED_PREFIX) else {
            continue;
        };
        let Ok(day) = chrono::NaiveDate::parse_from_str(suffix, "%Y-%m-%d") else {
            continue;
        };
        if day >= cutoff {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => removed += 1,
            Err(e) => {
                tracing::warn!(file = %entry.path().display(), error = %e, "过期日志文件删除失败")
            }
        }
    }
    Ok(removed)
}

/// 按配置装配订阅者。返回的 `Logging` 必须由 `main` 持有到进程退出。
pub fn setup(cfg: &LogConfig) -> AppResult<Logging> {
    let mut layers: Vec<BoxedLayer> = Vec::new();
    let mut guard = None;
    let mut cleaned = 0u32;

    if cfg.console {
        layers.push(Box::new(
            fmt::layer()
                // 非 TTY（管道、systemd journal、docker logs）必须关 ANSI，
                // 否则日志里全是 \033[2m 这类转义序列
                .with_ansi(std::io::stdout().is_terminal())
                .with_filter(resolve_filter(
                    &cfg.console_level,
                    if cfg!(debug_assertions) {
                        CONSOLE_DEFAULT_DEBUG
                    } else {
                        CONSOLE_DEFAULT_RELEASE
                    },
                )?),
        ));
    }

    if cfg.file {
        let dir = Path::new(&cfg.file_dir);
        // 与 upload_dir 同一套做法：目录不可用要在启动时就炸，而不是第一条日志才丢
        std::fs::create_dir_all(dir).map_err(|e| {
            AppError::Internal(anyhow::anyhow!("日志目录 {} 不可用: {e}", dir.display()))
        })?;
        cleaned = cleanup_old_files(dir, cfg.file_keep_days)?;
        let appender = match cfg.file_rotate.as_str() {
            "never" => tracing_appender::rolling::never(dir, FILE_BASE),
            // 配置校验已把取值限死在 daily|never，这里 daily 之外的一律按 daily
            _ => tracing_appender::rolling::daily(dir, FILE_BASE),
        };
        // 磁盘 IO 交给后台线程：请求线程不该为写日志排队
        let (writer, file_guard) = tracing_appender::non_blocking(appender);
        guard = Some(file_guard);
        layers.push(Box::new(
            // 与控制台同一种文本格式（时间戳 + 级别 + target + span 字段），只差
            // 没有颜色：`grep rid=` 这一条排障口径在 stdout 和文件里完全一致，
            // 不用为文件日志再学一套 jq 语法
            fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(resolve_filter(&cfg.file_level, FILE_DEFAULT)?),
        ));
    }

    tracing_subscriber::registry().with(layers).init();

    // 订阅者就绪后才说得上话：清理结果、通道状态各一条，方便确认"到底开没开"
    if cleaned > 0 {
        tracing::info!(
            deleted = cleaned,
            days = cfg.file_keep_days,
            "清理过期日志文件"
        );
    }
    tracing::info!(
        console = cfg.console,
        file = cfg.file,
        file_dir = if cfg.file { &cfg.file_dir } else { "-" },
        rotate = if cfg.file { &cfg.file_rotate } else { "-" },
        "logging initialized"
    );
    Ok(Logging { _file_guard: guard })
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
        let f = resolve_filter("rtemp_server=trace", CONSOLE_DEFAULT_RELEASE).unwrap();
        assert!(f.to_string().contains("trace"), "{f}");
        // 显式留空 → RUST_LOG
        let f = resolve_filter("", CONSOLE_DEFAULT_RELEASE).unwrap();
        assert_eq!(f.to_string(), "warn");
        // 两者都没有 → 构建默认
        unsafe { std::env::remove_var("RUST_LOG") };
        let f = resolve_filter(" ", CONSOLE_DEFAULT_RELEASE).unwrap();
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
        assert_eq!(cleanup_old_files(&dir, 0).unwrap(), 0);
        assert!(dir.join(&stale).exists());

        // keep_days=14：只有 60 天前的那条该消失
        assert_eq!(cleanup_old_files(&dir, 14).unwrap(), 1);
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
        let mut appender = tracing_appender::rolling::daily(&dir, FILE_BASE);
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
