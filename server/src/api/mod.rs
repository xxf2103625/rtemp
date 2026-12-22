mod auth;
mod biz_config;
mod health;
mod meta;
mod users;

use axum::Router;
use axum::http::{HeaderValue, Method, header};
use axum::routing::{get, post};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::auth::{Role, guard};
use crate::state::AppState;

pub fn router(state: AppState) -> Router {
    let auth_layer =
        axum::middleware::from_fn_with_state(state.clone(), guard::auth_middleware);

    // 登录态接口：单一全局鉴权中间件（docs/AUTH.md §3）
    let plain_authed = Router::new()
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route(
            "/auth/password",
            axum::routing::put(auth::change_password),
        )
        .route("/roles", get(meta::roles))
        .route("/dashboard/summary", get(meta::summary))
        .route_layer(auth_layer.clone());

    // 用户管理整体要求 admin+（docs/API.md 接口清单）。
    // 层序敏感：required_role 必须在 auth 中间件之外，
    // 先写入 RequiredRole 扩展位，中间件才能读到并做角色判定。
    let admin_routes = Router::new()
        .route("/users", get(users::list).post(users::create))
        .route(
            "/users/{id}",
            axum::routing::put(users::update).delete(users::remove),
        )
        .route("/users/{id}/password", axum::routing::put(users::reset_password))
        .route("/biz-config", get(biz_config::get).put(biz_config::put))
        .route_layer(auth_layer)
        .layer(guard::required_role(Role::Admin));

    let authed = plain_authed.merge(admin_routes);

    let app = Router::new()
        .route("/api/health", get(health::health))
        .route("/api/auth/login", post(auth::login))
        .nest("/api", authed)
        .layer(cors_layer(&state))
        .with_state(state.clone());

    // 生产托管前端产物；目录不存在（纯开发态）则仅暴露 API
    if std::path::Path::new(&state.config.static_dir).is_dir() {
        app.fallback_service(ServeDir::new(&state.config.static_dir).fallback(
            ServeFile::new(format!("{}/index.html", state.config.static_dir)),
        ))
    } else {
        tracing::warn!(dir = %state.config.static_dir, "static dir missing, serving API only");
        app
    }
}

fn cors_layer(state: &AppState) -> CorsLayer {
    let origins: Vec<HeaderValue> = state
        .config
        .cors_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
        .max_age(std::time::Duration::from_secs(600))
}
