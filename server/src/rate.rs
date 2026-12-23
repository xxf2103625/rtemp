//! 登录限流：按 IP 滑动窗口计数（docs/API.md 42900）。
//! 用滑动而不是整分钟对齐的固定窗口：固定窗口在分钟边界会把配额清零，
//! 既能被"59 秒 + 01 分"打出两倍速率，也让任何跨分钟的测试随机翻脸。
//! 未认证接口每次尝试都吃 argon2（~几十 ms CPU + 19MiB），无上限时公开可打。
//! 注意：反代后 `ConnectInfo` 是代理 IP，需要按部署拓扑改取 X-Forwarded-For。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;

const WINDOW_SECS: i64 = 60;
const MAX_ATTEMPTS: u32 = 10;

#[derive(Default)]
pub struct LoginLimiter {
    /// ip -> 最近若干次尝试的秒级时间戳（长度上限 `MAX_ATTEMPTS`，窗口外的先丢掉）
    attempts: Mutex<HashMap<IpAddr, std::collections::VecDeque<i64>>>,
}

impl LoginLimiter {
    /// 记一次尝试；最近 60 秒内已满 10 次则返回 false（调用方转 42900）
    pub fn allow(&self, ip: IpAddr, now: i64) -> bool {
        let mut w = self.attempts.lock().unwrap();
        // 粗清理：条目过多时丢掉"最后一次尝试也在 60 秒之外"的 IP，防无界增长
        if w.len() > 10_000 {
            w.retain(|_, q| q.back().is_some_and(|t| now - t < WINDOW_SECS));
        }
        let q = w.entry(ip).or_default();
        while q.front().is_some_and(|t| now - t >= WINDOW_SECS) {
            q.pop_front();
        }
        if q.len() >= MAX_ATTEMPTS as usize {
            return false;
        }
        q.push_back(now);
        true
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
        assert!(
            l.allow(ip(1), t + WINDOW_SECS),
            "满 60 秒后最早那次滑出窗口"
        );
    }

    /// 固定窗口在这里会清零重来，正好被"跨边界打两倍"绕过
    #[test]
    fn attempts_straddling_the_minute_still_count() {
        let l = LoginLimiter::default();
        let t = 1_000_000; // 距下一个整分钟还有 20 秒
        for _ in 0..5 {
            assert!(l.allow(ip(1), t));
        }
        for _ in 0..5 {
            assert!(l.allow(ip(1), t + 40), "跨过整分钟");
        }
        assert!(!l.allow(ip(1), t + 40), "60 秒内累计 10 次就该限流");
        assert!(l.allow(ip(1), t + 100), "最早那批滑出窗口后恢复");
    }
}
