use axum::Extension;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use validator::Validate;

use crate::auth::Role;
use crate::auth::guard::AuthUser;
use crate::auth::jwt;
use crate::client_ip::ClientIp;
use crate::error::{AppError, AppResult};
use crate::extract::{Json, Resp};
use crate::repo::UserRec;
use crate::respond::{ok, ok_empty};
use crate::state::AppState;

#[derive(Deserialize, Validate)]
pub struct LoginIn {
    // 上限是日志与 argon2 的护栏：这两个值一条进日志（?转义），一条进哈希，
    // 不设上限就能拿 2 MB 的"用户名/密码"换一次哈希 + 一行超长日志
    #[validate(length(min = 1, max = 64, message = "用户名不合法"))]
    pub username: String,
    #[validate(length(min = 1, max = 128, message = "密码不合法"))]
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
    pub created_at: chrono::DateTime<chrono::Local>,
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

/// 口令不进 Debug：日志字段现在都是逐条手写的，留个 `?body` 的口子就可能把明文
/// 口令写进文件通道
impl std::fmt::Debug for LoginIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginIn")
            .field("username", &self.username)
            .field("password", &"***")
            .finish()
    }
}

const BAD_CREDENTIALS: &str = "用户名或密码错误";
const TOKEN_EXPIRED: &str = "登录已过期，请重新登录";

/// 登录限流：同一**客户端** ≤10 次/60s（未认证公开面，每次尝试都吃 argon2），超限 42900。
/// 地址取 `ClientIp`（反代后是 XFF 里的真客户端，见 src/client_ip.rs），不是 TCP 对端
pub async fn login_rate_limit(
    State(state): State<AppState>,
    Extension(client): Extension<ClientIp>,
    req: Request,
    next: Next,
) -> AppResult<Response> {
    let key = client.key();
    if !state.limiter.allow(key, chrono::Utc::now().timestamp()) {
        tracing::warn!(ip = %key, "login rate limited");
        return Err(AppError::TooManyRequests(
            "登录尝试过于频繁，请一分钟后再试".to_string(),
        ));
    }
    Ok(next.run(req).await)
}

pub async fn login(
    State(state): State<AppState>,
    Extension(client): Extension<ClientIp>,
    Json(body): Json<LoginIn>,
) -> AppResult<Resp<serde_json::Value>> {
    body.validate()?;
    // 限流、锁定、日志用同一个地址：换一头都能绕开另一头
    let key = client.key();
    // 口令失败按 IP + 用户名两个维度记账（src/rate.rs::LoginLockout）。
    // 顺序是"先验密、再记账"：锁定期内也验密，密码对就放行并清零，
    // 所以攻击者拿错密码只能把自己挡在外面，锁不死合法用户。
    let rec = match state
        .users
        .verify_login(&body.username, &body.password)
        .await?
    {
        Some(rec) => {
            state.lockout.record_success(key, &body.username);
            rec
        }
        None => {
            // 爆破信号必须留痕（此前失败零日志）
            tracing::warn!(username = ?body.username, ip = %key, "login failed");
            let rest =
                state
                    .lockout
                    .record_failure(key, &body.username, chrono::Utc::now().timestamp());
            return Err(match rest {
                Some(secs) => {
                    tracing::warn!(
                        username = ?body.username,
                        ip = %key,
                        cooldown_secs = secs,
                        "login locked"
                    );
                    AppError::TooManyRequests(format!("登录失败次数过多，请 {secs} 秒后再试"))
                }
                None => AppError::BadRequest(BAD_CREDENTIALS.to_string()),
            });
        }
    };
    if rec.status == 0 {
        tracing::warn!(username = ?body.username, ip = %key, "login blocked: disabled");
        return Err(AppError::Forbidden("账号已停用".to_string()));
    }
    let (token, expires_in) = jwt::issue(
        &state.config.jwt_secret,
        state.config.jwt_expires_secs,
        rec.id,
        &rec.username,
        &rec.roles,
    )?;
    tracing::info!(user = ?rec.username, "login ok");
    ok(serde_json::json!({
        "token": token,
        "expires_in": expires_in,
        "user": UserMe::from(&rec),
    }))
}

pub async fn logout(Extension(user): Extension<AuthUser>) -> AppResult<Resp<serde_json::Value>> {
    tracing::info!(user = ?user.username, "logout");
    ok_empty()
}

pub async fn me(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> AppResult<Resp<serde_json::Value>> {
    // token 有效但账号已被删除/停用 → 视为失效。
    // 鉴权中间件刻意不查库（每请求一次 DB 读不值当）：停用/删除的生效点
    // = 登录 + 本接口（前端路由守卫每次会话刷新必打），见 docs/AUTH.md §3。
    let rec = state
        .users
        .find_by_id(user.id)
        .await?
        .ok_or_else(|| AppError::Unauthorized(TOKEN_EXPIRED.to_string()))?;
    if rec.status == 0 {
        return Err(AppError::Unauthorized(
            "账号已停用，请联系管理员".to_string(),
        ));
    }
    ok(UserMe::from(&rec))
}

/// GET /api/auth/policy（任意登录态）：登录后可见的可编辑项——
/// 密码规则、分页默认值、可选头像集（个人中心选择器据此渲染，不再前端硬编码）。
pub async fn policy(State(state): State<AppState>) -> AppResult<Resp<serde_json::Value>> {
    let biz = state.biz.read();
    ok(serde_json::json!({
        "password": { "min_len": biz.password.min_len, "max_len": biz.password.max_len },
        "pagination": {
            "default_size": biz.pagination.default_size,
            "max_size": biz.pagination.max_size,
        },
        // 上传上限来自部署配置（RTP_UPLOAD_MAX_MB，1-20），下发给前端写文案，
        // 否则前端硬编码的"≤ 2 MB"会在改过配置的部署里说谎
        "upload": { "max_mb": state.config.upload_max_mb },
        "avatars": crate::repo::AVATARS,
    }))
}

#[derive(Debug, Deserialize, Validate)]
pub struct UpdateProfileIn {
    #[validate(length(min = 1, max = 32, message = "昵称需 1-32 位"))]
    pub nickname: String,
    /// 头像：内置头像集内的路径，或本人经 `POST /api/uploads` 得到的同源上传件路径；
    /// null 清除。两类都是服务端生成的同源路径，不接受任意字符串
    pub avatar: Option<String>,
}

/// 服务端生成的上传件路径形状：`/uploads/<uuid>.<png|jpg|webp|gif>`
fn is_upload_path(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("/uploads/") else {
        return false;
    };
    // 只允许 name.ext 一段，扩展名限定在上传接口会产出的那几个
    let Some((name, ext)) = rest.split_once('.') else {
        return false;
    };
    uuid::Uuid::parse_str(name).is_ok() && matches!(ext, "png" | "jpg" | "webp" | "gif")
}

/// 本人自助改资料（PUT /api/auth/profile）：昵称 + 头像，不碰角色/状态。
/// 返回最新 UserMe，前端直接刷新会话，省一次 /auth/me。
pub async fn update_profile(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<UpdateProfileIn>,
) -> AppResult<Resp<serde_json::Value>> {
    body.validate()?;
    // 头像只接受内置集内路径或本服务生成的上传件路径（或 null），
    // 杜绝任意字符串注入 <img src>（javascript:、外链、data: 长串等）
    if let Some(a) = &body.avatar
        && !(crate::repo::AVATARS.contains(&a.as_str()) || is_upload_path(a))
    {
        return Err(AppError::BadRequest("头像不在可选范围内".to_string()));
    }
    if !state
        .users
        .update_self_profile(user.id, &body.nickname, body.avatar.as_deref())
        .await?
    {
        return Err(AppError::Unauthorized(TOKEN_EXPIRED.to_string()));
    }
    tracing::info!(id = %user.id, username = ?user.username, "profile updated by self");
    let rec = state
        .users
        .find_by_id(user.id)
        .await?
        .ok_or_else(|| AppError::Unauthorized(TOKEN_EXPIRED.to_string()))?;
    ok(UserMe::from(&rec))
}

#[derive(Debug, Deserialize, Validate)]
pub struct ChangePasswordIn {
    /// 必须验旧口令：否则一次 token 泄漏即可静默改密完成永久接管
    #[validate(length(min = 1, message = "请输入旧密码"))]
    pub old_password: String,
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
    // 账号在 token 有效期内被删除 → 如实报 401，不得假报成功
    let rec = state
        .users
        .find_by_id(user.id)
        .await?
        .ok_or_else(|| AppError::Unauthorized(TOKEN_EXPIRED.to_string()))?;
    if !crate::repo::verify_password(body.old_password.clone(), rec.password_hash.clone()).await? {
        return Err(AppError::BadRequest("旧密码不正确".to_string()));
    }
    if !state
        .users
        .update_password(
            user.id,
            &crate::repo::hash_password(body.password.clone()).await?,
        )
        .await?
    {
        return Err(AppError::Unauthorized(TOKEN_EXPIRED.to_string()));
    }
    // 改密即吊销自己的旧 token（被盗的 token 不会跟着前端登出）
    state.revoke_tokens(user.id);
    tracing::info!(id = %user.id, username = ?user.username, "password changed by self");
    ok_empty()
}
