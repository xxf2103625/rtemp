use axum::Extension;
use axum::extract::State;
use serde_json::Value;

use crate::auth::guard::AuthUser;
use crate::biz_config::BizConfig;
use crate::error::AppResult;
use crate::extract::{Json, Resp};
use crate::respond::ok;
use crate::state::AppState;

/// GET /api/biz-config（admin+）：当前生效业务配置（docs/API.md）
pub async fn get(State(state): State<AppState>) -> AppResult<Resp<Value>> {
    ok(state.biz.read().as_ref())
}

/// PUT /api/biz-config（admin+）：全量替换 → 校验 → 落库 → 热替换内存态。
/// 落库失败（如数据库不可用）不会污染内存态；内存模式下 save 为 no-op，
/// 保存同样即时生效，仅重启后丢失。
pub async fn put(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(cfg): Json<BizConfig>,
) -> AppResult<Resp<Value>> {
    cfg.validate()?;
    state.biz_store.save(&cfg, user.id).await?;
    state.biz.store(cfg.clone());
    tracing::info!(by = %user.username, "biz config updated");
    ok(cfg)
}
