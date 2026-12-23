use axum::Extension;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

use crate::auth::guard::AuthUser;
use crate::auth::{Access, Role};
use crate::error::{AppError, AppResult};
use crate::extract::{Json, Query, Resp};
use crate::repo::{UserRec, new_rec};
use crate::respond::{PageData, ok, ok_empty};
use crate::state::AppState;

/// UserRow（docs/API.md 通用资源结构）
#[derive(Serialize)]
struct UserRow {
    id: Uuid,
    username: String,
    nickname: String,
    avatar: Option<String>,
    status: i8,
    roles: Vec<Role>,
    created_at: chrono::DateTime<chrono::Local>,
    updated_at: chrono::DateTime<chrono::Local>,
}

impl From<&UserRec> for UserRow {
    fn from(r: &UserRec) -> Self {
        Self {
            id: r.id,
            username: r.username.clone(),
            nickname: r.nickname.clone(),
            avatar: r.avatar.clone(),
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
    /// page 1 起；size 默认/上限取业务共享配置 pagination.*（docs/API.md 分页）
    fn normalize(&self, biz: &crate::biz_config::BizConfig) -> (u32, u32) {
        // page 封顶：超大页码不再触发"全排序后丢弃"（offset 也免溢出）
        let page = self.page.unwrap_or(1).clamp(1, 1_000_000);
        let size = self
            .size
            .unwrap_or(biz.pagination.default_size)
            .clamp(1, biz.pagination.max_size);
        (page, size)
    }
}

fn is_valid_username(s: &str) -> bool {
    s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// 角色码解析，未知码 → 40000；去重（CHECK `<@` 允许重复元素，token 里不该出现重复角色）
fn parse_roles(codes: &[String]) -> AppResult<Vec<Role>> {
    if codes.is_empty() {
        return Err(AppError::BadRequest("角色不能为空".to_string()));
    }
    let mut out: Vec<Role> = Vec::with_capacity(codes.len());
    for c in codes {
        let r = Role::parse(c).ok_or_else(|| AppError::BadRequest("角色不存在".to_string()))?;
        if !out.contains(&r) {
            out.push(r);
        }
    }
    Ok(out)
}

/// 角色集合相等（忽略顺序与重复）："不能修改自己的角色"判定用，顺序敏感比较会误伤
fn same_role_set(a: &[Role], b: &[Role]) -> bool {
    let key = |rs: &[Role]| {
        let mut k: Vec<&str> = rs.iter().map(|r| r.code()).collect();
        k.sort_unstable();
        k.dedup();
        k
    };
    key(a) == key(b)
}

fn check_status(status: i8) -> AppResult<()> {
    if status == 0 || status == 1 {
        Ok(())
    } else {
        Err(AppError::BadRequest("状态值无效".to_string()))
    }
}

/// 加载目标账号。非 super_admin 对 super_admin 账号按"不可见"处理 → 404，
/// 读与变更统一此语义（不泄漏存在性，API.md；原 ensure_mutable 的 403 恒不可达，已删）
async fn load_target(state: &AppState, actor: &AuthUser, id: Uuid) -> AppResult<UserRec> {
    let rec = state
        .users
        .find_by_id(id)
        .await?
        .ok_or_else(|| AppError::NotFound("用户不存在".to_string()))?;
    if !actor.is_super() && rec.roles.allows(Role::SuperAdmin) {
        return Err(AppError::NotFound("用户不存在".to_string()));
    }
    Ok(rec)
}

pub async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Query(q): Query<PageQuery>,
) -> AppResult<Resp<serde_json::Value>> {
    let biz = state.biz.read();
    let (page, size) = q.normalize(&biz);
    drop(biz);
    // 过滤/排序/分页全部下推仓储（PG 版走 SQL，docs/DB.md §3）
    let (rows, total) = state
        .users
        .page(&q.keyword.unwrap_or_default(), page, size, !user.is_super())
        .await?;
    let list: Vec<UserRow> = rows.iter().map(UserRow::from).collect();
    ok(PageData { list, total })
}

#[derive(Debug, Deserialize, Validate)]
pub struct CreateUserIn {
    #[validate(length(min = 3, max = 32, message = "用户名需 3-32 位"))]
    pub username: String,
    #[validate(length(min = 1, max = 32, message = "昵称需 1-32 位"))]
    pub nickname: String,
    /// 长度不在 derive 里写死，统一走 biz.check_password（业务共享配置）
    pub password: String,
    pub roles: Vec<String>,
    pub status: i8,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreateUserIn>,
) -> AppResult<Resp<serde_json::Value>> {
    body.validate()?;
    if !is_valid_username(&body.username) {
        return Err(AppError::BadRequest(
            "用户名仅允许字母、数字、下划线".to_string(),
        ));
    }
    state.biz.read().check_password(&body.password)?;
    check_status(body.status)?;
    let roles = parse_roles(&body.roles)?;
    // 非 super 不能创建含 super_admin 的账号；且授权不得超出自身角色
    if !user.is_super() {
        if roles.allows(Role::SuperAdmin) {
            return Err(AppError::Forbidden("无权授予超级管理员角色".to_string()));
        }
        if roles.max_rank() > user.max_rank() {
            return Err(AppError::Forbidden("不能授予高于自身的角色".to_string()));
        }
    }
    if state
        .users
        .find_by_username(&body.username)
        .await?
        .is_some()
    {
        return Err(AppError::Conflict("用户名已存在".to_string()));
    }
    let mut rec = new_rec();
    rec.username = body.username.clone();
    rec.nickname = body.nickname;
    rec.avatar = Some(crate::repo::random_avatar());
    rec.password_hash = crate::repo::hash_password(body.password.clone()).await?;
    rec.roles = roles;
    rec.status = body.status;
    // 并发重名由 DB 唯一约束兜底（insert 内 23505 → 40900）
    let id = state.users.insert(rec).await?;
    tracing::info!(id = %id, username = ?body.username, by = ?user.username, "user created");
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
) -> AppResult<Resp<serde_json::Value>> {
    body.validate()?;
    check_status(body.status)?;
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("用户不存在".to_string()))?;
    let target = load_target(&state, &user, id).await?;

    let roles = parse_roles(&body.roles)?;
    if id == user.id && !same_role_set(&roles, &target.roles) {
        return Err(AppError::BadRequest("不能修改自己的角色".to_string()));
    }
    if !user.is_super() && roles.max_rank() > user.max_rank() {
        return Err(AppError::Forbidden("不能授予高于自身的角色".to_string()));
    }

    let roles_changed = !same_role_set(&roles, &target.roles);
    let disabled = target.status != 0 && body.status == 0;
    if !state
        .users
        .update_profile(id, &body.nickname, &roles, body.status)
        .await?
    {
        return Err(AppError::NotFound("用户不存在".to_string()));
    }
    // 只在角色变更或停用时吊销：roles 是 token 快照，不改角色就不该把人踢下线
    if roles_changed || disabled {
        state.revoke_tokens(id);
    }
    tracing::info!(id = %id, by = ?user.username, "user updated");
    ok_empty()
}

#[derive(Debug, Deserialize, Validate)]
pub struct ResetPasswordIn {
    /// 长度统一走 biz.check_password
    pub password: String,
}

pub async fn reset_password(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
    Json(body): Json<ResetPasswordIn>,
) -> AppResult<Resp<serde_json::Value>> {
    body.validate()?;
    state.biz.read().check_password(&body.password)?;
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("用户不存在".to_string()))?;
    let target = load_target(&state, &user, id).await?;
    // 他人且角色不低于自己 → 拒绝（super 除外）；自己始终可改
    if !user.is_super() && id != user.id && target.roles.max_rank() >= user.max_rank() {
        return Err(AppError::Forbidden("无权重置该账号密码".to_string()));
    }
    if !state
        .users
        .update_password(
            id,
            &crate::repo::hash_password(body.password.clone()).await?,
        )
        .await?
    {
        return Err(AppError::NotFound("用户不存在".to_string()));
    }
    // 被重置者手里的旧 token 立即失效
    state.revoke_tokens(id);
    tracing::info!(id = %id, by = ?user.username, "password reset");
    ok_empty()
}

pub async fn remove(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> AppResult<Resp<serde_json::Value>> {
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("用户不存在".to_string()))?;
    if id == user.id {
        return Err(AppError::BadRequest("不能删除当前账号".to_string()));
    }
    let target = load_target(&state, &user, id).await?;
    state.users.remove(id).await?;
    // 已删账号不可能再登录，条目随 TTL 自然回收
    state.revoke_tokens(id);
    tracing::info!(
        id = %id,
        username = ?target.username,
        by = ?user.username,
        "user deleted"
    );
    ok_empty()
}
