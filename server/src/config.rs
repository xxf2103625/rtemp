//! 运行时配置：`config/default.yaml` 的 `runtime` 段给默认值（唯一默认值入口），
//! `RTP_*` 环境变量覆盖（部署侧优先）。业务配置默认值在同文件的 `biz` 段。
//! 启动 fail-fast：空/出厂 JWT 密钥、非法数值、坏 CORS origin、biz 默认值非法，
//! 一律启动即退出（配置错误不降级跑，docs/DB.md §2）。

use serde::Deserialize;

use crate::biz_config::BizConfig;
use crate::error::{AppError, AppResult};

/// 出厂开发密钥：release 构建拒绝该值启动（伪造 token 风险，docs/USAGE.md §6）
pub const DEV_JWT_SECRET: &str = "rtemp-dev-secret-change-me";

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    /// memory-store feature 构建不连库，字段保留仅为配置面完整
    #[cfg_attr(feature = "memory-store", allow(dead_code))]
    pub database_url: String,
    /// PG 连接池上限；memory-store 构建不建池，同样只作配置面完整
    #[cfg_attr(feature = "memory-store", allow(dead_code))]
    pub db_max_connections: u32,
    /// 单个 `/api` 请求从进来到响应头就绪的上限；零 = 不限制（那层不挂）
    pub request_timeout: std::time::Duration,
    /// 单条 SQL 的上限（建连接时 `set statement_timeout`）；零 = 交给 PG 默认。
    /// memory-store 构建不建池，字段保留仅为配置面完整
    #[cfg_attr(feature = "memory-store", allow(dead_code))]
    pub db_statement_timeout: std::time::Duration,
    pub jwt_secret: String,
    pub jwt_expires_secs: i64,
    pub cors_origins: Vec<String>,
    /// 可信反向代理（`runtime.trusted_proxies`）。空表 = 不信任任何代理，
    /// `X-Forwarded-For` 一律忽略，见 src/client_ip.rs
    pub trusted_proxies: crate::client_ip::TrustedProxies,
    pub static_dir: String,
    /// 上传件落盘目录（经 `/uploads/*` 公开读）与单文件上限
    pub upload_dir: String,
    pub upload_max_mb: u32,
    /// 日志通道配置（控制台/文件双通道，见 src/logging.rs）
    pub log: LogConfig,
}

/// `runtime.log` 段：两条通道各自独立开关与级别。
///
/// 级别字符串原样存着，解析与校验在 `logging::validate_filter`（启动期 fail-fast）；
/// 空串是合法值，含义是"回落到 `RUST_LOG`"。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogConfig {
    pub console: bool,
    pub console_level: String,
    pub file: bool,
    pub file_dir: String,
    pub file_level: String,
    /// `daily`（每天换文件）| `never`（单文件）
    pub file_rotate: String,
    /// 启动时删除后缀日期早于 N 天的滚动文件；0 = 不清理
    pub file_keep_days: u32,
    /// `/api` 的 access log（每请求一行，默认开）。关掉时连中间件都不挂（零开销），
    /// 高流量部署用它换磁盘，见 `api/access.rs`
    pub access: bool,
    /// access log 的独立文件路径（轮转与保留沿用 `file_rotate` / `file_keep_days`）
    pub access_file: String,
    /// access 行的级别（access 固定用 info 打，低于 info 就等于不落盘）
    pub access_level: String,
}

/// `config/default.yaml` 全文（两段都必须完整，deny_unknown_fields 防手滑）
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConfig {
    pub runtime: RuntimeFile,
    pub biz: BizConfig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeFile {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub db_max_connections: u32,
    /// 单个 `/api` 请求的上限（秒），0 = 不限制
    pub request_timeout_secs: u64,
    /// 单条 SQL 的上限（秒），0 = 交给 PG 默认；必须小于上面那个
    pub db_statement_timeout_secs: u64,
    pub jwt_secret: String,
    pub jwt_expires_secs: i64,
    /// 显式允许出厂密钥跑 release（默认 false；debug 构建隐式放行、仅告警）
    pub allow_dev_jwt_secret: bool,
    pub cors_origins: Vec<String>,
    /// IP 或 CIDR 的列表；默认 `[]`（不信任任何代理）
    pub trusted_proxies: Vec<String>,
    pub static_dir: String,
    pub upload_dir: String,
    pub upload_max_mb: u32,
    pub log: LogConfig,
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

/// env 数值/布尔覆盖：解析失败返回错误（不 panic、不静默回落）
fn env_parse<T: std::str::FromStr>(key: &str, default: T) -> AppResult<T> {
    match std::env::var(key) {
        Ok(v) => v
            .trim()
            .parse::<T>()
            .map_err(|_| AppError::Internal(anyhow::anyhow!("{key} 无效: {v}"))),
        Err(_) => Ok(default),
    }
}

/// 超时的范围与相互关系：两项各自 0 ~ 300 秒（0 = 关闭该项），且 DB 上限必须**小于**
/// 请求上限——反过来的话永远是请求超时先响（50400），把真正的原因（慢查询、锁等待）
/// 藏起来，部署的人只看到一堆 504
fn check_timeouts(request_secs: u64, statement_secs: u64) -> AppResult<()> {
    for (key, value) in [
        ("request_timeout_secs", request_secs),
        ("db_statement_timeout_secs", statement_secs),
    ] {
        if value > 300 {
            return Err(AppError::Internal(anyhow::anyhow!(
                "{key} 需在 0 ~ 300 之间（0 = 不限制），当前 {value}（见 docs/USAGE.md §3）"
            )));
        }
    }
    if request_secs > 0 && statement_secs >= request_secs {
        return Err(AppError::Internal(anyhow::anyhow!(
            "db_statement_timeout_secs({statement_secs}) 必须小于 request_timeout_secs({request_secs})：\
             否则永远是请求超时先响，看不到真正的数据库错误（见 docs/USAGE.md §3）"
        )));
    }
    Ok(())
}

/// JWT fail-fast：空密钥一律拒绝；出厂值 release 构建致命（debug 仅告警），
/// 除非 allow_dev 显式放行。过期时长必须落在 1s ~ 30d。
fn check_jwt(secret: &str, expires_secs: i64, allow_dev: bool) -> AppResult<()> {
    if secret.trim().is_empty() {
        return Err(AppError::Internal(anyhow::anyhow!(
            "jwt_secret 为空：请设置 runtime.jwt_secret 或 RTP_JWT_SECRET"
        )));
    }
    if !(1..=30 * 86_400).contains(&expires_secs) {
        return Err(AppError::Internal(anyhow::anyhow!(
            "jwt_expires_secs 需在 1 ~ 2592000 之间，当前 {expires_secs}"
        )));
    }
    if secret == DEV_JWT_SECRET && !(allow_dev || cfg!(debug_assertions)) {
        return Err(AppError::Internal(anyhow::anyhow!(
            "jwt_secret 仍是出厂值（任何人都能伪造 token）：改 config/default.yaml 的 \
             runtime.jwt_secret 或设 RTP_JWT_SECRET；演示场景可显式 allow_dev_jwt_secret: true"
        )));
    }
    // 放行出厂密钥时这里不打日志：`Config::load` 跑在 `logging::setup` 之前，全局
    // 订阅者还是 NoSubscriber，warn 会被静默丢掉。告警由 main 用
    // `Config::uses_dev_jwt_secret` 在日志就绪后补发。
    Ok(())
}

/// 连接池上限的合理区间：下限 1（0 会让每个请求 acquire 失败），
/// 上限 100（PG 默认 max_connections 就是 100，再高要先调 PG）。
fn check_pool(max_connections: u32) -> AppResult<()> {
    if !(1..=100).contains(&max_connections) {
        return Err(AppError::Internal(anyhow::anyhow!(
            "db_max_connections 需在 1 ~ 100 之间，当前 {max_connections}\
             （上限受 PG max_connections 约束，见 docs/USAGE.md §3）"
        )));
    }
    Ok(())
}

/// 单文件上限 1 ~ 20 MB：下限挡 0（等于谁都传不上来），上限挡手滑输入的天文数字
fn check_upload_mb(max_mb: u32) -> AppResult<u32> {
    if !(1..=20).contains(&max_mb) {
        return Err(AppError::Internal(anyhow::anyhow!(
            "upload_max_mb 需在 1 ~ 20 之间，当前 {max_mb}（见 docs/USAGE.md §3）"
        )));
    }
    Ok(max_mb)
}

/// 日志配置校验：全部在启动期跑，宁可起不来也不要"以为开了其实没开"。
///
/// - 两条通道不能同时关（那样进程日志无处可去，出事只能靠猜）；
/// - `file_rotate` 白名单（写错会让滚动策略静默变成另一种）；
/// - 保留天数上限挡手滑输入的天文数字（0 = 不清理，语义明确）；
/// - 开文件通道却没目录 = 配置写漏；
/// - 级别字符串必须能解析成 `EnvFilter`。
fn check_log(log: &LogConfig) -> AppResult<()> {
    if !log.console && !log.file {
        return Err(AppError::Internal(anyhow::anyhow!(
            "runtime.log.console 与 runtime.log.file 不能同时为 false：那样日志无处可去"
        )));
    }
    if !matches!(log.file_rotate.as_str(), "daily" | "never") {
        return Err(AppError::Internal(anyhow::anyhow!(
            "runtime.log.file_rotate 只能是 daily 或 never，当前 {:?}",
            log.file_rotate
        )));
    }
    if log.file_keep_days > 3650 {
        return Err(AppError::Internal(anyhow::anyhow!(
            "runtime.log.file_keep_days 至多为 3650（0 表示不清理），当前 {}",
            log.file_keep_days
        )));
    }
    if log.file && log.file_dir.trim().is_empty() {
        return Err(AppError::Internal(anyhow::anyhow!(
            "开了 runtime.log.file 却没配 file_dir：不知道往哪写"
        )));
    }
    if log.access && log.access_file.trim().is_empty() {
        return Err(AppError::Internal(anyhow::anyhow!(
            "开了 runtime.log.access 却没配 access_file：不知道往哪写"
        )));
    }
    crate::logging::validate_filter(&log.console_level, "runtime.log.console_level")?;
    crate::logging::validate_filter(&log.file_level, "runtime.log.file_level")?;
    crate::logging::validate_filter(&log.access_level, "runtime.log.access_level")?;
    Ok(())
}

impl Config {
    /// 出厂 JWT 密钥仍在用（只有 debug 构建或显式 `allow_dev_jwt_secret` 才启动得起来）。
    /// `check_jwt` 跑在 `logging::setup` 之前，那时打不出日志，告警由 main 补发。
    pub fn uses_dev_jwt_secret(&self) -> bool {
        self.jwt_secret == DEV_JWT_SECRET
    }
    /// 读 YAML 默认值并应用 RTP_* 覆盖，返回（运行时配置，业务配置默认值）。
    /// 文件路径可用 `RTP_CONFIG_FILE` 指定，默认 `config/default.yaml`。
    pub fn load() -> AppResult<(Self, BizConfig)> {
        let path = env_or("RTP_CONFIG_FILE", "config/default.yaml");
        let text = std::fs::read_to_string(&path)
            .map_err(|e| AppError::Internal(anyhow::anyhow!("读取配置文件 {path} 失败: {e}")))?;
        let file: FileConfig = serde_yaml_ng::from_str(&text)
            .map_err(|e| AppError::Internal(anyhow::anyhow!("配置文件 {path} 无效: {e}")))?;
        let r = file.runtime;
        let jwt_secret = env_or("RTP_JWT_SECRET", &r.jwt_secret);
        let jwt_expires_secs = env_parse("RTP_JWT_EXPIRES_SECS", r.jwt_expires_secs)?;
        let allow_dev = env_parse("RTP_ALLOW_DEV_JWT_SECRET", r.allow_dev_jwt_secret)?;
        check_jwt(&jwt_secret, jwt_expires_secs, allow_dev)?;
        let db_max_connections = env_parse("RTP_DB_MAX_CONNECTIONS", r.db_max_connections)?;
        check_pool(db_max_connections)?;
        let request_timeout_secs = env_parse("RTP_REQUEST_TIMEOUT_SECS", r.request_timeout_secs)?;
        let db_statement_timeout_secs =
            env_parse("RTP_DB_STATEMENT_TIMEOUT_SECS", r.db_statement_timeout_secs)?;
        check_timeouts(request_timeout_secs, db_statement_timeout_secs)?;

        let cors_origins: Vec<String> = env_or("RTP_CORS_ORIGINS", &r.cors_origins.join(","))
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        for o in &cors_origins {
            // 坏 origin 不再静默丢弃（否则整表退化为空 allow list 且零日志）
            axum::http::HeaderValue::from_str(o).map_err(|_| {
                AppError::Internal(anyhow::anyhow!(
                    "CORS origin 无效: {o}（只写 scheme://host[:port]，不带结尾斜杠与路径）"
                ))
            })?;
        }
        // 反代信任表：默认空表 = 谁都不信，XFF 完全忽略（src/client_ip.rs）。
        // 写错的条目启动即失败，不静默丢掉——少一条信任项的表现是"日志里全是代理 IP"，
        // 部署的人往往过很久才发现
        let trusted_proxies = crate::client_ip::TrustedProxies::parse(
            &env_or("RTP_TRUSTED_PROXIES", &r.trusted_proxies.join(","))
                .split(',')
                .map(str::to_string)
                .collect::<Vec<_>>(),
        )
        .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;
        // YAML 默认值本身必须合法（否则首启落库时才炸）
        file.biz.validate()?;

        let log = LogConfig {
            console: env_parse("RTP_LOG_CONSOLE", r.log.console)?,
            console_level: env_or("RTP_LOG_CONSOLE_LEVEL", &r.log.console_level),
            file: env_parse("RTP_LOG_FILE", r.log.file)?,
            file_dir: env_or("RTP_LOG_FILE_DIR", &r.log.file_dir),
            file_level: env_or("RTP_LOG_FILE_LEVEL", &r.log.file_level),
            file_rotate: env_or("RTP_LOG_FILE_ROTATE", &r.log.file_rotate),
            file_keep_days: env_parse("RTP_LOG_FILE_KEEP_DAYS", r.log.file_keep_days)?,
            access: env_parse("RTP_LOG_ACCESS", r.log.access)?,
            access_file: env_or("RTP_LOG_ACCESS_FILE", &r.log.access_file),
            access_level: env_or("RTP_LOG_ACCESS_LEVEL", &r.log.access_level),
        };
        check_log(&log)?;

        Ok((
            Self {
                host: env_or("RTP_HOST", &r.host),
                port: env_parse("RTP_PORT", r.port)?,
                database_url: env_or("RTP_DATABASE_URL", &r.database_url),
                db_max_connections,
                request_timeout: std::time::Duration::from_secs(request_timeout_secs),
                db_statement_timeout: std::time::Duration::from_secs(db_statement_timeout_secs),
                jwt_secret,
                jwt_expires_secs,
                cors_origins,
                trusted_proxies,
                static_dir: env_or("RTP_STATIC_DIR", &r.static_dir),
                upload_dir: env_or("RTP_UPLOAD_DIR", &r.upload_dir),
                upload_max_mb: check_upload_mb(env_parse("RTP_UPLOAD_MAX_MB", r.upload_max_mb)?)?,
                log,
            },
            file.biz,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 出厂默认文件必须可解析且字段完整（默认值唯一入口，改坏文件启动即红）
    #[test]
    fn default_yaml_parses_with_expected_values() {
        // cargo test 的 cwd = server/，正好命中默认路径
        let (cfg, biz) = Config::load().expect("config/default.yaml 解析失败");
        assert_eq!(cfg.port, 8080);
        assert_eq!(
            cfg.database_url,
            "postgres://rtemp:rtemp123@localhost:5432/rtemp"
        );
        assert_eq!(cfg.cors_origins, vec!["http://localhost:5173".to_string()]);
        // 出厂不信任任何代理：反代部署必须自己配（src/client_ip.rs）
        assert!(cfg.trusted_proxies.is_empty());
        // 超时默认值：DB 8s < 请求 10s < 前端 15s，从内到外三层依次兜住
        assert_eq!(cfg.db_statement_timeout, std::time::Duration::from_secs(8));
        assert_eq!(cfg.request_timeout, std::time::Duration::from_secs(10));
        assert_eq!(cfg.db_max_connections, 10);
        assert_eq!(biz.site.name, "rtemp 后台管理");
        assert_eq!(biz.pagination.default_size, 20);
        assert_eq!(biz.password.max_len, 64);
        assert_eq!(
            biz.audit.retention_days, 0,
            "出厂默认永久保留，升级不自动删历史"
        );
        assert_eq!(cfg.upload_max_mb, 2);
        assert!(!cfg.upload_dir.is_empty());
        // 日志：默认只走控制台，文件通道留给部署显式打开（src/logging.rs）
        assert!(cfg.log.console);
        assert!(cfg.log.console_level.is_empty(), "留空 = 回落 RUST_LOG");
        assert!(!cfg.log.file);
        assert_eq!(cfg.log.file_dir, "./logs");
        assert_eq!(cfg.log.file_level, "info");
        assert_eq!(cfg.log.file_rotate, "daily");
        assert_eq!(cfg.log.file_keep_days, 14, "默认留 14 天，别把磁盘写满");
    }

    /// 超时的两条约束：取值范围，以及"DB 必须比请求短"。反过来的配置不是更宽松，
    /// 而是永远只能看到 50400，把真正的原因藏起来
    #[test]
    fn timeout_relation_is_checked() {
        assert!(check_timeouts(10, 8).is_ok());
        assert!(check_timeouts(0, 30).is_ok(), "请求侧关闭时不比大小");
        assert!(check_timeouts(10, 0).is_ok(), "DB 侧关闭 = 交给 PG 默认");
        let e = check_timeouts(10, 10).expect_err("相等也算反了：请求侧会先响");
        assert!(e.to_string().contains("必须小于"), "错误要说清关系: {e}");
        assert!(check_timeouts(301, 0).is_err());
        assert!(check_timeouts(0, 301).is_err());
    }

    /// 日志配置全部启动期 fail-fast：静默回落会让人以为开了其实没开
    #[test]
    fn log_config_fail_fast() {
        let base = LogConfig {
            access: false,
            access_file: "./logs/access.log".to_string(),
            access_level: "info".to_string(),
            console: true,
            console_level: String::new(),
            file: false,
            file_dir: "./logs".into(),
            file_level: "info".into(),
            file_rotate: "daily".into(),
            file_keep_days: 14,
        };
        assert!(check_log(&base).is_ok());

        // 两条通道都关 = 日志无处可去（USAGE §8 向用户承诺了这句文案）
        let mut off = base.clone();
        off.console = false; // base.file 本来就是 false → 两条都关
        assert!(!off.file && !off.console, "这条测的就是两条全关");
        let err = check_log(&off).unwrap_err().to_string();
        assert!(
            err.contains("日志无处可去"),
            "USAGE §8 承诺的文案漂移了: {err}"
        );

        // rotate 白名单、保留天数上限、开文件却没目录
        let mut bad_rotate = base.clone();
        bad_rotate.file_rotate = "weekly".into();
        assert!(check_log(&bad_rotate).is_err());
        let mut too_many = base.clone();
        too_many.file_keep_days = 4000;
        assert!(check_log(&too_many).is_err());
        let mut no_dir = base.clone();
        no_dir.file = true;
        no_dir.file_dir = "  ".into();
        assert!(check_log(&no_dir).is_err());

        // 级别字符串必须能解析，且报错要点出字段名
        let mut bad_level = base.clone();
        bad_level.file_level = "everything=very".into();
        let err = check_log(&bad_level).unwrap_err().to_string();
        assert!(err.contains("runtime.log.file_level"), "{err}");
    }

    #[test]
    fn missing_field_fails_not_silent() {
        let y = "runtime:\n  host: 0.0.0.0\nbiz:\n  site: {name: x, short_name: y}\n";
        assert!(serde_yaml_ng::from_str::<FileConfig>(y).is_err());
    }

    #[test]
    fn jwt_fail_fast() {
        // 空密钥一律拒绝
        assert!(check_jwt("  ", 3600, true).is_err());
        // 过期时长越界（0 / 负 / 超 30d）
        assert!(check_jwt("s3cret", 0, true).is_err());
        assert!(check_jwt("s3cret", -5, true).is_err());
        assert!(check_jwt("s3cret", 31 * 86_400, true).is_err());
        // 正常密钥任何构建都放行
        assert!(check_jwt("s3cret-long-enough", 3600, false).is_ok());
        // 出厂值：debug 构建隐式放行（单测即 debug），release 需 allow_dev —— 由部署实测
        assert!(check_jwt(DEV_JWT_SECRET, 3600, false).is_ok());
        assert!(check_jwt(DEV_JWT_SECRET, 3600, true).is_ok());
    }

    #[test]
    fn env_parse_rejects_garbage() {
        // 坏 env 数值返回错误而非 panic（原 expect 路径）
        unsafe { std::env::set_var("RTP_TEST_NUM_X", "abc") };
        assert!(env_parse::<u16>("RTP_TEST_NUM_X", 80).is_err());
        unsafe { std::env::remove_var("RTP_TEST_NUM_X") };
    }
}
