//! `/api` 的 access log：一个 API 请求一行（默认开，`runtime.log.access=false` 关掉）。
//!
//! 与审计日志的分工（docs/DB.md §9）：审计是**少量业务动作**（改密/删号/改配置），
//! 落库、带操作人、后台可查；access 是**全量机器可读流水**，只落文件、不进库，
//! 排障时靠 `rid` 与业务日志、审计行串成同一条请求。
//!
//! 两个刻意的设计：
//! - **path 记路由模板**（`/api/users/{id}`）而不是真实路径。真实路径每个用户一个值，
//!   日志基数直接爆炸，也没法按 path 聚合；模板才是能 `group by` 的那一列。
//! - **不记 query string**。里面常有搜索词、分页游标，偶尔还有别人贴错位置的一次性
//!   token；一行日志的价值不该拿隐私换。
//!
//! 量级：一条约 130 B，100 rps ≈ 1.9 GB/天，所以轮转/保留沿用主日志的
//! `file_rotate` / `file_keep_days`，高流量部署可以直接关掉（docs/USAGE.md §3.2、§6）。
//!
//! `ip` 取 `ClientIp`（反代后是 XFF 里的真客户端，见 src/client_ip.rs），不是 TCP 对端。
use std::time::Instant;

use axum::body::HttpBody as _;
use axum::extract::MatchedPath;
use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;

/// 探针路径不记：LB 每几秒打一次，全记下来只会把真请求淹掉，而它们几乎从不看。
/// `/api/site` 要记——它是页面加载打的第一发，排"站点名不对"时有用。
const SKIP_PATHS: &[&str] = &["/api/health", "/api/ready"];

/// 这条请求要不要记：只记 `/api/*`，探针除外。
///
/// 静态资源与 `/uploads` 不记：它们占了页面加载时绝大多数的请求数，而排障要看的是
/// 接口；产物又有 immutable 缓存，重复加载根本不打到服务端。
fn should_log(path: &str) -> bool {
    path.starts_with("/api/") && !SKIP_PATHS.contains(&path)
}

/// 日志里的 path：优先路由模板，没匹配上路由（未知接口、404）时退回真实路径。
///
/// `MatchedPath` 由 axum 在路由匹配后写进 request extensions，本层用 `.layer()` 挂在
/// 顶层 Router 上（不是挂在 `nest` 出来的子 Router 上），所以拿得到、且拿到的是含
/// `/api` 前缀的完整模板（axum#1462 之后嵌套路由也给全路径）。
fn log_path(req: &Request) -> String {
    req.extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| req.uri().path().to_string())
}

fn client_ip(req: &Request) -> String {
    // 由 client_ip::layer 解析好（反代信任表 + XFF）；拿不到对端就记 "-"
    req.extensions()
        .get::<crate::client_ip::ClientIp>()
        .and_then(|c| c.0)
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "-".to_string())
}

pub(crate) async fn layer(req: Request, next: Next) -> Response {
    if !should_log(req.uri().path()) {
        return next.run(req).await;
    }
    // rid 取**请求头**那份：`SetRequestIdLayer` 在外层把 id 同时写进请求头与扩展位，
    // 而响应头是更外层的 `Propagate` 在我们返回之后才加的，此刻还读不到。
    // 值就是用户在响应/前端提示里看到的那个 id，拿它能把 access 行与业务日志、
    // 审计行串成同一条请求。上游（nginx/网关）带进来的 id 已由 normalize_request_id 收敛过。
    let rid = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-")
        .to_string();
    let method = req.method().clone();
    let path = log_path(&req);
    let ip = client_ip(&req);
    let start = Instant::now();
    let res = next.run(req).await;
    // 响应字节数取 body 的 size_hint（Content-Length 是 hyper 在更外层才补的，这里读不到）；
    // 流式响应没有精确值，记 "-"。这列是给"哪个接口被打爆了"看的，不是流量计费
    let bytes = res
        .body()
        .size_hint()
        .exact()
        .map(|n| n.to_string())
        .unwrap_or_else(|| "-".to_string());
    tracing::info!(
        target: crate::logging::ACCESS_TARGET,
        method = %method,
        path = %path,
        status = res.status().as_u16(),
        latency_ms = start.elapsed().as_millis() as u64,
        rid = %rid,
        ip = %ip,
        bytes = %bytes,
        "access"
    );
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Method;

    #[test]
    fn client_ip_degrades_to_dash_without_connect_info() {
        // oneshot 测试与不走 make_service 的路径都拿不到 ConnectInfo，必须记 "-" 而不是 panic
        let req = Request::builder()
            .method(Method::GET)
            .uri("http://x/api/site")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(client_ip(&req), "-");
    }

    #[test]
    fn only_api_requests_are_logged_and_probes_are_skipped() {
        assert!(should_log("/api/users"));
        assert!(should_log("/api/dashboard/trend"));
        assert!(should_log("/api/site"));
        assert!(!should_log("/api/health"), "探针不该进 access log");
        assert!(!should_log("/api/ready"), "探针不该进 access log");
        assert!(!should_log("/uploads/a01.svg"), "静态资源不记");
        assert!(!should_log("/"), "SPA 页面本身不记");
        // 前缀判断不能把 /apifoo 也算进来
        assert!(!should_log("/apifoo"));
    }

    /// `MatchedPath` 没有公开构造函数（字段是 `pub(crate)`），所以"取到模板"这一半
    /// 只能在真路由上验（`api::mod::http_tests::access_log_uses_route_template_and_skips_probes`），
    /// 这里只钉没匹配上时的退回行为。
    #[test]
    fn path_falls_back_to_the_real_path_without_a_template() {
        let req = Request::builder()
            .method(Method::GET)
            .uri("http://x/api/nope")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(log_path(&req), "/api/nope");
    }
}
