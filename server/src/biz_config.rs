//! 业务共享配置：与运行时配置（`RTP_*`：端口、密钥、CORS）严格区分。
//!
//! 唯一事实源是 `biz_config` 表（设计见 docs/DB.md §4），无 env/文件覆盖层：
//! - 默认值随迁移建表 INSERT 落库；本模块的 `Default` 仅作 section 缺键回落
//!   与缺行补插兜底，两者一致性由迁移实现时的单测断言。
//! - 唯一编辑入口是 UI（`PUT /api/biz-config`），校验后落库并热生效。
//! - 新增业务参数：加 section/字段 + `Default` 值 + 迁移种子行；业务模块经
//!   `state.biz` 读取。DB 值里的未知字段因 `deny_unknown_fields` 反序列化报错。

use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BizConfig {
    pub site: SiteConfig,
    pub pagination: PaginationConfig,
    pub password: PasswordConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SiteConfig {
    /// 站点显示名（页面标题、登录页等）
    pub name: String,
    pub short_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PaginationConfig {
    pub default_size: u32,
    pub max_size: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PasswordConfig {
    pub min_len: usize,
    pub max_len: usize,
}

impl Default for SiteConfig {
    fn default() -> Self {
        Self {
            name: "rtemp 后台管理".into(),
            short_name: "rtemp".into(),
        }
    }
}

impl Default for PaginationConfig {
    fn default() -> Self {
        Self {
            default_size: 20,
            max_size: 100,
        }
    }
}

impl Default for PasswordConfig {
    fn default() -> Self {
        Self {
            min_len: 6,
            max_len: 64,
        }
    }
}

/// 业务配置的进程内共享句柄：读多写极少，读侧克隆 `Arc` 即可，
/// UI 保存成功后整体换掉（docs/DB.md §4 热生效）。
#[derive(Clone)]
pub struct SharedBiz(Arc<RwLock<Arc<BizConfig>>>);

impl SharedBiz {
    pub fn new(cfg: BizConfig) -> Self {
        Self(Arc::new(RwLock::new(Arc::new(cfg))))
    }

    /// 读当前生效配置（克隆 Arc，临界区极短；语句内保持返回值存活即可）
    pub fn read(&self) -> Arc<BizConfig> {
        self.0.read().unwrap().clone()
    }

    pub fn store(&self, cfg: BizConfig) {
        *self.0.write().unwrap() = Arc::new(cfg);
    }
}

impl BizConfig {
    /// 落库/接口的 section 视图：key 与 biz_config 表主键一一对应。
    #[cfg_attr(feature = "memory-store", allow(dead_code))]
    pub fn sections(&self) -> Vec<(&'static str, serde_json::Value)> {
        vec![
            ("site", serde_json::to_value(&self.site).expect("site")),
            ("pagination", serde_json::to_value(&self.pagination).expect("pagination")),
            ("password", serde_json::to_value(&self.password).expect("password")),
        ]
    }

    /// PUT /api/biz-config 的服务端校验（docs/API.md）。
    pub fn validate(&self) -> AppResult<()> {
        let clen = |s: &str| s.chars().count();
        if !(1..=64).contains(&clen(&self.site.name)) {
            return Err(AppError::BadRequest("站点名称需 1-64 位".into()));
        }
        if !(1..=32).contains(&clen(&self.site.short_name)) {
            return Err(AppError::BadRequest("站点简称需 1-32 位".into()));
        }
        if self.pagination.default_size < 1 {
            return Err(AppError::BadRequest("默认每页条数至少为 1".into()));
        }
        if self.pagination.max_size < self.pagination.default_size {
            return Err(AppError::BadRequest("每页条数上限不能小于默认值".into()));
        }
        if self.password.min_len < 1 {
            return Err(AppError::BadRequest("密码最短长度至少为 1".into()));
        }
        if self.password.max_len > 128 {
            return Err(AppError::BadRequest("密码最长长度至多为 128".into()));
        }
        if self.password.min_len > self.password.max_len {
            return Err(AppError::BadRequest("密码最短长度不能大于最长长度".into()));
        }
        Ok(())
    }

    /// 密码策略统一入口：所有改密路径（创建/重置/自改）必须过这里。
    pub fn check_password(&self, password: &str) -> AppResult<()> {
        let len = password.chars().count();
        if len < self.password.min_len {
            return Err(AppError::BadRequest(format!(
                "密码至少 {} 位",
                self.password.min_len
            )));
        }
        if len > self.password.max_len {
            return Err(AppError::BadRequest(format!(
                "密码最多 {} 位",
                self.password.max_len
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let c = BizConfig::default();
        assert_eq!(c.pagination.default_size, 20);
        assert_eq!(c.pagination.max_size, 100);
        assert_eq!(c.password.min_len, 6);
        assert_eq!(c.site.short_name, "rtemp");
    }

    /// section JSON（DB 存储形态）缺键回落默认——新字段滚动上线的兼容路径。
    #[test]
    fn section_json_missing_keys_fall_back_to_defaults() {
        let p: PaginationConfig = serde_json::from_str(r#"{"default_size": 10}"#).unwrap();
        assert_eq!(p.default_size, 10);
        assert_eq!(p.max_size, 100);
    }

    #[test]
    fn unknown_field_fails_fast() {
        assert!(serde_json::from_str::<SiteConfig>(r#"{"nam": "typo"}"#).is_err());
    }

    /// 迁移种子 JSON 必须与 Default 序列化一致（docs/DB.md §4），
    /// 改默认值漏改迁移文件会立刻红。
    #[test]
    fn migration_seed_matches_defaults() {
        let sql = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/0001_init.sql"
        ))
        .unwrap();
        let d = BizConfig::default();
        for (key, value) in d.sections() {
            let literal = format!("'{value}'");
            assert!(sql.contains(&literal), "迁移种子与 Default 不一致: {key} → {literal}");
        }
    }

    /// AppState 按请求克隆：store 必须对全部克隆可见（曾因 Clone 各建锁踩坑）
    #[test]
    fn shared_biz_clone_shares_state() {
        let a = SharedBiz::new(BizConfig::default());
        let b = a.clone();
        let mut c = BizConfig::default();
        c.site.name = "热替换".into();
        b.store(c);
        assert_eq!(a.read().site.name, "热替换");
    }

    #[test]
    fn validate_rules() {
        assert!(BizConfig::default().validate().is_ok());
        let mut c = BizConfig::default();
        c.site.name = "".into();
        assert!(c.validate().is_err());
        c = BizConfig::default();
        c.pagination.max_size = c.pagination.default_size - 1;
        assert!(c.validate().is_err());
        c = BizConfig::default();
        c.password.min_len = 70;
        assert!(c.validate().is_err());
    }

    #[test]
    fn password_policy_boundaries() {
        let c = BizConfig::default();
        assert!(c.check_password("abcde").is_err()); // 5 < 6
        assert!(c.check_password("abcdef").is_ok());
        assert!(c.check_password(&"a".repeat(65)).is_err());
        // 按字符计，中文不按字节：5 个汉字 < 6 拒绝，6 个汉字（18 字节）通过
        assert!(c.check_password("密码密码密").is_err());
        assert!(c.check_password("密码密码密码").is_ok());
    }
}
