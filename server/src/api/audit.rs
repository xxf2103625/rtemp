//! 审计日志：opt-in 记录层 + 查询接口（docs/DB.md §9、docs/API.md）。
//!
//! 设计：不是全局拦截。只有显式挂了 `audit_layer` 的接口才写审计——
//! 在路由上给某个 MethodRouter 加 `.layer(audit_layer)` 即开启，去掉即关。
//! 记录 操作人 / 方法 / 路径 / HTTP 状态 / 耗时 / IP，不缓冲请求体。

use std::time::Instant;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tracing::Instrument;
use uuid::Uuid;

use chrono::{DateTime, Local};

use crate::auth::guard::AuthUser;
use crate::error::{AppError, AppResult};
use crate::extract::{Query, Resp};
use crate::repo::{AuditFilter, AuditRecord};
use crate::respond::{PageData, ok};
use crate::state::AppState;

/// opt-in 审计层。必须挂在 `auth_layer` 之内（读 `AuthUser` 扩展位）：
/// 对某个接口 `post(h).layer(audit_layer)` 即可，天然满足此序（route 层比 nest 的
/// auth 更靠内）。写失败只 warn，绝不影响业务响应。
pub async fn audit_layer(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let actor = req.extensions().get::<AuthUser>().cloned();
    // 记客户端而不是代理：反代后面 TCP 对端是代理地址，审计里看它没意义
    // （信任表与取值规则见 src/client_ip.rs）
    let ip = req
        .extensions()
        .get::<crate::client_ip::ClientIp>()
        .and_then(|c| c.0)
        .map(|ip| ip.to_string());

    let res = next.run(req).await;

    let rec = AuditRecord {
        actor_id: actor.as_ref().map(|a| a.id),
        actor_username: actor.as_ref().map(|a| a.username.clone()),
        method,
        path,
        status: res.status().as_u16() as i16,
        latency_ms: start.elapsed().as_millis() as i64,
        ip,
    };
    // 响应已经算完，审计插入不再占客户端等待时间（实测本地 ~2ms，跨网络按 RTT 放大）。
    // 代价：进程被强杀时可能丢最后几条审计；SIGTERM 优雅停机时未完成的写入会随
    // 任务 abort 丢弃（docs/USAGE.md §6）。审计本就低频挂载，丢几条优于每请求多等一次 RTT。
    let audit = state.audit.clone();
    // 显式带上当前 http span：`tokio::spawn` 不继承 tracing 的当前 span，不带的话
    // "审计写入失败"这条 warn 就没有 rid=（而它正是文档承诺能按 rid 检索到的那条），
    // 更糟的是可能落进 worker 线程上恰好 enter 的别人的 span 里。
    let span = tracing::Span::current();
    tokio::spawn(
        async move {
            if let Err(e) = audit.record(rec).await {
                tracing::warn!(error = %e, "审计写入失败");
            }
        }
        .instrument(span),
    );
    res
}

#[derive(Serialize)]
struct AuditRow {
    id: i64,
    created_at: chrono::DateTime<chrono::Local>,
    actor_id: Option<Uuid>,
    actor_username: Option<String>,
    method: String,
    path: String,
    status: i16,
    latency_ms: i64,
    ip: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct AuditQuery {
    page: Option<u32>,
    size: Option<u32>,
    /// 操作人用户名，子串匹配（不区分大小写）
    actor: Option<String>,
    /// HTTP 方法，精确匹配（大小写不敏感）。非法值直接 40000，
    /// 免得把 "DELET" 拼错看成"这条没人干过"
    method: Option<String>,
    /// 请求路径，子串匹配（不区分大小写）
    path: Option<String>,
    /// 起始时间（含）：`YYYY-MM-DD`（按 UTC 取当天 00:00:00）或 RFC3339
    from: Option<String>,
    /// 结束时间（含）：`YYYY-MM-DD`（按 UTC 取当天 23:59:59.999…）或 RFC3339
    to: Option<String>,
}

/// 审计行里可能出现的 HTTP 方法（审计层记录实际到达路由的请求，含预检）
const AUDIT_METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

/// 空串/纯空白一律当"没填"，不给前端逼出 `actor=` 这种恒假条件
fn blank(v: &Option<String>) -> Option<String> {
    v.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 时间边界解析：RFC3339 原样用（它自带偏移，落到哪个时区都不歧义）；`YYYY-MM-DD` 按
/// **服务端本地日**展开成整日的起点/终点（`repo::local_day_bound`，与仪表盘趋势同一口径），
/// 这样前端只选日期也不会漏掉当天的数据。
fn parse_bound(raw: &str, end_of_day: bool) -> AppResult<DateTime<Local>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return Ok(dt.with_timezone(&Local));
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        // 裸日期按**服务端本地日**展开成整日区间，与仪表盘趋势的分桶口径同源
        return Ok(crate::repo::local_day_bound(d, end_of_day));
    }
    Err(AppError::BadRequest(format!(
        "时间 {raw} 看不懂，用 YYYY-MM-DD 或 2026-01-02T03:04:05Z"
    )))
}

fn build_filter(q: &AuditQuery) -> AppResult<AuditFilter> {
    let method = match blank(&q.method) {
        None => None,
        Some(m) => {
            let up = m.to_ascii_uppercase();
            if !AUDIT_METHODS.contains(&up.as_str()) {
                return Err(AppError::BadRequest(format!(
                    "方法只能是 {}",
                    AUDIT_METHODS.join("/")
                )));
            }
            Some(up)
        }
    };
    let from = blank(&q.from)
        .as_deref()
        .map(|v| parse_bound(v, false))
        .transpose()?;
    let to = blank(&q.to)
        .as_deref()
        .map(|v| parse_bound(v, true))
        .transpose()?;
    if let (Some(f), Some(t)) = (from, to)
        && f > t
    {
        return Err(AppError::BadRequest("开始时间不能晚于结束时间".to_string()));
    }
    Ok(AuditFilter {
        actor: blank(&q.actor),
        method,
        path: blank(&q.path),
        from,
        to,
    })
}

/// GET /api/audit-logs（admin+）：倒序分页审计日志（最新在前），可按
/// 操作人 / 方法 / 路径 / 时间范围过滤（多条件 AND，`total` 是过滤后的条数）。
pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<AuditQuery>,
) -> AppResult<Resp<serde_json::Value>> {
    let filter = build_filter(&q)?;
    let biz = state.biz.read();
    let page = q.page.unwrap_or(1).clamp(1, 1_000_000);
    let size = q
        .size
        .unwrap_or(biz.pagination.default_size)
        .clamp(1, biz.pagination.max_size);
    drop(biz);

    let (rows, total) = state.audit.page(&filter, page, size).await?;
    let list: Vec<AuditRow> = rows
        .into_iter()
        .map(|e| AuditRow {
            id: e.id,
            created_at: e.created_at,
            actor_id: e.actor_id,
            actor_username: e.actor_username,
            method: e.method,
            path: e.path,
            status: e.status,
            latency_ms: e.latency_ms,
            ip: e.ip,
        })
        .collect();
    ok(PageData { list, total })
}

#[cfg(test)]
mod filter_tests {
    use super::{AuditQuery, build_filter};

    fn q(
        actor: Option<&str>,
        method: Option<&str>,
        path: Option<&str>,
        from: Option<&str>,
        to: Option<&str>,
    ) -> AuditQuery {
        AuditQuery {
            page: None,
            size: None,
            actor: actor.map(str::to_string),
            method: method.map(str::to_string),
            path: path.map(str::to_string),
            from: from.map(str::to_string),
            to: to.map(str::to_string),
        }
    }

    /// `actor=` 这种空参数必须当"没填"，否则前端清空输入框就把结果打成空集
    #[test]
    fn blank_params_are_not_filters() {
        let f = build_filter(&q(Some("  "), Some(""), Some(""), None, None)).unwrap();
        assert!(f.actor.is_none() && f.method.is_none() && f.path.is_none());
    }

    #[test]
    fn method_is_normalized_or_rejected() {
        let f = build_filter(&q(None, Some("delete"), None, None, None)).unwrap();
        assert_eq!(f.method.as_deref(), Some("DELETE"));
        let e = build_filter(&q(None, Some("TRACE"), None, None, None)).unwrap_err();
        assert!(
            e.to_string().contains("GET/HEAD/POST"),
            "报错要列出可用方法，实际：{e}"
        );
    }

    /// 只选日期时必须覆盖**服务端本地**整个日历日（口径与 `repo::local_day_bound` 同源），
    /// 否则"查当天"永远查不到当天的数据。断言按本地时区算，部署换 `TZ` 也不用改测试。
    #[test]
    fn date_only_bounds_cover_whole_local_day() {
        let f = build_filter(&q(None, None, None, Some("2026-05-01"), Some("2026-05-01"))).unwrap();
        let d = chrono::NaiveDate::from_ymd_opt(2026, 5, 1).unwrap();
        assert_eq!(f.from.unwrap(), crate::repo::local_day_bound(d, false));
        assert_eq!(f.to.unwrap(), crate::repo::local_day_bound(d, true));
        // 两端确实是"本地日的头与尾"，不是 UTC 日：显示成本地墙上时间应落在 5-01 当天
        assert_eq!(
            f.from.unwrap().format("%Y-%m-%d %H:%M:%S").to_string(),
            "2026-05-01 00:00:00"
        );
        assert_eq!(
            f.to.unwrap().format("%Y-%m-%d %H").to_string(),
            "2026-05-01 23"
        );
    }

    /// RFC3339 带偏移时比较的是**瞬时**：换到哪个时区显示都不该改变语义，
    /// 所以断言"等于同一瞬时"，而不是断言它被显示成 `+00:00` 还是 `+08:00`
    #[test]
    fn rfc3339_offset_keeps_the_instant() {
        let f = build_filter(&q(
            None,
            None,
            None,
            Some("2026-05-01T08:00:00+08:00"),
            None,
        ))
        .unwrap();
        let same_instant = chrono::DateTime::parse_from_rfc3339("2026-05-01T00:00:00Z").unwrap();
        assert_eq!(f.from.unwrap(), same_instant);
    }

    #[test]
    fn bad_time_and_reversed_range_are_rejected() {
        assert!(build_filter(&q(None, None, None, Some("yesterday"), None)).is_err());
        assert!(
            build_filter(&q(None, None, None, Some("2026-05-06"), Some("2026-05-01"))).is_err()
        );
    }
}
