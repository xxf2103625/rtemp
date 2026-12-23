mod access;
mod audit;
mod auth;
mod biz_config;
mod health;
mod meta;
mod upload;
mod users;

use axum::Router;
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tower::Service;
use tower_http::compression::{CompressionLayer, CompressionLevel};
use tower_http::cors::CorsLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::services::{ServeDir, ServeFile};
use tracing::Instrument;

use crate::auth::{Role, guard};
use crate::client_ip;
use crate::error::AppError;
use crate::state::AppState;

fn is_api_path(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

/// 未知 `/api/*` 返回 40400 信封，不得落入 SPA fallback（前端会静默拿到 index.html）
async fn api_not_found() -> Response {
    AppError::NotFound("接口不存在".to_string()).into_response()
}

pub fn router(state: AppState) -> Router {
    let auth_layer = axum::middleware::from_fn_with_state(state.clone(), guard::auth_middleware);
    // opt-in 审计层：默认不启用，只有显式 `.layer(audit_layer)` 的接口才记审计。
    // 挂在具体接口上（见下方标注「审计」处）；去掉 `.layer(...)` 即关闭该接口审计。
    let audit_layer = axum::middleware::from_fn_with_state(state.clone(), audit::audit_layer);

    // 登录态接口：单一全局鉴权中间件（docs/AUTH.md §3）
    let plain_authed = Router::new()
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/auth/policy", get(auth::policy))
        // 审计示例：改密挂 audit_layer（route 层在 auth 之内，可读 AuthUser）
        .route(
            "/auth/password",
            axum::routing::put(auth::change_password).layer(audit_layer.clone()),
        )
        .route("/auth/profile", axum::routing::put(auth::update_profile))
        .route("/roles", get(meta::roles))
        .route("/dashboard/summary", get(meta::summary))
        .route("/dashboard/trend", get(meta::trend))
        .route_layer(auth_layer.clone());

    // 用户管理整体要求 admin+（docs/API.md 接口清单）。
    // 层序敏感：required_role 必须在 auth 中间件之外，
    // 先写入 RequiredRole 扩展位，中间件才能读到并做角色判定。
    let admin_routes = Router::new()
        .route("/users", get(users::list).post(users::create))
        .route(
            "/users/{id}",
            // 审计示例：仅删除操作挂 audit_layer（编辑不审计）
            axum::routing::put(users::update).delete(users::remove.layer(audit_layer.clone())),
        )
        .route(
            "/users/{id}/password",
            axum::routing::put(users::reset_password),
        )
        // 审计示例：业务配置变更挂 audit_layer（GET 不审计）
        .route(
            "/biz-config",
            get(biz_config::get).put(biz_config::put.layer(audit_layer.clone())),
        )
        .route("/audit-logs", get(audit::list))
        .route_layer(auth_layer.clone())
        .layer(guard::required_role(Role::Admin));

    // 上传（头像）单独一组：body 上限按配置放宽（其余接口仍走 axum 默认 2MB），
    // 且不吃全局请求超时，用自己的 120 秒预算——multipart 的 body 在 handler 里读，
    // 客户端上行时间会全算进全局那 10 秒（api/upload.rs::UPLOAD_BUDGET）
    let upload_routes = Router::new()
        .route(
            "/uploads",
            post(upload::upload)
                .layer(axum::extract::DefaultBodyLimit::max(upload::body_limit(
                    state.config.upload_max_mb,
                )))
                .layer(axum::middleware::from_fn(upload::budget_layer)),
        )
        .route_layer(auth_layer.clone());

    // 超时这层挂在"会算不完"的路由组上（登录 + 登录态接口），不挂整站，理由见
    // src/timeout.rs。配 0 时 enforce 直接放行，所以这里无条件挂
    let timeout_layer = axum::middleware::from_fn_with_state(state.clone(), crate::timeout::layer);
    let authed = plain_authed
        .merge(admin_routes)
        .layer(timeout_layer.clone())
        .merge(upload_routes);

    let app = Router::new()
        .route("/api/health", get(health::health))
        // 就绪探针：探一次数据库，失败 503。给 LB 摘流量与滚动发布放量用；
        // 存活探针（/api/health）不查库，两者不能合成一个，见 api/health.rs。
        .route("/api/ready", get(health::ready))
        .route("/api/site", get(health::site))
        .route(
            "/api/auth/login",
            // 限流在最外（先把 argon2 挡在门外），超时在它里面包住真正的处理
            post(auth::login)
                .layer(timeout_layer)
                .layer(axum::middleware::from_fn_with_state(
                    state.clone(),
                    auth::login_rate_limit,
                )),
        )
        .nest("/api", authed)
        .layer(cors_layer(&state))
        .with_state(state.clone());

    // 上传件公开读：/uploads/<uuid>.<ext>（<img> 带不了 Authorization，UUID 名即凭证）。
    // nest_service 是显式路由，优先于下面的 fallback_service，不会被 SPA 兜底吞掉；
    // 目录在 main.rs 启动时已建好。文件名由服务端生成 ⇒ 内容不可变，给一年缓存。
    let app = app
        .nest_service("/uploads", ServeDir::new(&state.config.upload_dir))
        .layer(axum::middleware::from_fn(immutable_on_success));

    // 生产托管前端产物；目录不存在（纯开发态）则仅暴露 API。
    // SPA fallback 之前先拦掉 /api 前缀：未知接口路径给 40400 信封，不给 index.html。
    let app = if std::path::Path::new(&state.config.static_dir).is_dir() {
        let spa = ServeDir::new(&state.config.static_dir).fallback(ServeFile::new(format!(
            "{}/index.html",
            state.config.static_dir
        )));
        app.fallback_service(tower::service_fn(move |req: Request| {
            let mut spa = spa.clone();
            async move {
                if is_api_path(req.uri().path()) {
                    return Ok::<_, std::convert::Infallible>(api_not_found().await);
                }
                let immutable = req.uri().path().starts_with("/assets/");
                Ok::<_, std::convert::Infallible>(match spa.call(req).await {
                    Ok(resp) => {
                        let mut resp = resp.map(axum::body::Body::new);
                        // vite 产物文件名带内容 hash，可永久缓存；index.html 必须每次校验，
                        // 否则部署后浏览器还引用旧 hash 的 chunk（分包越多，旧引用越容易 404）。
                        resp.headers_mut().insert(
                            header::CACHE_CONTROL,
                            HeaderValue::from_static(if immutable {
                                "public, max-age=31536000, immutable"
                            } else {
                                "no-cache"
                            }),
                        );
                        resp
                    }
                    Err(e) => {
                        AppError::Internal(anyhow::anyhow!("静态文件服务故障: {e}")).into_response()
                    }
                })
            }
        }))
    } else {
        tracing::warn!(dir = %state.config.static_dir, "static dir missing, serving API only");
        app.fallback(api_404_no_spa)
    };
    // 处理超时不在这里挂：它挂在会算不完的那几组路由上（上面 `authed` 与登录路由），
    // 位置仍在 access 之内——超时也必须留下一行 access，那条恰恰是最想看的那条。
    // access log（`runtime.log.access`，默认开）：只在打开时挂这层，关掉时一个请求
    // 都不多走。位置选在 rid 各层**之内**（后面注册的层更靠外），响应回到这里时
    // `x-request-id` 已由 Propagate 写好，能一起记进这行；只记 /api/*，见 api/access.rs
    let app = if state.config.log.access {
        app.layer(axum::middleware::from_fn(access::layer))
    } else {
        app
    };
    // 客户端 IP：反代后 TCP 对端是代理，按 `runtime.trusted_proxies` 决定要不要从
    // X-Forwarded-For 取真客户端（src/client_ip.rs）。必须挂在 access / 审计 /
    // 登录限流与锁定的**外层**（后注册的层更靠外），它们只读解析结果，
    // 谁都不该自己去碰 ConnectInfo
    let app = app.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        client_ip::layer,
    ));
    // API 与静态产物统一带安全响应头
    let app = app.layer(axum::middleware::from_fn(security_headers));
    // 压缩放最外层（静态产物 + JSON 都压）。前端已按路由分包，但分包只减少"下几个文件"，
    // 不压缩首屏仍是原文：实测 1.29 MB 原文 vs ~330 kB gzip。级别取 4 而不是各算法默认值
    // （br 默认 11）：300 kB 的 react chunk 压一次要 ~100ms CPU/请求，4 级体积只大几个百分点。
    // 小响应由 tower-http 默认谓词（SizeAbove + 内容类型白名单）跳过，不白烧 CPU。
    let app = app.layer(
        CompressionLayer::new()
            .gzip(true)
            .br(true)
            .quality(CompressionLevel::Precise(4)),
    );
    // 请求 ID 贯穿（从外到内）：
    // 1. SetRequestId：上游网关/nginx 已带 X-Request-Id 就复用，没有才生成 UUID；
    //    （normalize_request_id 在它外层，先把不合规的上游 id 摘掉再生成）
    // 2. Propagate：把同一个 id 回写响应头，前端提示能带上，用户报障一句话对上日志行；
    // 3. request_id_span：把 id 放进 tracing span，这条请求里所有日志（含 error.rs 报错、
    //    审计 spawn 出去的写入）自动带 rid，不必每个 handler 传参。
    app.layer(axum::middleware::from_fn(request_id_span))
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        // 后注册者在更外层，所以请求方向上它先跑：此时还没生成 UUID，只有上游带进来的
        // 原始头，正好只校验外部输入
        .layer(axum::middleware::from_fn(normalize_request_id))
}

/// 上传件命中即给一年缓存（UUID 文件名不会变内容）。404 不缓存：文件可能"先被请求
/// 后被写入"，把未命中钉一年会永远看不到新文件。
///
/// **必须按路径判断**：`.layer()` 作用到它之前注册的所有路由，也就是 `/api/*` 也被
/// 包进来了。API 是实时数据，而 HTTP 缓存键只有 URL（`Authorization` 不参与），给
/// `/api/auth/me` 打 immutable 会把上一个人的身份与角色在同一个浏览器里钉一年。
async fn immutable_on_success(req: Request, next: axum::middleware::Next) -> Response {
    let immutable = req.uri().path().starts_with("/uploads/");
    let mut res = next.run(req).await;
    if immutable && res.status().is_success() {
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    res
}

/// 上游 id 的长度上限：够放网关/链路的 trace id，又挡住"一个请求把 5 KB 字符串
/// 写进它自己的每条日志并回显给前端"。
const MAX_REQUEST_ID_LEN: usize = 64;

/// 收敛客户端可自带的 `X-Request-Id`：这个值会被原样回显给前端（用户截图里就带）
/// 并进这条请求的每一条日志，所以它虽然有用，却是外部输入。不在白名单字符集内、
/// 或超过 [`MAX_REQUEST_ID_LEN`] 的一律当作没带，交给 SetRequestId 生成 UUID——
/// 截断会让两个不同的上游 id 撞成一个，不如直接换一个。
async fn normalize_request_id(mut req: Request, next: axum::middleware::Next) -> Response {
    let usable = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| {
            !s.is_empty()
                && s.len() <= MAX_REQUEST_ID_LEN
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        });
    // 没带（多数请求）与带了但不合规都走到摘除；只有真摘掉一个坏值才记一句，
    // 免得正常流量被 debug 日志刷屏
    let dropped = if usable {
        None
    } else {
        req.headers_mut().remove("x-request-id")
    };
    if let Some(prev) = dropped {
        tracing::debug!(
            value_len = prev.as_bytes().len(),
            "忽略不合规的上游 X-Request-Id，改为服务端生成"
        );
    }
    next.run(req).await
}

/// 把 X-Request-Id 绑进当前 span（缺头说明不走 router 的直连测试，用 `-` 占位）。
/// 用 `instrument` 而不是 `span.enter()`：跨 await 持有 EnterGuard 在任务被别的线程
/// 续接时会踩 tracing 的同线程丢弃断言。
async fn request_id_span(req: Request, next: axum::middleware::Next) -> Response {
    let rid = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-")
        .to_string();
    let span = tracing::info_span!("http", rid = %rid);
    async move { next.run(req).await }.instrument(span).await
}

/// 基础安全头。CSP 的 style-src 'unsafe-inline' 是 antd css-in-js 的硬需求；
/// token 走 localStorage + Bearer（无 cookie），frame-ancestors 'self' 挡点击劫持。
///
/// `script-src 'self'` 故意不给 'unsafe-inline'：代价是 `index.html` 里写不了内联脚本
/// （被拦是静默的，页面照常渲染），主题首帧那段因此是 `web/public/theme-boot.js` 这个同源文件。
/// 想改回内联就得连 nonce 一起改（服务端每次注入），别顺手加 'unsafe-inline'。
async fn security_headers(req: Request, next: axum::middleware::Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
             img-src 'self' data:; font-src 'self' data:; connect-src 'self'; frame-ancestors 'self'",
        ),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    res
}

async fn api_404_no_spa(uri: axum::http::Uri) -> Response {
    if is_api_path(uri.path()) {
        api_not_found().await
    } else {
        (
            StatusCode::NOT_FOUND,
            "static dir missing, serving API only",
        )
            .into_response()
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
        // 跨域（前端 dev 5173 → 8080）时浏览器才需要显式放行读这个响应头
        .expose_headers([header::HeaderName::from_static("x-request-id")])
        .max_age(std::time::Duration::from_secs(600))
}

#[cfg(test)]
mod http_tests {
    use super::router;
    use crate::auth::Role;
    use crate::auth::jwt;
    use crate::auth::revoke::Revocations;
    use crate::biz_config::SharedBiz;
    use crate::config::Config;
    use crate::repo::memory::{MemAuditStore, MemBizStore, MemUserStore};
    use crate::repo::{AuditStore, BizStore, UserRepo};
    use crate::state::AppState;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// 内存仓储搭全量路由：钉死中间件层序、信封契约、跨资源约束（docs/AUTH.md §5）
    async fn app() -> (axum::Router, AppState) {
        app_with(|_| {}).await
    }

    /// 同上，但允许改运行时配置：只有 HTTP 层才看得见的行为（超时这类）得这么搭
    async fn app_with(tweak: impl FnOnce(&mut Config)) -> (axum::Router, AppState) {
        let (mut config, biz_defaults) = Config::load().unwrap();
        tweak(&mut config);
        // 信任表塞一个回环段，让反代相关的 HTTP 测试能拿 127.0.0.1 当代理对端。
        // 其余测试注入的是 9.9.x.x，不在这段里，行为与出厂默认（谁都不信）一致
        config.trusted_proxies =
            crate::client_ip::TrustedProxies::parse(&["127.0.0.0/8".to_string()]).unwrap();
        // access 层随出厂默认开着：下面每个 HTTP 测试都顺带跑一遍它
        // （oneshot 没有 ConnectInfo，正好钉住"取不到 ip 就记 -"这条降级路径不 panic）
        let users: std::sync::Arc<dyn UserRepo> = std::sync::Arc::new(MemUserStore::seed());
        let biz_store: std::sync::Arc<dyn BizStore> = std::sync::Arc::new(MemBizStore);
        let audit: std::sync::Arc<dyn AuditStore> = std::sync::Arc::new(MemAuditStore::default());
        let biz = biz_store.load(&biz_defaults).await.unwrap();
        let state = AppState::new(
            config,
            SharedBiz::new(biz),
            users,
            biz_store,
            audit,
            std::sync::Arc::new(Revocations::new(86_400)),
        );
        let app = router(state.clone());
        (app, state)
    }

    /// 慢慢流进来的 body：4 块、每块之间 sleep 50ms（测试运行时时间默认暂停，
    /// 这里花的是虚拟时间，不真等 200ms）
    fn slow_body() -> Body {
        use tokio_stream::StreamExt as _;
        let chunks = tokio_stream::iter(0..4u8).then(|_| async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            Ok::<_, std::convert::Infallible>(axum::body::Bytes::from_static(
                b"chunk-chunk-chunk\n",
            ))
        });
        Body::from_stream(chunks)
    }

    /// 上传用自己的 120 秒预算，不吃全局 `request_timeout_secs`。
    /// 全局上限调到 60ms，body 要 200ms 才流完：上传不该 504，同样慢的 JSON 接口
    /// 必须还是 504——对照组放一起才钉得住，否则"这层压根没生效"也能让测试变绿。
    /// 反证是真机测的：2 MB / 120 KB/s 上行在 3s 上限下 3.2 秒就 50400。
    #[tokio::test]
    async fn upload_gets_its_own_budget() {
        let (app, state) =
            app_with(|c| c.request_timeout = std::time::Duration::from_millis(60)).await;
        let token = token_for(&state, "admin").await;

        let up = app
            .clone()
            .oneshot(
                Request::post("/api/uploads")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "multipart/form-data; boundary=x")
                    .body(slow_body())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_ne!(
            up.status(),
            StatusCode::GATEWAY_TIMEOUT,
            "上传被全局 request_timeout 砍断了：客户端上行时间不该算进这层的预算"
        );

        let other = app
            .oneshot(
                Request::put("/api/auth/profile")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(slow_body())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            other.status(),
            StatusCode::GATEWAY_TIMEOUT,
            "对照组必须还是 504，否则上面那条断言什么都没钉住"
        );
    }

    async fn token_for(state: &AppState, username: &str) -> String {
        let rec = state
            .users
            .find_by_username(username)
            .await
            .unwrap()
            .expect("种子账号存在");
        jwt::issue(
            &state.config.jwt_secret,
            state.config.jwt_expires_secs,
            rec.id,
            &rec.username,
            &rec.roles,
        )
        .unwrap()
        .0
    }

    /// 审计写已移出响应路径（spawn，见 api/audit.rs），断言前等它落地
    async fn wait_audit_total(app: &axum::Router, auth: &str, want: u64) -> serde_json::Value {
        for _ in 0..100 {
            let req = Request::builder()
                .uri("/api/audit-logs")
                .header("authorization", auth)
                .body(Body::empty())
                .unwrap();
            let (_, j) = body_json(app, req).await;
            if j["data"]["total"].as_u64() == Some(want) {
                return j;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("审计写入未在 2s 内落地（期望 {want} 条）");
    }

    async fn body_json(app: &axum::Router, req: Request<Body>) -> (StatusCode, serde_json::Value) {
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn no_token_is_401_envelope() {
        let (app, _) = app().await;
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/users")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json["code"], 40100);
    }

    /// 默认口令提醒：种子账号未改密时 summary 报 true，改完立刻变 false
    /// （部署检查单里那条"种子密码已改"的运行时兜底）
    #[tokio::test]
    async fn summary_flags_default_password_until_changed() {
        let (app, state) = app().await;
        let summary = |auth: String| {
            Request::builder()
                .uri("/api/dashboard/summary")
                .header("authorization", auth)
                .body(Body::empty())
                .unwrap()
        };
        let mut auth = format!("Bearer {}", token_for(&state, "admin").await);
        let (status, json) = body_json(&app, summary(auth.clone())).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            json["data"]["default_password_in_use"],
            serde_json::json!(true),
            "还在用 admin123 必须提醒"
        );

        let (status, _) = body_json(
            &app,
            Request::builder()
                .method("PUT")
                .uri("/api/auth/password")
                .header("content-type", "application/json")
                .header("authorization", auth)
                .body(Body::from(
                    r#"{"old_password":"admin123","password":"brandnew123"}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        // 改密吊销本人旧 token；`iat` 是秒级粒度，同秒签发的新 token 也会被判失效
        tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
        auth = format!("Bearer {}", token_for(&state, "admin").await);
        let (_, json) = body_json(&app, summary(auth)).await;
        assert_eq!(
            json["data"]["default_password_in_use"],
            serde_json::json!(false),
            "改过密码后不该再提醒"
        );
    }

    /// 趋势接口：窗口长度恰为 days、日期连续且末项是今天（UTC）、缺日补 0
    /// （种子用户全落在今天，前面几天必须是 0 而不是缺项）；越界报 40000。
    #[tokio::test]
    async fn dashboard_trend_window_and_validation() {
        let (app, state) = app().await;
        let auth = format!("Bearer {}", token_for(&state, "admin").await);
        let trend = |uri: String| {
            Request::builder()
                .uri(uri)
                .header("authorization", auth.clone())
                .body(Body::empty())
                .unwrap()
        };

        let (status, json) = body_json(&app, trend("/api/dashboard/trend?days=9".into())).await;
        assert_eq!(status, StatusCode::OK);
        let days = json["data"]["days"]
            .as_array()
            .expect("data.days 必须是数组");
        assert_eq!(days.len(), 9, "长度必须恰为 days");
        // 口径与 handler 同源：服务端本地日历日
        let today = crate::repo::trend_date(chrono::Local::now());
        let fmt = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
        assert_eq!(
            days[8]["date"],
            fmt(today),
            "末项必须是今天（服务端本地日）"
        );
        assert_eq!(
            days[0]["date"],
            fmt(today - chrono::Duration::days(8)),
            "首日应是 today-8，窗口不能漂"
        );
        let new_users: u64 = days
            .iter()
            .map(|d| d["new_users"].as_u64().expect("new_users 是数字"))
            .sum();
        assert_eq!(
            new_users,
            state.users.total().await.unwrap(),
            "每日新增合计应等于账号总数"
        );

        // 缺省 days = 7
        let (status, json) = body_json(&app, trend("/api/dashboard/trend".into())).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["data"]["days"].as_array().unwrap().len(), 7);

        for q in ["days=0", "days=99"] {
            let (status, json) = body_json(&app, trend(format!("/api/dashboard/trend?{q}"))).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{q} 必须 400");
            assert_eq!(json["code"], 40000, "{q} 必须报 40000");
        }
    }

    /// 就绪探针：公开可访问（不带 token），内存仓储恒 ready。
    /// 503 分支是纯映射，钉在 api/health.rs 的 probe 单测里。
    #[tokio::test]
    async fn ready_probe_is_public_and_200() {
        let (app, _) = app().await;
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["code"], 0);
        assert_eq!(json["data"]["db"], "up");
    }

    #[tokio::test]
    async fn bad_signature_is_401_envelope() {
        let (app, state) = app().await;
        let mut t = token_for(&state, "admin").await;
        t.pop(); // 破坏签名
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/users")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json["code"], 40100);
    }

    /// 层序回归钉死：required_role 在 auth 外层，viewer 打 admin 路由必须 403
    /// （若层序写反，RequiredRole 扩展位读不到，这里会变成 200）
    #[tokio::test]
    async fn viewer_on_admin_route_is_403() {
        let (app, state) = app().await;
        let t = token_for(&state, "viewer").await;
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/users")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["code"], 40300);
    }

    #[tokio::test]
    async fn admin_passes_and_me_roundtrips() {
        let (app, state) = app().await;
        let t = token_for(&state, "admin").await;
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/auth/me")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["code"], 0);
        assert_eq!(json["data"]["username"], "admin");
    }

    /// 停用账号：token 仍验签通过（中间件不查库是设计取舍），
    /// 但 /auth/me 必须 40100 把前端踢回登录页
    #[tokio::test]
    async fn disabled_user_me_is_401() {
        let (app, state) = app().await;
        let t = token_for(&state, "viewer").await;
        let rec = state
            .users
            .find_by_username("viewer")
            .await
            .unwrap()
            .unwrap();
        state
            .users
            .update_profile(rec.id, "访客", &[Role::Viewer], 0)
            .await
            .unwrap();
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/auth/me")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json["code"], 40100);
        assert_eq!(json["msg"], "账号已停用，请联系管理员");
    }

    #[tokio::test]
    async fn unknown_api_path_is_40400_envelope() {
        let (app, _) = app().await;
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/typo")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["code"], 40400);
    }

    #[tokio::test]
    async fn bad_json_and_query_are_enveloped() {
        let (app, state) = app().await;
        let req = Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .extension(axum::extract::connect_info::ConnectInfo(
                "127.0.0.9:1".parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::from("{oops"))
            .unwrap();
        let (status, json) = body_json(&app, req).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["code"], 40000);

        let t = token_for(&state, "admin").await;
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/users?page=abc")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["code"], 40000);
    }

    /// 未知角色码的 token 视为失效（claims 反序列化失败 → 401，不是 500）
    #[tokio::test]
    async fn unknown_role_token_is_401() {
        let (app, state) = app().await;
        // roles 里塞未知码：Claims 反序列化失败 → 401（不是 500）
        #[derive(serde::Serialize)]
        struct Raw {
            sub: String,
            username: String,
            roles: Vec<String>,
            exp: i64,
            iat: i64,
        }
        let raw = Raw {
            sub: uuid::Uuid::new_v4().to_string(),
            username: "ghost".into(),
            roles: vec!["wizard".into()],
            exp: chrono::Utc::now().timestamp() + 60,
            iat: chrono::Utc::now().timestamp(),
        };
        let header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256);
        let key =
            jsonwebtoken::EncodingKey::from_secret(state.config.jwt_secret.as_bytes()).unwrap();
        let token = jsonwebtoken::encode(&header, &raw, &key).unwrap();
        let (status, json) = body_json(
            &app,
            Request::builder()
                .uri("/api/auth/me")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json["code"], 40100);
    }

    /// 登录限流：同一客户端第 11 次 → 42900，按客户端隔离。
    ///
    /// 请求体是**截断的 JSON**：限流中间件在验密之前跑，所以计数与口令无关，
    /// 而这样一次尝试不付 argon2（~250ms）。用真口令打满 11 次要花 ~3s 纯哈希，
    /// 机器满载时能拖过 60 秒窗口——最早那几次滑出去，第 11 次就不限流了，
    /// 测试变成随机翻脸。窗口本身由 `rate::tests` 用注入的时间戳钉死
    #[tokio::test]
    async fn login_rate_limit_per_ip() {
        let (app, _) = app().await;
        let login = |ip: &'static str| {
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header("content-type", "application/json")
                .extension(axum::extract::connect_info::ConnectInfo(
                    format!("{ip}:1").parse::<std::net::SocketAddr>().unwrap(),
                ))
                .body(Body::from(r#"{"username":"admin""#))
                .unwrap()
        };
        for i in 0..10 {
            let (status, json) = body_json(&app, login("9.9.9.9")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "第 {i} 次还没到限流阈值");
            assert_eq!(json["code"], 40000);
        }
        let (status, json) = body_json(&app, login("9.9.9.9")).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "第 11 次必须限流");
        assert_eq!(json["code"], 42900);
        let (status, _) = body_json(&app, login("9.9.9.8")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "限流必须按客户端隔离");
    }

    /// 口令失败锁定（`src/rate.rs::LoginLockout`）：第 5 次失败 → 42900，
    /// 且**按 IP 与用户名两个维度分别收敛**；锁定期内正确密码照样放行
    #[tokio::test]
    async fn login_lockout_by_ip_and_username() {
        let (app, _) = app().await;
        let login = |ip: &'static str, user: &str, pass: &str| {
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header("content-type", "application/json")
                .extension(axum::extract::connect_info::ConnectInfo(
                    format!("{ip}:1").parse::<std::net::SocketAddr>().unwrap(),
                ))
                .body(Body::from(format!(
                    r#"{{"username":"{user}","password":"{pass}"}}"#
                )))
                .unwrap()
        };
        // 同一个 IP 连着错 4 次：还没到阈值，仍是普通口令错误
        for i in 1..5 {
            let (status, json) = body_json(&app, login("9.9.9.7", "admin", "nope")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "第 {i} 次不该锁");
            assert_eq!(json["code"], 40000);
        }
        let (status, json) = body_json(&app, login("9.9.9.7", "admin", "nope")).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "第 5 次必须锁上");
        assert_eq!(json["code"], 42900);
        assert!(
            json["msg"].as_str().is_some_and(|m| m.contains("秒后再试")),
            "得告诉用户还要等多久：{json}"
        );
        // 锁定期内正确密码必须放行，否则"一直输错"就能把管理员锁死（DoS 由防守方承担）
        let (status, _) = body_json(&app, login("9.9.9.7", "admin", "admin123")).await;
        assert_eq!(status, StatusCode::OK, "锁定期内正确密码必须放行");
        let (status, json) = body_json(&app, login("9.9.9.7", "admin", "nope")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "成功登录已把计数清零");
        assert_eq!(json["code"], 40000);

        // 用户名维度：分布式撞库每个 IP 只打一次，第 5 个 IP 也要撞上锁
        for ip in ["9.9.8.1", "9.9.8.2", "9.9.8.3", "9.9.8.4"] {
            let (status, json) = body_json(&app, login(ip, "nobody", "nope")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{ip} 第一次不该锁");
            assert_eq!(json["code"], 40000);
        }
        let (status, json) = body_json(&app, login("9.9.8.5", "nobody", "nope")).await;
        assert_eq!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "同一用户名跨 IP 也要攒够（只按 IP 就漏了）"
        );
        assert_eq!(json["code"], 42900);
        // 换个用户名，不受这个用户名的锁牵连（9.9.8.5 自己只攒了 1 次）
        let (status, _) = body_json(&app, login("9.9.8.5", "viewer", "nope")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "锁按维度隔离");
    }

    /// 反代后面限流/锁定必须跟着**客户端**走，不是代理的 IP：对端固定 127.0.0.1
    /// （在测试的信任表里，见 `app()`），靠 XFF 区分客户端。
    /// 顺带钉住 access log 记的 `ip` 也是解析后的客户端
    #[tokio::test]
    async fn login_lockout_follows_client_ip_behind_proxy() {
        let (app, _) = app().await;
        let cap = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        use tracing_subscriber::layer::SubscriberExt as _;
        let dispatcher = tracing::Dispatch::new(
            tracing_subscriber::registry::Registry::default().with(CaptureLayer(cap.clone())),
        );
        let _guard = tracing::dispatcher::set_default(&dispatcher);

        let login_via = |peer: &'static str, xff: &str, user: &str| {
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header("content-type", "application/json")
                .header("x-forwarded-for", xff)
                .extension(axum::extract::connect_info::ConnectInfo(
                    peer.parse::<std::net::SocketAddr>().unwrap(),
                ))
                .body(Body::from(format!(
                    r#"{{"username":"{user}","password":"nope"}}"#
                )))
                .unwrap()
        };
        // 同一个代理、同一个客户端连错 5 次 → 锁
        for i in 1..5 {
            let (status, json) =
                body_json(&app, login_via("127.0.0.1:1", "203.0.113.9", "admin")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "第 {i} 次不该锁");
            assert_eq!(json["code"], 40000);
        }
        let (status, _) = body_json(&app, login_via("127.0.0.1:1", "203.0.113.9", "admin")).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "第 5 次必须锁上");
        // 同一个代理后面的另一个客户端不该被牵连（按代理 IP 记账就会全中）
        let (status, json) =
            body_json(&app, login_via("127.0.0.1:1", "198.51.100.7", "viewer")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "别的客户端不该吃别人的锁");
        assert_eq!(json["code"], 40000);

        // 对端不可信时 XFF 一律无视：伪造的头绕不开按对端记的锁。
        // 每次换个干净用户名，证明拦住它的是**对端**维度而不是用户名维度
        for i in 1..5 {
            let (status, _) = body_json(&app, login_via("9.9.9.4:1", "1.1.1.1", "nobody")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "第 {i} 次不该锁");
        }
        let (status, _) = body_json(&app, login_via("9.9.9.4:1", "2.2.2.2", "nobody2")).await;
        assert_eq!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "对端不可信时换 XFF、换用户名都绕不开对端的锁"
        );

        let lines = cap.lock().unwrap();
        assert!(
            lines.iter().any(|l| l.contains("ip=203.0.113.9")),
            "access log 的 ip 必须是解析后的客户端，不是代理：{lines:?}"
        );
        assert!(
            !lines.iter().any(|l| l.contains("ip=127.0.0.1")),
            "反代场景下不该把代理地址记成客户端：{lines:?}"
        );
    }

    /// 本人改密：旧密码必须正确；改后旧 token 仍可用（无状态设计），
    /// 但新密码可登录、旧密码 40000
    #[tokio::test]
    async fn change_password_requires_old() {
        let (app, state) = app().await;
        let t = token_for(&state, "viewer").await;
        let (status, json) = body_json(
            &app,
            Request::builder()
                .method("PUT")
                .uri("/api/auth/password")
                .header("authorization", format!("Bearer {t}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"old_password":"wrong","password":"newpass123"}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["msg"], "旧密码不正确");

        let (status, json) = body_json(
            &app,
            Request::builder()
                .method("PUT")
                .uri("/api/auth/password")
                .header("authorization", format!("Bearer {t}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"old_password":"viewer123","password":"newpass123"}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["code"], 0);
        assert!(
            state
                .users
                .verify_login("viewer", "newpass123")
                .await
                .unwrap()
                .is_some()
        );
    }

    /// 个人中心自助改资料：越界头像 40000；成功返回最新 UserMe；角色不被自助改动
    #[tokio::test]
    async fn self_profile_update() {
        let (app, state) = app().await;
        let t = token_for(&state, "viewer").await;
        let put = |body: &'static str| {
            Request::builder()
                .method("PUT")
                .uri("/api/auth/profile")
                .header("authorization", format!("Bearer {t}"))
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap()
        };
        // 非内置集路径（且非同源）→ 拒绝
        let (status, json) =
            body_json(&app, put(r#"{"nickname":"改名","avatar":"/etc/passwd"}"#)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["msg"], "头像不在可选范围内");

        // 合法：昵称 + 内置头像 → 返回最新 UserMe
        let (status, json) = body_json(
            &app,
            put(r#"{"nickname":"改名","avatar":"/avatars/a03.svg"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["data"]["nickname"], "改名");
        assert_eq!(json["data"]["avatar"], "/avatars/a03.svg");

        // 落库；角色/状态不被自助接口改动
        let rec = state
            .users
            .find_by_username("viewer")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rec.nickname, "改名");
        assert_eq!(rec.avatar.as_deref(), Some("/avatars/a03.svg"));
        assert_eq!(rec.roles, vec![Role::Viewer]);
    }

    /// 审计筛选经真路由跑通：命中维度收窄列表与 total、非法值 40000。
    /// 查询参数名（actor/method/path/from/to）是前端契约的一部分，这里一并钉住。
    #[tokio::test]
    async fn audit_list_filters_and_validates() {
        let (app, state) = app().await;
        let auth = format!("Bearer {}", token_for(&state, "admin").await);
        let list = |uri: String, auth: String| {
            Request::builder()
                .uri(uri)
                .header("authorization", auth)
                .body(Body::empty())
                .unwrap()
        };
        wait_audit_total(&app, &auth, 0).await;

        // 造两条被审计的操作：删除用户（DELETE /users/{id} 挂了 audit_layer）
        for name in ["filt1", "filt2"] {
            let created = body_json(
                &app,
                Request::builder()
                    .method("POST")
                    .uri("/api/users")
                    .header("content-type", "application/json")
                    .header("authorization", auth.clone())
                    .body(Body::from(format!(
                        r#"{{"username":"{name}","nickname":"筛","password":"filt1234","roles":["viewer"],"status":1}}"#
                    )))
                    .unwrap(),
            )
            .await;
            assert_eq!(created.0, StatusCode::OK, "新建 {name} 应成功");
            // POST /users 只回空信封（id 不在响应里），从仓储取回主键
            let id = state
                .users
                .find_by_username(name)
                .await
                .unwrap()
                .unwrap()
                .id
                .to_string();
            let del = body_json(
                &app,
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/users/{id}"))
                    .header("authorization", auth.clone())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(del.0, StatusCode::OK);
        }
        wait_audit_total(&app, &auth, 2).await;

        // 异步闭包推不出借用参数的生命周期，用普通 async fn
        async fn total_of(app: &axum::Router, auth: &str, uri: &str) -> (StatusCode, Option<u64>) {
            let req = Request::builder()
                .uri(uri)
                .header("authorization", auth)
                .body(Body::empty())
                .unwrap();
            let (status, j) = body_json(app, req).await;
            (status, j["data"]["total"].as_u64())
        }

        // 命中：两条都是 DELETE，total 跟着收窄
        let (status, total) = total_of(&app, &auth, "/api/audit-logs?method=DELETE").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(total, Some(2));
        // 未命中维度：total 必须是过滤后的 0，不能还是全表 2
        assert_eq!(
            total_of(&app, &auth, "/api/audit-logs?method=PUT").await.1,
            Some(0)
        );
        // 大小写不敏感（前端传什么大小写都能查到）
        assert_eq!(
            total_of(&app, &auth, "/api/audit-logs?method=delete")
                .await
                .1,
            Some(2)
        );
        // 操作人子串、路径子串
        assert_eq!(
            total_of(&app, &auth, "/api/audit-logs?actor=ADMIN").await.1,
            Some(2)
        );
        assert_eq!(
            total_of(&app, &auth, "/api/audit-logs?actor=nobody")
                .await
                .1,
            Some(0)
        );
        assert_eq!(
            total_of(&app, &auth, "/api/audit-logs?path=/users").await.1,
            Some(2)
        );
        assert_eq!(
            total_of(&app, &auth, "/api/audit-logs?path=/biz-config")
                .await
                .1,
            Some(0),
            "路径过滤不该漏放别的行"
        );
        // 时间范围：过去的时间窗里什么都没有
        assert_eq!(
            total_of(&app, &auth, "/api/audit-logs?from=2020-01-01&to=2020-01-02")
                .await
                .1,
            Some(0)
        );
        // 非法值一律 40000，不能静默返回空表
        let (status, json) = body_json(
            &app,
            list("/api/audit-logs?method=DELET".into(), auth.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["code"], 40000);
        let (status, json) = body_json(
            &app,
            list("/api/audit-logs?from=yesterday".into(), auth.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["code"], 40000);
        let (_, json) = body_json(
            &app,
            list(
                "/api/audit-logs?from=2026-05-06&to=2026-05-01".into(),
                auth.clone(),
            ),
        )
        .await;
        assert_eq!(json["code"], 40000, "起止时间颠倒要报错而不是空表");
    }

    /// opt-in 审计：只有挂了 audit_layer 的接口写审计；非审计接口不记；
    /// 错误响应也记（审计看的是"谁试过什么"，不只是成功）。
    #[tokio::test]
    async fn audit_opt_in_records_only_audited_routes() {
        let (app, state) = app().await;
        let auth = format!("Bearer {}", token_for(&state, "admin").await);
        let get = |uri: &'static str, auth: String| {
            Request::builder()
                .uri(uri)
                .header("authorization", auth)
                .body(Body::empty())
                .unwrap()
        };

        // 基线：空
        wait_audit_total(&app, &auth, 0).await;

        // 命中审计接口：改密（PUT /auth/password）
        let req = Request::builder()
            .method("PUT")
            .uri("/api/auth/password")
            .header("content-type", "application/json")
            .header("authorization", auth.clone())
            .body(Body::from(
                r#"{"old_password":"admin123","password":"newpass123"}"#,
            ))
            .unwrap();
        let (status, _) = body_json(&app, req).await;
        assert_eq!(status, StatusCode::OK);

        // 改密会吊销本人旧 token（docs/AUTH.md §3）：原 token 此刻应当 401
        let (revoked, _) = body_json(&app, get("/api/roles", auth.clone())).await;
        assert_eq!(
            revoked,
            StatusCode::UNAUTHORIZED,
            "本人改密后旧 token 立即失效"
        );
        // 以下断言只关心审计，改用新签发的 token。`iat` 是秒级粒度，与吊销同秒签发的
        // token 一并判失效，故先跨过这一秒
        tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
        let auth = format!("Bearer {}", token_for(&state, "admin").await);

        // 命中非审计接口：GET /roles、GET /auth/me
        let (s2, _) = body_json(&app, get("/api/roles", auth.clone())).await;
        assert_eq!(s2, StatusCode::OK);
        let (s3, _) = body_json(&app, get("/api/auth/me", auth.clone())).await;
        assert_eq!(s3, StatusCode::OK);

        // 只记了改密一条；GET 类不审计
        let j = wait_audit_total(&app, &auth, 1).await;
        let e = &j["data"]["list"][0];
        assert_eq!(e["method"], "PUT");
        // nest("/api") 会剥掉前缀，审计层记录的是路由路径（不含 /api 挂载前缀）
        assert_eq!(e["path"], "/auth/password");
        assert_eq!(e["status"], 200);
        assert_eq!(e["actor_username"], "admin");

        // 错误响应也记：坏 body 打审计接口 → 400，仍落一条
        let bad = Request::builder()
            .method("PUT")
            .uri("/api/auth/password")
            .header("content-type", "application/json")
            .header("authorization", auth.clone())
            .body(Body::from("{oops"))
            .unwrap();
        let (status, _) = body_json(&app, bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let j = wait_audit_total(&app, &auth, 2).await;
        assert_eq!(j["data"]["list"][0]["status"], 400, "倒序：最新在前");
    }

    /// 拼一个 multipart 请求体（axum 的 Multipart 提取器要求真边界，不能只给 bytes）
    fn multipart(boundary: &str, filename: &str, data: &[u8]) -> (Body, String) {
        let mut v = Vec::new();
        v.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        v.extend_from_slice(
            format!("content-disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n")
                .as_bytes(),
        );
        v.extend_from_slice(b"content-type: application/octet-stream\r\n\r\n");
        v.extend_from_slice(data);
        v.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let ct = format!("multipart/form-data; boundary={boundary}");
        (Body::from(v), ct)
    }

    /// 上传全链路：真 PNG 落盘 → 经 /uploads/* 取回（证明没被 SPA 兜底吞）→
    /// 头像接受该路径；伪装成 png 的文本被拒；头像不接受任意字符串
    #[tokio::test]
    async fn upload_then_use_as_avatar() {
        let (app, state) = app().await;
        let auth = format!("Bearer {}", token_for(&state, "admin").await);
        let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];

        let (body, ct) = multipart("b1", "photo.png", &png);
        let req = Request::builder()
            .method("POST")
            .uri("/api/uploads")
            .header("content-type", ct)
            .header("authorization", auth.clone())
            .body(body)
            .unwrap();
        let (status, j) = body_json(&app, req).await;
        assert_eq!(status, StatusCode::OK, "真 PNG 应通过: {j}");
        let url = j["data"]["url"].as_str().unwrap().to_string();
        assert!(
            url.starts_with("/uploads/") && url.ends_with(".png"),
            "{url}"
        );
        assert_eq!(j["data"]["content_type"], "image/png");
        // 文件名由服务端生成，客户端给的 photo.png 不参与
        assert!(!url.contains("photo"), "文件名应随机化: {url}");

        // 取回：命中静态服务（不是 SPA 兜底的 index.html），且给一年缓存
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(&url).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(axum::http::header::CACHE_CONTROL)
                .unwrap(),
            "public, max-age=31536000, immutable"
        );
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        assert_eq!(&bytes[..], &png[..], "取回内容必须与上传一致");

        // 头像接受上传件路径
        let put = |avatar: &str| {
            let body = format!(r#"{{"nickname":"超级管理员","avatar":"{avatar}"}}"#);
            Request::builder()
                .method("PUT")
                .uri("/api/auth/profile")
                .header("content-type", "application/json")
                .header("authorization", auth.clone())
                .body(Body::from(body))
                .unwrap()
        };
        let (status, j) = body_json(&app, put(&url)).await;
        assert_eq!(status, StatusCode::OK, "上传件应可作头像: {j}");

        // 伪造形状（非 UUID 名）拒绝
        let (status, _) = body_json(&app, put("/uploads/me.png")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "头像只认服务端生成的形状");

        // 后缀叫 png 的文本拒绝
        let (body, ct) = multipart("b2", "x.png", b"<svg onload=alert(1)>");
        let req = Request::builder()
            .method("POST")
            .uri("/api/uploads")
            .header("content-type", ct)
            .header("authorization", auth)
            .body(body)
            .unwrap();
        let (status, _) = body_json(&app, req).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "按字节判类型，不信后缀");

        // 清理测试落盘文件
        let name = url.rsplit('/').next().unwrap();
        let _ = std::fs::remove_file(std::path::Path::new(&state.config.upload_dir).join(name));
    }

    /// 一年 immutable 只能给内容不可变的上传件：`.layer()` 作用到它之前注册的全部
    /// 路由，`/api/*` 要是也带上，换人登录后浏览器会拿上一个身份的 `/api/auth/me`
    /// （HTTP 缓存键不含 Authorization）
    #[tokio::test]
    async fn api_responses_are_not_immutable_cached() {
        let (app, _) = app().await;
        for uri in ["/api/site", "/api/health", "/api/ready"] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "{uri}");
            let cc = resp
                .headers()
                .get(axum::http::header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            assert!(
                !cc.contains("immutable"),
                "{uri} 是实时数据，不该带 immutable: {cc}"
            );
        }
    }

    /// 上游自带的 X-Request-Id 是外部输入（原样回显给前端、进这条请求的每条日志）：
    /// 过长或字符集外的直接换成服务端 UUID，而不是截断——截断会让两个上游 id 撞成一个
    #[tokio::test]
    async fn oversized_upstream_request_id_is_replaced() {
        let (app, _) = app().await;
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/site")
                    .header("x-request-id", "L".repeat(5000))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let rid = resp
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert!(
            rid.len() <= 64,
            "过长的上游 id 应被换掉，实际长度 {}",
            rid.len()
        );
        uuid::Uuid::parse_str(&rid)
            .unwrap_or_else(|e| panic!("应是新生成的 UUID，实际 {rid:?}（{e}）"));
    }

    /// X-Request-Id 贯穿：没带就生成 UUID 并回写响应头；上游带了就原样复用（网关串联）
    #[tokio::test]
    async fn request_id_generated_and_propagated() {
        let (app, _) = app().await;
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/site")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let rid = resp
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        uuid::Uuid::parse_str(&rid).unwrap_or_else(|e| panic!("应生成 UUID，实际 {rid:?}（{e}）"));

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/site")
                    .header("x-request-id", "gw-trace-1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.headers().get("x-request-id").unwrap(),
            "gw-trace-1",
            "上游 id 必须原样回显，否则跨服务链路断在这里"
        );
    }

    fn bearer(t: &str) -> String {
        format!("Bearer {t}")
    }

    #[tokio::test]
    async fn disable_revokes_old_token_on_every_endpoint() {
        let (app, state) = app().await;
        let viewer = state
            .users
            .find_by_username("viewer")
            .await
            .unwrap()
            .expect("种子账号存在");
        let viewer_token = token_for(&state, "viewer").await;
        let admin_token = token_for(&state, "admin").await;

        // 管理员停用 viewer
        let disable = Request::builder()
            .method("PUT")
            .uri(format!("/api/users/{}", viewer.id))
            .header("content-type", "application/json")
            .header("authorization", bearer(&admin_token))
            .body(Body::from(format!(
                r#"{{"nickname":"{}","roles":["viewer"],"status":0}}"#,
                viewer.nickname
            )))
            .unwrap();
        let (status, _) = body_json(&app, disable).await;
        assert_eq!(status, StatusCode::OK);

        // 旧 token 打任意接口都 401：生效点不再只有 /auth/me
        let dead = Request::builder()
            .uri("/api/auth/policy")
            .header("authorization", bearer(&viewer_token))
            .body(Body::empty())
            .unwrap();
        let (status, json) = body_json(&app, dead).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json["code"], 40100);

        // 未被吊销的用户不受影响
        let ok = Request::builder()
            .uri("/api/auth/policy")
            .header("authorization", bearer(&admin_token))
            .body(Body::empty())
            .unwrap();
        let (status, _) = body_json(&app, ok).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn password_reset_revokes_old_token_but_spares_new_login() {
        let (app, state) = app().await;
        let viewer = state
            .users
            .find_by_username("viewer")
            .await
            .unwrap()
            .expect("种子账号存在");
        let old_token = token_for(&state, "viewer").await;
        let admin_token = token_for(&state, "admin").await;

        let reset = Request::builder()
            .method("PUT")
            .uri(format!("/api/users/{}/password", viewer.id))
            .header("content-type", "application/json")
            .header("authorization", bearer(&admin_token))
            .body(Body::from(r#"{"password":"newpass123"}"#))
            .unwrap();
        let (status, _) = body_json(&app, reset).await;
        assert_eq!(status, StatusCode::OK);

        let dead = Request::builder()
            .uri("/api/auth/policy")
            .header("authorization", bearer(&old_token))
            .body(Body::empty())
            .unwrap();
        let (status, json) = body_json(&app, dead).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json["code"], 40100);

        // iat 是秒级粒度：跨过这一秒后，用新密码登录拿到的 token 必须可用
        tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
        let login = Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            // oneshot 不走 make_service，限流要的 ConnectInfo 手动塞扩展位
            .extension(axum::extract::connect_info::ConnectInfo(
                "127.0.0.1:54321".parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::from(
                r#"{"username":"viewer","password":"newpass123"}"#,
            ))
            .unwrap();
        let (status, json) = body_json(&app, login).await;
        assert_eq!(status, StatusCode::OK);
        let fresh = json["data"]["token"].as_str().unwrap().to_string();
        let alive = Request::builder()
            .uri("/api/auth/policy")
            .header("authorization", bearer(&fresh))
            .body(Body::empty())
            .unwrap();
        let (status, _) = body_json(&app, alive).await;
        assert_eq!(status, StatusCode::OK, "吊销只杀旧 token，不牵连新登录");
    }

    /// 把 `rtemp_server::access` 的事件字段收进 Vec，供断言（只在本测试的 dispatcher 里）
    #[derive(Clone)]
    struct CaptureLayer(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for CaptureLayer {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _cx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if !event
                .metadata()
                .target()
                .starts_with(crate::logging::ACCESS_TARGET)
            {
                return;
            }
            #[derive(Default)]
            struct Fields(String);
            impl tracing::field::Visit for Fields {
                fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                    self.0.push_str(&format!("{}={:?} ", f.name(), v));
                }
                fn record_str(&mut self, f: &tracing::field::Field, v: &str) {
                    self.0.push_str(&format!("{}={} ", f.name(), v));
                }
            }
            let mut f = Fields::default();
            event.record(&mut f);
            self.0.lock().unwrap().push(f.0);
        }
    }

    /// access log 的两条口径钉住：path 必须是**路由模板**（真实 id 会让日志基数爆炸、
    /// 也没法按 path 聚合），探针接口不记。`MatchedPath` 没有公开构造函数，
    /// 只能在真路由上验——这也是"层必须挂在顶层 Router 才拿得到模板"的回归钉子。
    #[tokio::test]
    async fn access_log_uses_route_template_and_skips_probes() {
        let (app, state) = app().await;
        let cap = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        use tracing_subscriber::layer::SubscriberExt as _;
        let dispatcher = tracing::Dispatch::new(
            tracing_subscriber::registry::Registry::default().with(CaptureLayer(cap.clone())),
        );
        // current_thread 运行时 + thread-local dispatcher：await 前后都在这一个线程上
        let _guard = tracing::dispatcher::set_default(&dispatcher);

        let auth = bearer(&token_for(&state, "admin").await);
        let del = Request::builder()
            .method("DELETE")
            // 不是合法 uuid：路由照样匹配（400 也是这条路由打的），模板应当是 /users/{id}
            .uri("/api/users/not-a-uuid")
            .header("authorization", auth)
            .body(Body::empty())
            .unwrap();
        let (status, _) = body_json(&app, del).await;
        assert!(status.is_client_error(), "预期 4xx，实际 {status}");

        // 探针：记进 access log 只会把真请求淹掉
        let probe = app
            .clone()
            .oneshot(Request::get("/api/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(probe.status(), StatusCode::OK);

        let lines = cap.lock().unwrap();
        assert_eq!(
            lines.len(),
            1,
            "只该有那条 DELETE（探针不记），实际 {lines:?}"
        );
        let line = &lines[0];
        assert!(
            line.contains("path=/api/users/{id}"),
            "path 必须是路由模板：{line}"
        );
        assert!(line.contains("method=DELETE"), "缺 method：{line}");
        assert!(line.contains("status=4"), "缺 status：{line}");
        // rid 必须真取到了（SetRequestId 在我们外层写的请求头），否则这行串不回业务日志
        assert!(
            line.contains("rid=") && !line.contains("rid=-"),
            "rid 缺失，串不起同一条请求的其它日志：{line}"
        );
        assert!(line.contains("bytes="), "缺 bytes：{line}");
    }
}
/// 文档与路由表的漂移检测：`docs/API.md` 是手写契约，改接口时最容易忘记同步它。
/// 两边各解析一遍再双向比对——文档写了但路由没有 = 前端照着 404；
/// 路由有但文档没有 = 别人永远不知道有这个接口。
#[cfg(test)]
mod contract_tests {
    use std::collections::BTreeSet;

    const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

    /// 参数段名不参与比较：`{id}` 与 `{uid}` 是同一个位置
    fn normalize(method: &str, path: &str) -> String {
        let p: String = path
            .split('/')
            .map(|seg| {
                if seg.starts_with('{') && seg.ends_with('}') {
                    "{}"
                } else {
                    seg
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        // 路由表里公开接口写全路径（/api/health），鉴权接口写相对路径（/auth/me，
        // 由 .nest("/api") 挂载）；统一到 /api/... 再比
        let full = if p == "/api" || p.starts_with("/api/") {
            p
        } else {
            format!("/api{p}")
        };
        format!("{method} {full}")
    }

    /// 文档侧：`#### GET /api/xxx` 形式的接口标题
    fn doc_endpoints(md: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for line in md.lines() {
            let Some(rest) = line.strip_prefix("#### ") else {
                continue;
            };
            let mut it = rest.split_whitespace();
            let (Some(m), Some(p)) = (it.next(), it.next()) else {
                continue;
            };
            if !METHODS.contains(&m) || !p.starts_with("/api") {
                continue;
            }
            out.insert(normalize(m, p));
        }
        out
    }

    /// 路由侧：扫 `.route("路径", get(a).post(b)…)`，括号配平取整段，段内出现哪个
    /// 方法构造器就算哪个接口（`axum::routing::put(` 也算 put）
    fn route_endpoints(src: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let bytes = src.as_bytes();
        let mut from = 0usize;
        while let Some(rel) = src[from..].find(".route(") {
            let start = from + rel + ".route(".len();
            let mut depth = 1usize;
            let mut end = start;
            while end < bytes.len() {
                match bytes[end] {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                end += 1;
            }
            let seg = &src[start..end.min(src.len())];
            if let Some(path) = seg.split('"').nth(1)
                && path.starts_with('/')
            {
                for m in METHODS {
                    if seg.contains(&format!("{}(", m.to_lowercase())) {
                        out.insert(normalize(m, path));
                    }
                }
            }
            from = end;
        }
        out
    }

    #[test]
    fn api_doc_and_route_table_agree() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/API.md");
        let md = std::fs::read_to_string(root).expect("读不到 docs/API.md");
        // 扫 src/api/ 下**所有** .rs，不是只扫 mod.rs：路由挪进子模块、或另开一个 Router
        // 再 merge 进来，也要照样被数到。只扫一个文件的后果是"两边都解析不出"，
        // 双向 diff 为空、测试照样绿
        let api_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/api");
        let mut src = String::new();
        for entry in std::fs::read_dir(api_dir).expect("读不到 src/api 目录") {
            let path = entry.expect("读目录项失败").path();
            if path.extension().is_some_and(|e| e == "rs") {
                src.push_str(&std::fs::read_to_string(&path).expect("读源文件失败"));
            }
        }

        let doc = doc_endpoints(&md);
        let routes = route_endpoints(&src);

        // 解析本身要先可信，否则"两边都解析出 0 条"会假装通过。
        // 这里是精确条数：加接口时把它一起改上去，解析器哪天数不对就立刻响
        const ENDPOINTS: usize = 21;
        assert_eq!(
            doc.len(),
            ENDPOINTS,
            "文档解析出 {} 条接口（期望 {ENDPOINTS}），八成是 `#### METHOD /path` 标题格式变了",
            doc.len()
        );
        assert_eq!(
            routes.len(),
            ENDPOINTS,
            "路由表解析出 {} 条接口（期望 {ENDPOINTS}），八成是 .route 写法变了或新增了接口",
            routes.len()
        );

        let only_doc: Vec<&String> = doc.difference(&routes).collect();
        let only_route: Vec<&String> = routes.difference(&doc).collect();
        assert!(
            only_doc.is_empty(),
            "docs/API.md 写了但路由表里没有（前端照着打会 404）：{only_doc:?}"
        );
        assert!(
            only_route.is_empty(),
            "路由表有但 docs/API.md 没写（别人不知道有这个接口）：{only_route:?}"
        );
    }
}
