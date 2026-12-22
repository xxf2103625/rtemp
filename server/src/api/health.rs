use axum::extract::State;

use crate::error::AppResult;
use crate::respond::ok;
use crate::state::AppState;

pub async fn health(
    State(state): State<AppState>,
) -> AppResult<axum::Json<serde_json::Value>> {
    ok(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "name": state.biz.read().site.name.clone(),
    }))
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
