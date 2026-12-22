//! 登录限流：按 IP 固定窗口计数（docs/API.md 42900）。
//! 未认证接口每次尝试都吃 argon2（~几十 ms CPU + 19MiB），无上限时公开可打。
//! 注意：反代后 `ConnectInfo` 是代理 IP，需要按部署拓扑改取 X-Forwarded-For。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;

const WINDOW_SECS: i64 = 60;
const MAX_ATTEMPTS: u32 = 10;

#[derive(Default)]
pub struct LoginLimiter {
    /// ip -> (窗口号, 已用次数)
    windows: Mutex<HashMap<IpAddr, (i64, u32)>>,
}

impl LoginLimiter {
    /// 记一次尝试；超窗返回 false（调用方转 42900）
    pub fn allow(&self, ip: IpAddr, now: i64) -> bool {
        let mut w = self.windows.lock().unwrap();
        let window = now.div_euclid(WINDOW_SECS);
        // 粗清理：条目过多时丢弃两个窗口之前的记录，防无界增长
        if w.len() > 10_000 {
            w.retain(|_, (win, _)| window - *win < 2);
        }
        let e = w.entry(ip).or_insert((window, 0));
        if e.0 != window {
            *e = (window, 0);
        }
        e.1 += 1;
        e.1 <= MAX_ATTEMPTS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn ip(n: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(127, 0, 0, n))
    }

    #[test]
    fn ten_per_minute_then_429() {
        let l = LoginLimiter::default();
        let t = 1_000_000; // 对齐任意秒
        for _ in 0..10 {
            assert!(l.allow(ip(1), t));
        }
        assert!(!l.allow(ip(1), t), "第 11 次必须拒绝");
        assert!(l.allow(ip(2), t), "限流按 IP 隔离");
        assert!(l.allow(ip(1), t + WINDOW_SECS), "下一窗口重置");
    }
}
