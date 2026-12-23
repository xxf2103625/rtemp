//! 审计日志保留期清理。
//!
//! 保留天数是业务配置项 `audit.retention_days`（超级管理员在「系统管理 → 业务配置」改，
//! 落 `biz_config` 表，docs/DB.md §9）：
//! - `0` = 永久保留，任务空转不改数据（出厂默认，老库升级不会突然删历史）；
//! - `>0` = 删除 `now() - days` 之前的行。
//!
//! 每小时 tick 一次，每次现读配置——UI 改完不用重启，最长一小时后生效。
//! 进程被强杀时正好在删的那一批会丢，但清理是幂等的，下次 tick 接着删，无一致性风险。

use std::time::Duration;

use crate::state::AppState;

/// 清理周期。保留期以"天"为单位，一小时精度足够，也别让空转的 count 太频繁。
const TICK: Duration = Duration::from_secs(3600);

/// 启动清理任务。`tokio::interval` 的第一次 tick 立即触发，所以设了保留期的库
/// 重启后马上清一次，不必等一小时。
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        loop {
            tick.tick().await;
            let days = state.biz.read().audit.retention_days;
            if days == 0 {
                continue;
            }
            // 天数已由配置校验限制在 3650 内，try_days 只会因平台异常返回 None
            let Some(delta) = chrono::TimeDelta::try_days(days as i64) else {
                continue;
            };
            let cutoff = chrono::Local::now() - delta;
            match state.audit.purge_older_than(cutoff).await {
                Ok(0) => {}
                Ok(n) => {
                    tracing::info!(deleted = n, retention_days = days, "审计日志按保留期清理")
                }
                Err(e) => tracing::warn!(error = %e, "审计日志清理失败，下一周期重试"),
            }
        }
    });
}
