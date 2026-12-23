use std::sync::Arc;

use crate::auth::revoke::Revocations;
use crate::biz_config::SharedBiz;
use crate::config::Config;
use crate::rate::{LoginLimiter, LoginLockout};
use crate::repo::{AuditStore, BizStore, UserRepo};
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    /// 运行时/基础设施配置（RTP_* 环境变量）
    pub config: Arc<Config>,
    /// 业务共享配置（事实源 `biz_config` 表，docs/DB.md §4），UI 保存后热替换
    pub biz: SharedBiz,
    pub users: Arc<dyn UserRepo>,
    pub biz_store: Arc<dyn BizStore>,
    /// 审计存储：仅被显式挂 audit_layer 的接口写入（docs/DB.md §9）
    pub audit: Arc<dyn AuditStore>,
    /// 登录限流（按 IP，src/rate.rs）
    pub limiter: Arc<LoginLimiter>,
    /// 口令失败锁定（按 IP + 用户名两个维度，src/rate.rs）
    pub lockout: Arc<LoginLockout>,
    /// token 吊销黑名单（进程内，TTL = JWT 有效期，docs/AUTH.md §3）
    pub revocations: Arc<Revocations>,
}

impl AppState {
    /// 两道登录闸（`limiter` / `lockout`）在内部装配：它们是 `Default` 且无配置项，
    /// 让每个调用点各 `Arc::new` 一遍只会漏
    pub fn new(
        config: Config,
        biz: SharedBiz,
        users: Arc<dyn UserRepo>,
        biz_store: Arc<dyn BizStore>,
        audit: Arc<dyn AuditStore>,
        revocations: Arc<Revocations>,
    ) -> Self {
        Self {
            config: Arc::new(config),
            biz,
            users,
            biz_store,
            audit,
            // 两道登录闸都是进程内内存表，没有配置项，就地装配（src/rate.rs）
            limiter: Arc::new(LoginLimiter::default()),
            lockout: Arc::new(LoginLockout::default()),
            revocations,
        }
    }

    /// 吊销该用户此刻（含本秒）之前签发的全部 token：停用 / 改密 / 重置密码 /
    /// 角色变更 / 删除时调用。中间件在内存比对 `iat`，热路径不查库（docs/AUTH.md §3）。
    pub fn revoke_tokens(&self, id: Uuid) {
        self.revocations.revoke(id, chrono::Utc::now().timestamp());
    }
}
