use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

use crate::auth::guard::AuthUser;
use crate::auth::{Access, Role};
use crate::error::{AppError, AppResult};
use crate::repo::{UserRec, new_rec};
use crate::respond::{PageData, ok, ok_empty};
use crate::state::AppState;

/// UserRow（docs/API.md 通用资源结构）
#[derive(Serialize)]
struct UserRow {
    id: Uuid,
    username: String,
    nickname: String,
    status: i8,
    roles: Vec<Role>,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
}

impl From<&UserRec> for UserRow {
    fn from(r: &UserRec) -> Self {
        Self {
            id: r.id,
            username: r.username.clone(),
            nickname: r.nickname.clone(),
            status: r.status,
            roles: r.roles.clone(),
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct PageQuery {
    pub page: Option<u32>,
    pub size: Option<u32>,
    pub keyword: Option<String>,
}

impl PageQuery {
    /// page 1 起；size 默认 20、上限 100（docs/API.md 分页）
    fn normalize(&self) -> (u32, u32) {
        let page = self.page.unwrap_or(1).max(1);
        let size = self.size.unwrap_or(20).clamp(1, 100);
        (page, size)
    }
}

fn is_valid_username(s: &str) -> bool {
    s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// 角色码解析，未知码 → 40000
fn parse_roles(codes: &[String]) -> AppResult<Vec<Role>> {
    if codes.is_empty() {
        return Err(AppError::BadRequest("角色不能为空".to_string()));
    }
    codes
        .iter()
        .map(|c| Role::parse(c).ok_or_else(|| AppError::BadRequest("角色不存在".to_string())))
        .collect()
}

fn check_status(status: i8) -> AppResult<()> {
    if status == 0 || status == 1 {
        Ok(())
    } else {
        Err(AppError::BadRequest("状态值无效".to_string()))
    }
}

/// 加载目标账号。非 super_admin 对 super_admin 账号按"不可见"处理 → 404（API.md）
fn load_target(state: &AppState, actor: &AuthUser, id: Uuid) -> AppResult<UserRec> {
    let rec = state
        .users
        .find_by_id(id)
        .ok_or_else(|| AppError::NotFound("用户不存在".to_string()))?;
    if !actor.is_super() && rec.roles.allows(Role::SuperAdmin) {
        return Err(AppError::NotFound("用户不存在".to_string()));
    }
    Ok(rec)
}

/// 变更类操作的跨角色约束：非 super 不可动 super 账号 → 403（API.md 各接口约束）
fn ensure_mutable(actor: &AuthUser, target: &UserRec) -> AppResult<()> {
    if !actor.is_super() && target.roles.allows(Role::SuperAdmin) {
        return Err(AppError::Forbidden("无权操作该账号".to_string()));
    }
    Ok(())
}

pub async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Query(q): Query<PageQuery>,
) -> AppResult<Json<serde_json::Value>> {
    let (page, size) = q.normalize();
    let keyword = q.keyword.unwrap_or_default();
    let mut list = state.users.list();
    if !user.is_super() {
        list.retain(|r| !r.roles.allows(Role::SuperAdmin));
    }
    if !keyword.is_empty() {
        let kw = keyword.to_lowercase();
        list.retain(|r| {
            r.username.to_lowercase().contains(&kw) || r.nickname.to_lowercase().contains(&kw)
        });
    }
    let total = list.len() as u64;
    let start = ((page - 1) as usize).saturating_mul(size as usize);
    let list: Vec<UserRow> = list
        .into_iter()
        .skip(start)
        .take(size as usize)
        .map(|r| UserRow::from(&r))
        .collect();
    ok(PageData { list, total })
}

#[derive(Debug, Deserialize, Validate)]
pub struct CreateUserIn {
    #[validate(length(min = 3, max = 32, message = "用户名需 3-32 位"))]
    pub username: String,
    #[validate(length(min = 1, max = 32, message = "昵称需 1-32 位"))]
    pub nickname: String,
    #[validate(length(min = 6, max = 64, message = "密码需 6-64 位"))]
    pub password: String,
    pub roles: Vec<String>,
    pub status: i8,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreateUserIn>,
) -> AppResult<Json<serde_json::Value>> {
    body.validate()?;
    if !is_valid_username(&body.username) {
        return Err(AppError::BadRequest(
            "用户名仅允许字母、数字、下划线".to_string(),
        ));
    }
    check_status(body.status)?;
    let roles = parse_roles(&body.roles)?;
    // 非 super 不能创建含 super_admin 的账号；且授权不得超出自身角色
    if !user.is_super() {
        if roles.allows(Role::SuperAdmin) {
            return Err(AppError::Forbidden(
                "无权授予超级管理员角色".to_string(),
            ));
        }
        if roles.max_rank() > user.max_rank() {
            return Err(AppError::Forbidden(
                "不能授予高于自身的角色".to_string(),
            ));
        }
    }
    if state.users.find_by_username(&body.username).is_some() {
        return Err(AppError::Conflict("用户名已存在".to_string()));
    }
    let mut rec = new_rec();
    rec.username = body.username.clone();
    rec.nickname = body.nickname;
    rec.password_hash = crate::repo::hash_password(&body.password);
    rec.roles = roles;
    rec.status = body.status;
    let id = state.users.insert(rec);
    tracing::info!(id = %id, username = %body.username, by = %user.username, "user created");
    ok_empty()
}

#[derive(Debug, Deserialize, Validate)]
pub struct UpdateUserIn {
    #[validate(length(min = 1, max = 32, message = "昵称需 1-32 位"))]
    pub nickname: String,
    pub roles: Vec<String>,
    pub status: i8,
}

pub async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Json(body): Json<UpdateUserIn>,
) -> AppResult<Json<serde_json::Value>> {
    body.validate()?;
    check_status(body.status)?;
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("用户不存在".to_string()))?;
    let target = load_target(&state, &user, id)?;
    ensure_mutable(&user, &target)?;

    let roles = parse_roles(&body.roles)?;
    if id == user.id && roles != target.roles {
        return Err(AppError::BadRequest("不能修改自己的角色".to_string()));
    }
    if !user.is_super() && roles.max_rank() > user.max_rank() {
        return Err(AppError::Forbidden("不能授予高于自身的角色".to_string()));
    }

    let updated = state
        .users
        .update(id, |rec| {
            rec.nickname = body.nickname.clone();
            rec.roles = roles.clone();
            rec.status = body.status;
        })
        .expect("target exists");
    tracing::info!(id = %id, by = %user.username, "user updated");
    let _ = updated;
    ok_empty()
}

#[derive(Debug, Deserialize, Validate)]
pub struct ResetPasswordIn {
    #[validate(length(min = 6, max = 64, message = "密码需 6-64 位"))]
    pub password: String,
}

pub async fn reset_password(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Json(body): Json<ResetPasswordIn>,
) -> AppResult<Json<serde_json::Value>> {
    body.validate()?;
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("用户不存在".to_string()))?;
    let target = load_target(&state, &user, id)?;
    ensure_mutable(&user, &target)?;
    // 他人且角色不低于自己 → 拒绝（super 除外）；自己始终可改
    if !user.is_super() && id != user.id && target.roles.max_rank() >= user.max_rank() {
        return Err(AppError::Forbidden("无权重置该账号密码".to_string()));
    }
    state.users.update(id, |rec| {
        rec.password_hash = crate::repo::hash_password(&body.password);
    });
    tracing::info!(id = %id, by = %user.username, "password reset");
    ok_empty()
}

pub async fn remove(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("用户不存在".to_string()))?;
    if id == user.id {
        return Err(AppError::BadRequest("不能删除当前账号".to_string()));
    }
    let target = load_target(&state, &user, id)?;
    ensure_mutable(&user, &target)?;
    state.users.remove(id);
    tracing::info!(id = %id, username = %target.username, by = %user.username, "user deleted");
    ok_empty()
}
