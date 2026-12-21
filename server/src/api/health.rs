use crate::error::AppResult;
use crate::respond::ok;

pub async fn health() -> AppResult<axum::Json<serde_json::Value>> {
    ok(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}
