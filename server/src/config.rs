//! 运行时配置：`config/default.yaml` 的 `runtime` 段给默认值（唯一默认值入口），
//! `RTP_*` 环境变量覆盖（部署侧优先）。业务配置默认值在同文件的 `biz` 段。

use serde::Deserialize;

use crate::biz_config::BizConfig;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    /// memory-store feature 构建不连库，字段保留仅为配置面完整
    #[cfg_attr(feature = "memory-store", allow(dead_code))]
    pub database_url: String,
    pub jwt_secret: String,
    pub jwt_expires_secs: i64,
    pub cors_origins: Vec<String>,
    pub static_dir: String,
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
    pub jwt_secret: String,
    pub jwt_expires_secs: i64,
    pub cors_origins: Vec<String>,
    pub static_dir: String,
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

impl Config {
    /// 读 YAML 默认值并应用 RTP_* 覆盖，返回（运行时配置，业务配置默认值）。
    /// 文件路径可用 `RTP_CONFIG_FILE` 指定，默认 `config/default.yaml`。
    pub fn load() -> AppResult<(Self, BizConfig)> {
        let path = env_or("RTP_CONFIG_FILE", "config/default.yaml");
        let text = std::fs::read_to_string(&path).map_err(|e| {
            AppError::Internal(anyhow::anyhow!("读取配置文件 {path} 失败: {e}"))
        })?;
        let file: FileConfig = serde_yaml_ng::from_str(&text).map_err(|e| {
            AppError::Internal(anyhow::anyhow!("配置文件 {path} 无效: {e}"))
        })?;
        let r = file.runtime;
        let cors_origins = env_or("RTP_CORS_ORIGINS", &r.cors_origins.join(","))
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        Ok((
            Self {
                host: env_or("RTP_HOST", &r.host),
                port: env_or("RTP_PORT", &r.port.to_string())
                    .parse()
                    .expect("RTP_PORT invalid"),
                database_url: env_or("RTP_DATABASE_URL", &r.database_url),
                jwt_secret: env_or("RTP_JWT_SECRET", &r.jwt_secret),
                jwt_expires_secs: env_or("RTP_JWT_EXPIRES_SECS", &r.jwt_expires_secs.to_string())
                    .parse()
                    .expect("RTP_JWT_EXPIRES_SECS invalid"),
                cors_origins,
                static_dir: env_or("RTP_STATIC_DIR", &r.static_dir),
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
        assert_eq!(cfg.database_url, "postgres://rtemp:rtemp123@localhost:5432/rtemp");
        assert_eq!(cfg.cors_origins, vec!["http://localhost:5173".to_string()]);
        assert_eq!(biz.site.name, "rtemp 后台管理");
        assert_eq!(biz.pagination.default_size, 20);
        assert_eq!(biz.password.max_len, 64);
    }

    #[test]
    fn missing_field_fails_not_silent() {
        let y = "runtime:\n  host: 0.0.0.0\nbiz:\n  site: {name: x, short_name: y}\n";
        assert!(serde_yaml_ng::from_str::<FileConfig>(y).is_err());
    }
}
