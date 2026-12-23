//! 客户端 IP：反代后面 `ConnectInfo` 是**代理**的地址，直接拿它记日志、限流、记审计，
//! 等于"全站共用一个 IP"——某个人输错密码会把别人一起锁住，审计里也看不到真凶。
//!
//! 规则只有一条：**只有对端本身在信任表里，才去读它写来的 `X-Forwarded-For`**。
//! 对端不可信时那个头是客户端自己写的，爱写谁写谁。
//!
//! 信任表 = `runtime.trusted_proxies`（IP 或 CIDR），默认空表 = 不信任任何代理，
//! 行为与"没这功能"完全一致。反代部署漏配是配置事故，不该由代码替它猜。
//!
//! 取哪一项：XFF 是沿途每一跳**追加**的列表，最左那项由客户端自己声明（可伪造），
//! 可信的是"从右往左第一个不在信任表里的地址"。整条链都可信（内网多层代理）时取最左。

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use axum::extract::connect_info::ConnectInfo;
use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;
use ipnet::IpNet;

use crate::state::AppState;

/// 可信代理列表（`runtime.trusted_proxies`）。启动期解析，非法值直接拒绝启动
#[derive(Debug, Clone, Default)]
pub struct TrustedProxies(Vec<IpNet>);

impl TrustedProxies {
    /// `"10.0.0.0/8"`、`"::1"`、`"127.0.0.1"`（等价 `/32`）都合法；空串与空白跳过
    /// ——env 是逗号分隔的，末尾留个逗号很常见
    pub fn parse(items: &[String]) -> Result<Self, String> {
        let mut nets = Vec::with_capacity(items.len());
        for item in items {
            let s = item.trim();
            if s.is_empty() {
                continue;
            }
            // 裸 IP 是运维最常写的形式（"就信这台"），ipnet 只吃 CIDR，这里补上主机段
            let net = if s.contains('/') {
                s.parse::<IpNet>()
                    .map_err(|e| format!("runtime.trusted_proxies 无效: {s}（{e}）"))?
            } else {
                s.parse::<IpAddr>()
                    .map(IpNet::from)
                    .map_err(|e| format!("runtime.trusted_proxies 无效: {s}（{e}）"))?
            };
            nets.push(net);
        }
        Ok(Self(nets))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// IPv4 地址配 IPv6 段时按 v4-mapped 比：双栈机器上 `::ffff:10.0.0.1` 这种写法，
    /// 以及用 `::/0` 表达"全信任"的写法，都得认
    fn contains(&self, ip: IpAddr) -> bool {
        self.0.iter().any(|net| match net {
            // ipnet 的 contains 不跨地址族（v4 地址配 v6 段一律 false），这里显式按
            // v4-mapped 比：`::ffff:0:0/96` 与用 `::/0` 表达"全信任"的写法都得认 v4
            IpNet::V6(n) => n.contains(&match ip {
                IpAddr::V4(v4) => v4.to_ipv6_mapped(),
                IpAddr::V6(v6) => v6,
            }),
            IpNet::V4(n) => matches!(ip, IpAddr::V4(v4) if n.contains(&v4)),
        })
    }
}

/// 解析好的客户端地址，由 [`layer`] 放进扩展位。
/// `None` = 连对端都不知道（手搓 oneshot 请求、不走 make_service 的路径）
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub Option<IpAddr>);

/// 取不到对端时给限流/锁定用的 key：所有"看不见对端"的请求共用一个桶。
/// 宁可互相牵连，也不要因为拿不到 IP 就完全不限流。
/// 真部署里 `into_make_service_with_connect_info` 一定给得出对端
const UNKNOWN_PEER: IpAddr = IpAddr::V6(Ipv6Addr::UNSPECIFIED);

impl ClientIp {
    /// 限流与口令锁定共用的 key：两者必须按同一个地址记账，否则换一头就能绕开另一头
    pub fn key(&self) -> IpAddr {
        self.0.unwrap_or(UNKNOWN_PEER)
    }
}

const XFF: &str = "x-forwarded-for";
const X_REAL_IP: &str = "x-real-ip";

/// 对端 + 请求头 → 客户端 IP（取值规则见模块注释）
pub fn resolve(
    trusted: &TrustedProxies,
    peer: Option<IpAddr>,
    headers: &HeaderMap,
) -> Option<IpAddr> {
    let peer = peer?;
    // 对端本身不可信（含"信任表为空"）：XFF 是客户端自己写的，整条忽略
    if trusted.is_empty() || !trusted.contains(peer) {
        return Some(peer);
    }
    // 同名头允许出现多次（沿途代理各自追加），按出现顺序接成一条链
    let mut chain: Vec<IpAddr> = Vec::new();
    for value in headers.get_all(XFF).iter().filter_map(|v| v.to_str().ok()) {
        for part in value.split(',') {
            // 认不出的项跳过而不是整条作废：`client, unknown` 里前半段仍是真客户端
            if let Ok(parsed) = part.trim().parse::<IpAddr>() {
                chain.push(parsed);
            }
        }
    }
    if chain.is_empty() {
        // nginx 常见写法：X-Real-IP 由代理写死，比 XFF 难伪造，作为降级
        let real = headers
            .get(X_REAL_IP)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<IpAddr>().ok());
        return real.or(Some(peer));
    }
    Some(
        chain
            .iter()
            .rev()
            .find(|candidate| !trusted.contains(**candidate))
            .copied()
            // 整条链都在信任表里（内网多层代理）：能拿到的最左一项就是已知上限
            .unwrap_or(chain[0]),
    )
}

/// 每个请求解析一次，结果放进扩展位；下游（access log、审计、登录限流与口令锁定）
/// 一律读 [`ClientIp`]，不再各自去碰 `ConnectInfo`——多一处自己解析就多一处"忘了改"
pub async fn layer(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let ip = resolve(&state.config.trusted_proxies, peer, req.headers());
    req.extensions_mut().insert(ClientIp(ip));
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 代理自身的地址（在下面的信任表里）
    const PROXY: &str = "10.0.0.9";

    fn tp(items: &[&str]) -> TrustedProxies {
        TrustedProxies::parse(&items.iter().map(|s| s.to_string()).collect::<Vec<_>>())
            .expect("测试里的信任表必须合法")
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().expect("测试里的 IP 必须合法")
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(
                k.parse::<axum::http::HeaderName>().unwrap(),
                v.parse::<axum::http::HeaderValue>().unwrap(),
            );
        }
        h
    }

    #[test]
    fn empty_trust_list_ignores_xff_entirely() {
        // 没配信任表 = 与没这功能完全一致，头里写谁都无视
        let h = headers(&[("x-forwarded-for", "203.0.113.9")]);
        assert_eq!(resolve(&tp(&[]), Some(ip(PROXY)), &h), Some(ip(PROXY)));
    }

    #[test]
    fn untrusted_peer_cannot_inject_itself_a_client() {
        // 客户端直连时伪造 XFF，想冒充别人 / 想绕开按 IP 记的限流
        let t = tp(&["10.0.0.0/8"]);
        let h = headers(&[("x-forwarded-for", "8.8.8.8")]);
        assert_eq!(
            resolve(&t, Some(ip("198.51.100.7")), &h),
            Some(ip("198.51.100.7")),
            "对端不可信，头里写什么都不算"
        );
    }

    /// 只能信"代理写进去的那一段"：最左那项是客户端自己声明的
    #[test]
    fn takes_rightmost_untrusted_not_leftmost() {
        let t = tp(&["10.0.0.0/8", "127.0.0.1"]);
        // 浏览器(203.0.113.9) → CDN(198.51.100.7) → 本机 nginx(127.0.0.1)
        let h = headers(&[("x-forwarded-for", "203.0.113.9, 198.51.100.7, 127.0.0.1")]);
        assert_eq!(resolve(&t, Some(ip(PROXY)), &h), Some(ip("198.51.100.7")));
    }

    #[test]
    fn spoofed_left_entry_does_not_win() {
        // 客户端自己写 XFF="1.1.1.1, 2.2.2.2"，真实链路里它只有自己
        let t = tp(&["127.0.0.1"]);
        let h = headers(&[("x-forwarded-for", "1.1.1.1, 2.2.2.2")]);
        assert_eq!(resolve(&t, Some(ip("127.0.0.1")), &h), Some(ip("2.2.2.2")));
    }

    #[test]
    fn all_trusted_chain_falls_back_to_leftmost() {
        let t = tp(&["10.0.0.0/8"]);
        let h = headers(&[("x-forwarded-for", "10.1.1.1, 10.2.2.2")]);
        assert_eq!(resolve(&t, Some(ip(PROXY)), &h), Some(ip("10.1.1.1")));
    }

    #[test]
    fn multiple_xff_headers_join_in_order() {
        // 同名头出现多次（HTTP 允许），必须按出现顺序接起来，不能只看第一个
        let t = tp(&["127.0.0.1"]);
        let h = headers(&[
            ("x-forwarded-for", "203.0.113.9"),
            ("x-forwarded-for", "127.0.0.1"),
        ]);
        assert_eq!(
            resolve(&t, Some(ip("127.0.0.1")), &h),
            Some(ip("203.0.113.9"))
        );
    }

    #[test]
    fn garbage_entries_are_skipped_not_fatal() {
        let t = tp(&["127.0.0.1"]);
        let h = headers(&[("x-forwarded-for", "203.0.113.9, unknown, :")]);
        assert_eq!(
            resolve(&t, Some(ip("127.0.0.1")), &h),
            Some(ip("203.0.113.9"))
        );
    }

    #[test]
    fn missing_xff_falls_back_to_x_real_ip_then_peer() {
        let t = tp(&["127.0.0.1"]);
        let h = headers(&[("x-real-ip", "203.0.113.9")]);
        assert_eq!(
            resolve(&t, Some(ip("127.0.0.1")), &h),
            Some(ip("203.0.113.9")),
            "nginx 常见写法：只发 X-Real-IP"
        );
        assert_eq!(
            resolve(&t, Some(ip("127.0.0.1")), &headers(&[])),
            Some(ip("127.0.0.1")),
            "什么头都没有就用对端"
        );
    }

    #[test]
    fn x_real_ip_ignored_when_peer_untrusted() {
        let t = tp(&["127.0.0.1"]);
        let h = headers(&[("x-real-ip", "8.8.8.8")]);
        assert_eq!(
            resolve(&t, Some(ip("198.51.100.7")), &h),
            Some(ip("198.51.100.7"))
        );
    }

    #[test]
    fn cidr_and_plain_ip_both_match() {
        let t = tp(&["10.0.0.0/8", "127.0.0.1", " ", ""]);
        assert!(t.contains(ip("10.255.255.255")));
        assert!(t.contains(ip("127.0.0.1")), "裸 IP 等价 /32");
        assert!(!t.contains(ip("11.0.0.1")));
        assert!(!t.contains(ip("127.0.0.2")));
    }

    #[test]
    fn v6_trust_covers_v4_mapped() {
        let t = tp(&["::/0"]);
        assert!(t.contains(ip("203.0.113.9")), "::/0 就是全信任，v4 也算");
        let t2 = tp(&["2001:db8::/32"]);
        assert!(t2.contains(ip("2001:db8:dead::1")));
        assert!(!t2.contains(ip("2001:db9::1")));
    }

    #[test]
    fn bad_entry_fails_parse_instead_of_silently_dropping() {
        // 与日志级别同口径：写错就启动失败，不能静默丢掉一条信任项
        let e = TrustedProxies::parse(&["10.0.0.0/8".into(), "10.0.0.300".into()])
            .expect_err("非法条目必须报错");
        assert!(e.contains("10.0.0.300"), "错误里要指出是哪一条: {e}");
    }

    #[test]
    fn no_peer_yields_none_but_still_limits() {
        let h = headers(&[("x-forwarded-for", "203.0.113.9")]);
        assert_eq!(resolve(&tp(&["127.0.0.1"]), None, &h), None);
        // 取不到对端也不能变成"不限流"：所有未知对端共用一个桶
        assert_eq!(ClientIp(None).key(), ClientIp(None).key());
        assert_ne!(
            ClientIp(None).key(),
            ClientIp(Some(ip("203.0.113.9"))).key(),
            "未知对端不能和某个真 IP 撞同一个桶"
        );
    }
}
