use axum::Json;
use axum::extract::{Extension, State};
use serde_json::json;

use crate::auth::Role;
use crate::auth::guard::AuthUser;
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

pub async fn summary(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> AppResult<Json<serde_json::Value>> {
    // version 从公开 /api/health 移入鉴权面（指纹面收敛）
    ok(json!({
        "user_total": state.users.total().await?,
        "version": env!("CARGO_PKG_VERSION"),
        "default_password_in_use": uses_default_password(&state, &user.username).await?,
    }))
}

/// 当前账号是否还在用出厂默认口令（部署检查单里"种子账号密码已改"的运行时兜底）。
///
/// 只能拿种子明文去验当前哈希（argon2 加盐，哈希之间没法直接比）：一次校验
/// 约 20 ms，只在仪表盘加载时跑，比"上线忘了改密码被默认口令进门"便宜。
/// 用户名不在种子里（自建账号、或种子账号已改名）直接 false，不花这次校验。
async fn uses_default_password(state: &AppState, username: &str) -> AppResult<bool> {
    let Some((_, seed_password, _, _)) = crate::repo::SEED_ACCOUNTS
        .iter()
        .find(|(u, ..)| *u == username)
    else {
        return Ok(false);
    };
    let Some(rec) = state.users.find_by_username(username).await? else {
        return Ok(false); // token 有效但账号刚被删：下面 /auth/me 会先把它踢下线
    };
    crate::repo::verify_password(seed_password.to_string(), rec.password_hash).await
}
