use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::error::{AppError, AppResult};
use crate::respond::ok;
use crate::state::AppState;

/// 存活探针保持最小暴露面：版本进鉴权面（/api/dashboard/summary），
/// 品牌走 /api/site（前端本来就要拿）。
///
/// 只回答"进程活着"，**不碰任何依赖**：库断了它也该返回 200，
/// 否则 LB 会因为数据库抖动把整个进程杀掉（而进程本身是好的）。
pub async fn health() -> AppResult<axum::Json<serde_json::Value>> {
    ok(serde_json::json!({ "status": "ok" }))
}

/// 就绪探针的并发上限。它是公开接口且一次 HTTP 放大成一次 DB 往返：LB 探测间隔
/// 配得过短、或外部直接扫这个路径时，几个 QPS 就能把出厂 10 连接的池整池占住，
/// 鉴权请求跟着在池上排队。就绪状态本来也不需要并发确认。
static READY_GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// 等许可的上限，与探测超时同量级。等不到就报未就绪：那时确实无法确认状态，
/// 而 LB 摘掉一点流量后下一轮探测自然恢复（比让探测排到几十秒外安全）。
const GATE_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// 就绪探针 `GET /api/ready`（公开）：探一次数据库，失败给 503。
///
/// 与 `/api/health` 的分工是给 LB 用的：库断了但进程还活着时，应该**摘流量**
/// （请求打进来只会得到 500），而不是重启进程；滚动发布也要等这里变 200 再放量。
pub async fn ready(State(state): State<AppState>) -> Response {
    let permit = tokio::time::timeout(GATE_WAIT, READY_GATE.acquire()).await;
    match permit {
        // 许可随 guard 在探测结束后释放，探测本身失败也不占着许可
        Ok(Ok(permit)) => {
            let res = state.users.ping().await;
            drop(permit);
            probe(res).into_response()
        }
        _ => probe(Err(AppError::Internal(anyhow::anyhow!(
            "就绪探测排队超过 {} ms，探测并发过高",
            GATE_WAIT.as_millis()
        ))))
        .into_response(),
    }
}

/// 探测结果 → (状态码, 信封)。失败详情只进日志：响应体里不带连接串等内部信息，
/// 但保持全站信封形状，人肉 `curl` 时和别的接口一致。
fn probe(res: AppResult<()>) -> (StatusCode, Json<serde_json::Value>) {
    match res {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "code": 0, "msg": "ok", "data": { "db": "up" } })),
        ),
        Err(e) => {
            tracing::warn!(error = %e, "就绪探测失败：数据库不可用");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "code": 50300, "msg": "服务未就绪", "data": null })),
            )
        }
    }
}

/// GET /api/site（公开）：品牌信息，登录页/页面标题消费。
/// 业务配置对未登录用户仅此一处出口（纯文本，前端经 React 转义渲染）。
pub async fn site(State(state): State<AppState>) -> AppResult<axum::Json<serde_json::Value>> {
    let biz = state.biz.read();
    ok(serde_json::json!({
        "name": biz.site.name,
        "short_name": biz.site.short_name,
    }))
}

#[cfg(test)]
mod tests {
    use super::probe;
    use crate::error::{AppError, AppResult};
    use axum::http::StatusCode;

    #[test]
    fn probe_ok_is_200_envelope() {
        let (status, body) = probe(Ok(()));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.0["code"], 0);
    }

    /// 503 而不是 500：LB 按"未就绪"摘流量；同时信封与全站一致、不外泄内部细节
    #[test]
    fn probe_failure_is_503_without_internal_detail() {
        let res: AppResult<()> = Err(AppError::Internal(anyhow::anyhow!(
            "pool postgres://user:secret@db:5432 超时"
        )));
        let (status, body) = probe(res);
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body.0["code"], 50300);
        assert_eq!(body.0["data"], serde_json::Value::Null);
        assert!(!body.0.to_string().contains("secret"));
    }
}
