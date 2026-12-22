use std::sync::Arc;

use crate::biz_config::SharedBiz;
use crate::config::Config;
use crate::rate::LoginLimiter;
use crate::repo::{BizStore, UserRepo};

#[derive(Clone)]
pub struct AppState {
    /// 运行时/基础设施配置（RTP_* 环境变量）
    pub config: Arc<Config>,
    /// 业务共享配置（事实源 `biz_config` 表，docs/DB.md §4），UI 保存后热替换
    pub biz: SharedBiz,
    pub users: Arc<dyn UserRepo>,
    pub biz_store: Arc<dyn BizStore>,
    /// 登录限流（按 IP，src/rate.rs）
    pub limiter: Arc<LoginLimiter>,
}

impl AppState {
    pub fn new(
        config: Config,
        biz: SharedBiz,
        users: Arc<dyn UserRepo>,
        biz_store: Arc<dyn BizStore>,
        limiter: Arc<LoginLimiter>,
    ) -> Self {
        Self {
            config: Arc::new(config),
            biz,
            users,
            biz_store,
            limiter,
        }
    }
}
