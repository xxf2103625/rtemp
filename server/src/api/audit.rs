//! 审计日志：opt-in 记录层 + 查询接口（docs/DB.md §9、docs/API.md）。
//!
//! 设计：不是全局拦截。只有显式挂了 `audit_layer` 的接口才写审计——
//! 在路由上给某个 MethodRouter 加 `.layer(audit_layer)` 即开启，去掉即关。
//! 记录 操作人 / 方法 / 路径 / HTTP 状态 / 耗时 / IP，不缓冲请求体。

use std::net::SocketAddr;
use std::time::Instant;

use axum::extract::connect_info::ConnectInfo;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::guard::AuthUser;
use crate::error::AppResult;
use crate::extract::{Query, Resp};
use crate::repo::AuditRecord;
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
    let ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_string());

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
    if let Err(e) = state.audit.record(rec).await {
        tracing::warn!(error = %e, "审计写入失败");
    }
    res
}

#[derive(Serialize)]
struct AuditRow {
    id: i64,
    created_at: chrono::DateTime<chrono::Utc>,
    actor_id: Option<Uuid>,
    actor_username: Option<String>,
    method: String,
    path: String,
    status: i16,
    latency_ms: i64,
    ip: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PageQuery {
    page: Option<u32>,
    size: Option<u32>,
}

/// GET /api/audit-logs（admin+）：倒序分页审计日志（最新在前）。
pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
) -> AppResult<Resp<serde_json::Value>> {
    let biz = state.biz.read();
    let page = q.page.unwrap_or(1).clamp(1, 1_000_000);
    let size = q
        .size
        .unwrap_or(biz.pagination.default_size)
        .clamp(1, biz.pagination.max_size);
    drop(biz);

    let (rows, total) = state.audit.page(page, size).await?;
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
