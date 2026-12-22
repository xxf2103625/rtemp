use axum::Json;
use axum::extract::State;
use serde_json::json;

use crate::auth::Role;
use crate::error::AppResult;
use crate::respond::ok;
use crate::state::AppState;

/// 角色字典由枚举生成，与鉴权同源（docs/AUTH.md §1）
pub async fn roles() -> AppResult<Json<serde_json::Value>> {
    ok(json!(
        Role::ALL
            .iter()
            .map(|r| json!({ "code": r.code(), "name": r.name() }))
            .collect::<Vec<_>>()
    ))
}

pub async fn summary(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    // version 从公开 /api/health 移入鉴权面（指纹面收敛）
    ok(json!({
        "user_total": state.users.total().await?,
        "version": env!("CARGO_PKG_VERSION"),
    }))
}
