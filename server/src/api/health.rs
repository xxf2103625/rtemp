use axum::extract::State;

use crate::error::AppResult;
use crate::respond::ok;
use crate::state::AppState;

/// 存活探针保持最小暴露面：版本进鉴权面（/api/dashboard/summary），
/// 品牌走 /api/site（前端本来就要拿）
pub async fn health() -> AppResult<axum::Json<serde_json::Value>> {
    ok(serde_json::json!({ "status": "ok" }))
}

/// GET /api/site（公开）：品牌信息，登录页/页面标题消费。
/// 业务配置对未登录用户仅此一处出口（纯文本，前端经 React 转义渲染）。
pub async fn site(
    State(state): State<AppState>,
) -> AppResult<axum::Json<serde_json::Value>> {
    let biz = state.biz.read();
    ok(serde_json::json!({
        "name": biz.site.name,
        "short_name": biz.site.short_name,
    }))
}
