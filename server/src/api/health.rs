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
