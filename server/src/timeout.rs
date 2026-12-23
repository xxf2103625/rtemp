//! `/api` 的处理超时：从进来到响应头就绪的上限（`runtime.request_timeout_secs`）。
//!
//! 为什么只管"到响应头就绪"：JSON 接口与上传回包都是 handler 里算完才返回的，
//! 没有 SSE/流式接口，所以 `next.run(req)` 这个 future 就代表整个处理过程。
//!
//! 挂在**会算不完**的那几组路由上（`api/mod.rs`：登录 + 登录态接口），不挂整站：
//! `/api/health` 是常数时间、`/api/ready` 自带 500ms 探测超时、静态产物由 ServeDir
//! 流式发送（挂上去只会砍断慢速下载，管不着真正的问题）。
//! **上传是例外**，它用自己的预算（`api/upload.rs::UPLOAD_BUDGET`）：multipart 的
//! body 读取发生在 handler 的 future 里，客户端上行时间全算进预算——实测 2 MB 在
//! 120 KB/s 上行、3s 上限下 3.2 秒就回 50400，出厂的 10s 意味着上行慢于 ~200 KB/s
//! 必挂，而前端给上传的预算是 120 秒（`web/src/api/http.ts` 的 `UPLOAD_TIMEOUT_MS`）。
//!
//! 与数据库侧的分工：`runtime.db_statement_timeout_secs` 在连接建立时
//! `set statement_timeout`，管的是**单条 SQL**；这层管的是**整个请求**
//! （多条 SQL + argon2 + 序列化）。DB 上限必须比这层小，否则永远是这层先响，
//! 你看到的是 50400 而不是真正的数据库错误（`config.rs::check_timeouts` 钉住这条）。
//!
//! 超时是**丢弃** future，不是杀线程：连接被归还给 sqlx 池，服务端可能还在跑那条
//! SQL——所以光有这层不够，PG 侧的 `statement_timeout` 才是真正把 CPU 收回来的一方。

use std::time::Duration;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// 用配置里的 `request_timeout_secs` 包住这次处理（0 = 不限制）
pub async fn layer(State(state): State<AppState>, req: Request, next: Next) -> AppResult<Response> {
    enforce(state.config.request_timeout, req, next).await
}

/// 用给定的上限包住这次处理。配置那层用 `layer`，上传路由用
/// `api/upload.rs::UPLOAD_BUDGET`，两处共用这一份超时与错误口径
pub async fn enforce(limit: Duration, req: Request, next: Next) -> AppResult<Response> {
    // 0 = 不限制。挂上却把 0 当"0 毫秒超时"会让所有请求瞬间 504
    if limit.is_zero() {
        return Ok(next.run(req).await);
    }
    let path = req.uri().path().to_string();
    match tokio::time::timeout(limit, next.run(req)).await {
        Ok(res) => Ok(res),
        Err(_) => {
            tracing::warn!(
                path = %path,
                timeout_ms = limit.as_millis() as u64,
                "request timed out"
            );
            let human = if limit.subsec_millis() == 0 {
                format!("{} 秒", limit.as_secs())
            } else {
                format!("{} 毫秒", limit.as_millis())
            };
            Err(AppError::Timeout(format!(
                "请求处理超时（超过 {human}），请稍后重试"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::StatusCode;
    use axum::routing::get;
    use std::time::Duration;
    use tower::ServiceExt as _;

    async fn slow() -> &'static str {
        tokio::time::sleep(Duration::from_millis(200)).await;
        "late"
    }

    async fn fast() -> &'static str {
        "fast"
    }

    /// 只挂这一层的小 router：超时值直接塞进配置，不必为了测试去动出厂默认
    async fn router_with(limit: Duration) -> axum::Router {
        let (mut config, biz_defaults) = crate::config::Config::load().unwrap();
        config.request_timeout = limit;
        let biz_store: std::sync::Arc<dyn crate::repo::BizStore> =
            std::sync::Arc::new(crate::repo::memory::MemBizStore);
        let users: std::sync::Arc<dyn crate::repo::UserRepo> =
            std::sync::Arc::new(crate::repo::memory::MemUserStore::seed());
        let audit: std::sync::Arc<dyn crate::repo::AuditStore> =
            std::sync::Arc::new(crate::repo::memory::MemAuditStore::default());
        let state = AppState::new(
            config,
            crate::biz_config::SharedBiz::new(biz_defaults),
            users,
            biz_store,
            audit,
            std::sync::Arc::new(crate::auth::revoke::Revocations::new(3_600)),
        );
        axum::Router::new()
            .route("/slow", get(slow))
            .route("/fast", get(fast))
            .layer(axum::middleware::from_fn_with_state(state, layer))
    }

    async fn get_res(app: axum::Router, path: &str) -> axum::response::Response {
        app.oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn slow_handler_gets_504_envelope() {
        let res = get_res(router_with(Duration::from_millis(60)).await, "/slow").await;
        assert_eq!(res.status(), StatusCode::GATEWAY_TIMEOUT);
        let body = axum::body::to_bytes(res.into_body(), 64 * 1024)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            json["code"], 50400,
            "必须是信封，前端才有 msg 可显示：{json}"
        );
        assert!(
            json["msg"].as_str().is_some_and(|m| m.contains("超时")),
            "{json}"
        );
    }

    #[tokio::test]
    async fn fast_handler_passes_and_zero_means_no_limit() {
        let res = get_res(router_with(Duration::from_millis(60)).await, "/fast").await;
        assert_eq!(res.status(), StatusCode::OK);
        // 0 必须是"不限制"，不是"0 毫秒超时"
        let res = get_res(router_with(Duration::ZERO).await, "/slow").await;
        assert_eq!(res.status(), StatusCode::OK, "配 0 时慢路由也该正常返回");
    }
}
