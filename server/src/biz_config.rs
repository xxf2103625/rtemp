//! 业务共享配置：与运行时配置（`config.rs`）同源于 `config/default.yaml`，分 `biz` / `runtime` 两段。
//!
//! 运行期唯一事实源是 `biz_config` 表（设计见 docs/DB.md §4），无 env 覆盖层：
//! - 默认值 = YAML `biz` 段，仅在表缺对应行时写入（首启种子 / 缺行补插）；
//!   行存在后改 YAML 不影响运行值。
//! - 唯一运行期编辑入口是 UI（`PUT /api/biz-config`），校验后落库并热生效。
//! - 字段必须完整：YAML / DB 行缺字段或多字段（`deny_unknown_fields`）直接报错，
//!   无静默回落；新增参数 = 结构体字段 + YAML 默认值一起改。

use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BizConfig {
    pub site: SiteConfig,
    pub pagination: PaginationConfig,
    pub password: PasswordConfig,
    pub audit: AuditConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteConfig {
    /// 站点显示名（页面标题、登录页等）
    pub name: String,
    pub short_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaginationConfig {
    pub default_size: u32,
    pub max_size: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasswordConfig {
    pub min_len: usize,
    pub max_len: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditConfig {
    /// 审计日志保留天数，0 = 永久保留（不清理）。超级管理员在业务配置里改，
    /// 清理任务每小时读一次当前值（src/retain.rs）。
    pub retention_days: u32,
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
            (
                "pagination",
                serde_json::to_value(&self.pagination).expect("pagination"),
            ),
            (
                "password",
                serde_json::to_value(&self.password).expect("password"),
            ),
            ("audit", serde_json::to_value(&self.audit).expect("audit")),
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
        // 品牌串会进 <title> 等 HTML 上下文（前端 React 转义渲染），控制字符一律拒
        if self.site.name.chars().any(|c| c.is_control())
            || self.site.short_name.chars().any(|c| c.is_control())
        {
            return Err(AppError::BadRequest("站点名称不能包含控制字符".into()));
        }
        if self.pagination.default_size < 1 {
            return Err(AppError::BadRequest("默认每页条数至少为 1".into()));
        }
        if self.pagination.max_size < self.pagination.default_size {
            return Err(AppError::BadRequest("每页条数上限不能小于默认值".into()));
        }
        if self.pagination.max_size > 10_000 {
            return Err(AppError::BadRequest("每页条数上限至多为 10000".into()));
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
        // 0 是合法值且含义明确（永久保留），上界只为挡住手滑输入的"一万年"
        if self.audit.retention_days > 3650 {
            return Err(AppError::BadRequest(
                "审计保留天数至多为 3650（0 表示永久保留）".into(),
            ));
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

    /// 默认值唯一入口是 YAML（config.rs 的测试负责校验文件本身），
    /// 这里用等价样本测行为逻辑。
    pub(super) fn sample() -> BizConfig {
        serde_yaml_ng::from_str(
            r#"
site: { name: "rtemp 后台管理", short_name: "rtemp" }
pagination: { default_size: 20, max_size: 100 }
password: { min_len: 6, max_len: 64 }
audit: { retention_days: 0 }
"#,
        )
        .unwrap()
    }

    /// section JSON（DB 存储形态）字段必须完整，缺字段报错不回落
    #[test]
    fn section_json_requires_all_fields() {
        assert!(serde_json::from_str::<PaginationConfig>(r#"{"default_size": 10}"#).is_err());
        let p: PaginationConfig =
            serde_json::from_str(r#"{"default_size": 10, "max_size": 100}"#).unwrap();
        assert_eq!(p.default_size, 10);
    }

    #[test]
    fn unknown_field_fails_fast() {
        assert!(serde_json::from_str::<SiteConfig>(r#"{"nam": "typo"}"#).is_err());
    }

    /// AppState 按请求克隆：store 必须对全部克隆可见（曾因 Clone 各建锁踩坑）
    #[test]
    fn shared_biz_clone_shares_state() {
        let a = SharedBiz::new(sample());
        let b = a.clone();
        let mut c = sample();
        c.site.name = "热替换".into();
        b.store(c);
        assert_eq!(a.read().site.name, "热替换");
    }

    #[test]
    fn validate_rules() {
        assert!(sample().validate().is_ok());
        let mut c = sample();
        c.site.name = "".into();
        assert!(c.validate().is_err());
        c.pagination.max_size = c.pagination.default_size - 1;
        assert!(c.validate().is_err());
        c = sample();
        c.password.min_len = 70;
        assert!(c.validate().is_err());
    }

    /// load() 用 sections() 的键去映射库里的行，键名必须与结构体字段同名；
    /// 两处任一改名而另一处没跟上，配置行就会静默失效（audit 保留期踩过一次）
    #[test]
    fn section_keys_match_struct_fields() {
        let c = sample();
        let obj = serde_json::to_value(&c).expect("serialize");
        let mut keys: Vec<String> = c.sections().iter().map(|(k, _)| (*k).to_string()).collect();
        let mut fields: Vec<String> = obj.as_object().expect("object").keys().cloned().collect();
        keys.sort();
        fields.sort();
        assert_eq!(keys, fields);
    }

    /// 审计保留期：0（永久）与正常天数都合法，越界拒绝
    #[test]
    fn audit_retention_bounds() {
        let mut c = sample();
        assert_eq!(c.audit.retention_days, 0, "出厂默认不清理");
        c.audit.retention_days = 90;
        assert!(c.validate().is_ok());
        c.audit.retention_days = 3651;
        assert!(c.validate().is_err());
    }

    #[test]
    fn password_policy_boundaries() {
        let c = sample();
        assert!(c.check_password("abcde").is_err()); // 5 < 6
        assert!(c.check_password("abcdef").is_ok());
        assert!(c.check_password(&"a".repeat(65)).is_err());
        // 按字符计，中文不按字节：5 个汉字 < 6 拒绝，6 个汉字（18 字节）通过
        assert!(c.check_password("密码密码密").is_err());
        assert!(c.check_password("密码密码密码").is_ok());
    }
}
