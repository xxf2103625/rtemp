use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::Response;
use std::task::{Context, Poll};
use tower::Layer;
use uuid::Uuid;

use super::access::Access;
use super::jwt;
use super::role::Role;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// 已认证用户。由 `auth_middleware` 注入 extensions，handler 用 `Extension<AuthUser>` 取用。
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: Uuid,
    pub username: String,
    pub roles: Vec<Role>,
}

impl AuthUser {
    pub fn is_super(&self) -> bool {
        self.max_rank() >= Role::SuperAdmin.rank()
    }

    /// 严格高于目标角色集合（跨资源约束原语，docs/AUTH.md §2）。
    /// 模版门面 API：骨架 handler 未全部用到，派生项目按需取用。
    #[allow(dead_code)]
    pub fn outranks(&self, target: &[Role]) -> bool {
        self.max_rank() > target.max_rank()
    }
}

impl Access for AuthUser {
    fn allows(&self, required: Role) -> bool {
        self.roles.allows(required)
    }

    fn max_rank(&self) -> u8 {
        self.roles.max_rank()
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if let Some(user) = parts.extensions.get::<AuthUser>() {
            return Ok(user.clone());
        }
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| {
                AppError::Unauthorized("登录已过期，请重新登录".to_string())
            })?;
        let claims = jwt::verify(&state.config.jwt_secret, token)?;
        let id = Uuid::parse_str(&claims.sub).map_err(|_| {
            AppError::Unauthorized("登录已过期，请重新登录".to_string())
        })?;
        Ok(AuthUser {
            id,
            username: claims.username,
            roles: claims.roles,
        })
    }
}

/// 路由级最低角色要求，经 `required_role` layer 写入请求扩展位。
#[derive(Debug, Clone, Copy)]
pub struct RequiredRole(pub Role);

#[derive(Clone)]
pub struct RequiredRoleLayer(Role);

#[derive(Clone)]
pub struct SetRequiredRole<S> {
    inner: S,
    role: Role,
}

impl<S> Layer<S> for RequiredRoleLayer {
    type Service = SetRequiredRole<S>;

    fn layer(&self, inner: S) -> Self::Service {
        SetRequiredRole {
            inner,
            role: self.0,
        }
    }
}

impl<S, B> tower::Service<Request<B>> for SetRequiredRole<S>
where
    S: tower::Service<Request<B>>,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = S::Future;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, mut req: Request<B>) -> Self::Future {
        req.extensions_mut().insert(RequiredRole(self.role));
        self.inner.call(req)
    }
}

/// 挂载方式见 docs/AUTH.md §3：`.layer(required_role(Role::Admin))`。
pub fn required_role(role: Role) -> RequiredRoleLayer {
    RequiredRoleLayer(role)
}

/// 全局鉴权中间件：401（缺 token / 验签失败 / 过期）→ 403（角色不足）→ 注入 AuthUser。
pub async fn auth_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> AppResult<Response> {
    // 拆出 parts 做提取，再放回，避免所有权问题
    let (mut parts, body) = req.into_parts();
    let user = AuthUser::from_request_parts(&mut parts, &state).await?;
    req = Request::from_parts(parts, body);

    if let Some(RequiredRole(required)) = req.extensions().get::<RequiredRole>()
        && !user.allows(*required)
    {
        return Err(AppError::Forbidden("权限不足".to_string()));
    }

    req.extensions_mut().insert(user);
    Ok(next.run(req).await)
}
