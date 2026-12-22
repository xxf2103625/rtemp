use axum::Extension;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use validator::Validate;

use crate::auth::Role;
use crate::auth::guard::AuthUser;
use crate::auth::jwt;
use crate::error::{AppError, AppResult};
use crate::extract::{Json, Resp};
use crate::repo::UserRec;
use crate::respond::{ok, ok_empty};
use crate::state::AppState;

#[derive(Debug, Deserialize, Validate)]
pub struct LoginIn {
    #[validate(length(min = 1, message = "请输入用户名"))]
    pub username: String,
    #[validate(length(min = 1, message = "请输入密码"))]
    pub password: String,
}

/// UserMe（docs/API.md 通用资源结构）
#[derive(Serialize)]
pub struct UserMe {
    pub id: uuid::Uuid,
    pub username: String,
    pub nickname: String,
    pub avatar: Option<String>,
    pub roles: Vec<Role>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<&UserRec> for UserMe {
    fn from(r: &UserRec) -> Self {
        Self {
            id: r.id,
            username: r.username.clone(),
            nickname: r.nickname.clone(),
            avatar: r.avatar.clone(),
            roles: r.roles.clone(),
            created_at: r.created_at,
        }
    }
}

const BAD_CREDENTIALS: &str = "用户名或密码错误";
const TOKEN_EXPIRED: &str = "登录已过期，请重新登录";

pub async fn login(
    State(state): State<AppState>,
    Json(body): Json<LoginIn>,
) -> AppResult<Resp<serde_json::Value>> {
    body.validate()?;
    let rec = state
        .users
        .verify_login(&body.username, &body.password)
        .await?
        .ok_or_else(|| AppError::BadRequest(BAD_CREDENTIALS.to_string()))?;
    if rec.status == 0 {
        return Err(AppError::Forbidden("账号已停用".to_string()));
    }
    let (token, expires_in) = jwt::issue(
        &state.config.jwt_secret,
        state.config.jwt_expires_secs,
        rec.id,
        &rec.username,
        &rec.roles,
    )?;
    tracing::info!(user = %rec.username, "login ok");
    ok(serde_json::json!({
        "token": token,
        "expires_in": expires_in,
        "user": UserMe::from(&rec),
    }))
}

pub async fn logout(Extension(user): Extension<AuthUser>) -> AppResult<Resp<serde_json::Value>> {
    tracing::info!(user = %user.username, "logout");
    ok_empty()
}

pub async fn me(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> AppResult<Resp<serde_json::Value>> {
    // token 有效但账号已被删除 → 视为失效
    let rec = state
        .users
        .find_by_id(user.id)
        .await?
        .ok_or_else(|| AppError::Unauthorized(TOKEN_EXPIRED.to_string()))?;
    ok(UserMe::from(&rec))
}

#[derive(Debug, Deserialize, Validate)]
pub struct ChangePasswordIn {
    /// 长度统一走 biz.check_password（业务共享配置）
    pub password: String,
}

/// 本人改密（PUT /api/auth/password）：id 取自 token，任意登录态可用。
/// 不能挂进 /users 的 admin 路由组，否则低角色用户进不来（冒烟实测的坑）。
pub async fn change_password(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<ChangePasswordIn>,
) -> AppResult<Resp<serde_json::Value>> {
    body.validate()?;
    state.biz.read().check_password(&body.password)?;
    // 账号在 token 有效期内被删除 → 写不进去，如实报 401，不得假报成功
    if !state
        .users
        .update_password(user.id, &crate::repo::hash_password(&body.password))
        .await?
    {
        return Err(AppError::Unauthorized(TOKEN_EXPIRED.to_string()));
    }
    tracing::info!(id = %user.id, username = %user.username, "password changed by self");
    ok_empty()
}
