//! 登录的两道闸：`LoginLimiter` 按 IP 滑动窗口限**频率**，`LoginLockout` 按 IP + 用户名
//! 记**口令失败**并在攒够后锁一段时间（docs/API.md 42900）。
//! 都在内存里，进程重启即清零——它们是"把在线爆破变贵"，不是配额账本，
//! 值不值得落库看的是重启频率，当前部署重启不频繁，不值得。
//! 频率闸用滑动而不是整分钟对齐的固定窗口：固定窗口在分钟边界会把配额清零，
//! 既能被"59 秒 + 01 分"打出两倍速率，也让任何跨分钟的测试随机翻脸。
//! 未认证接口每次尝试都吃 argon2（~几十 ms CPU + 19MiB），无上限时公开可打。
//! 注意：两处都按 `ClientIp` 记账——反代后面那是 XFF 里的真客户端，不是代理地址
//! （信任表与取值规则见 src/client_ip.rs）。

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

/// 口令失败锁定阈值与冷静期：15 分钟内同一维度失败 5 次 → 锁 15 分钟
const MAX_FAILURES: u32 = 5;
const FAILURE_WINDOW_SECS: i64 = 15 * 60;
const LOCK_SECS: i64 = 15 * 60;
/// 单张表最多记多少个 key；超了顺手丢掉已过期的（防无界增长）
const MAX_TRACKED: usize = 10_000;

/// 口令失败锁定：按 **IP** 与**用户名**两个维度各记一笔，任一维度在
/// `FAILURE_WINDOW_SECS` 内攒够 `MAX_FAILURES` 次就把那个维度锁进冷静期。
///
/// 两个维度缺一不可：只按 IP，分布式撞库（每个 IP 试三次）永远攒不满阈值；
/// 只按用户名，攻击者从不同 IP 打同一个账号，谁都不超限。反过来两个都记之后，
/// "一个 IP 换一堆用户名"和"一个用户名换一堆 IP"都收敛得起来。
///
/// 锁定期内**仍然照常验密**（`api/auth.rs::login`）：密码对就放行并清零两边。
/// 如果锁定期连正确密码也拒，攻击者一直输错密码就能把管理员关在自己门外——
/// 拒绝服务由防守方承担，这不做。代价是冷静期内的错误尝试仍要付一次 argon2，
/// 那部分 CPU 由上面的 `LoginLimiter`（10 次/分钟/IP）兜住。
#[derive(Default)]
pub struct LoginLockout {
    by_ip: Mutex<HashMap<IpAddr, FailWindow>>,
    /// key 就是用户名本身：库里 `username text unique` 大小写敏感，`Admin` 既不是
    /// `admin` 的别名，也就躲不开这个桶
    by_user: Mutex<HashMap<String, FailWindow>>,
}

/// 一个 key 的失败窗口
#[derive(Default, Clone, Copy)]
struct FailWindow {
    /// 本轮计数起点；从**第一次失败**起算，超过窗口还没再失败就重新起算——
    /// 否则一个月里手抖输错四次的人会被第五次锁在门外
    first: i64,
    count: u32,
    /// 冷静期终点（epoch 秒），0 = 没锁
    locked_until: i64,
}

impl FailWindow {
    /// 还"活着" = 仍在冷静期，或失败窗口没走完（同时决定 prune 与是否重新起算）
    fn active(&self, now: i64) -> bool {
        self.locked_until > now || now - self.first < FAILURE_WINDOW_SECS
    }
}

impl LoginLockout {
    /// 记一次**失败**。返回 `Some(剩余秒数)` = 这次之后（或本来就在）冷静期内，
    /// 调用方转 42900；`None` = 还没到阈值，按普通口令错误回 40000。
    pub fn record_failure(&self, ip: IpAddr, username: &str, now: i64) -> Option<i64> {
        // 两个维度取更久的那个：告诉用户"多久之后能再试"必须是两边都解锁的时间
        Self::bump(&self.by_ip, ip, now).max(Self::bump(&self.by_user, username.to_string(), now))
    }

    /// 登录成功：两边一起清掉，否则之前几次手抖会一直压着这个用户
    pub fn record_success(&self, ip: IpAddr, username: &str) {
        self.by_ip.lock().unwrap().remove(&ip);
        self.by_user.lock().unwrap().remove(username);
    }

    fn bump<K>(map: &Mutex<HashMap<K, FailWindow>>, key: K, now: i64) -> Option<i64>
    where
        K: std::hash::Hash + Eq + Clone,
    {
        let mut w = map.lock().unwrap();
        if w.len() > MAX_TRACKED {
            w.retain(|_, f| f.active(now));
        }
        let f = w.entry(key).or_default();
        if f.locked_until > now {
            // 冷静期内既不累加也不把终点往后推：一直输错也得在 LOCK_SECS 之后自己出去，
            // 否则"永远在锁"变成对守法用户的惩罚（他每次重试都撞在锁上）
            return Some(f.locked_until - now);
        }
        if !f.active(now) {
            *f = FailWindow {
                first: now,
                count: 0,
                locked_until: 0,
            };
        }
        f.count += 1;
        if f.count >= MAX_FAILURES {
            f.locked_until = now + LOCK_SECS;
            return Some(LOCK_SECS);
        }
        None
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

    /// 第 5 次失败锁上，返回整段冷静期；成功登录清零后重新起算
    #[test]
    fn five_failures_lock_then_success_clears() {
        let l = LoginLockout::default();
        let t = 1_000_000;
        for i in 1..5 {
            assert_eq!(
                l.record_failure(ip(1), "admin", t + i),
                None,
                "第 {i} 次还没到阈值"
            );
        }
        assert_eq!(
            l.record_failure(ip(1), "admin", t + 5),
            Some(LOCK_SECS),
            "第 5 次必须锁上"
        );
        assert_eq!(
            l.record_failure(ip(1), "admin", t + 6),
            Some(LOCK_SECS - 1),
            "冷静期内剩余时间递减"
        );
        l.record_success(ip(1), "admin");
        assert_eq!(
            l.record_failure(ip(1), "admin", t + 7),
            None,
            "成功登录必须把两边都清零"
        );
    }

    /// 分布式撞库：同一个用户名从 5 个不同 IP 各打一次，靠**用户名**维度收敛
    #[test]
    fn same_username_locks_across_ips() {
        let l = LoginLockout::default();
        let t = 1_000_000;
        for n in 1..5 {
            assert_eq!(l.record_failure(ip(n), "admin", t), None);
        }
        assert_eq!(
            l.record_failure(ip(5), "admin", t),
            Some(LOCK_SECS),
            "每个 IP 只打一次也必须攒够（只按 IP 就漏了这种）"
        );
        // 换一个用户名，用户名维度的锁不牵连它，但 IP 5 自己已经攒了 1 次
        assert_eq!(l.record_failure(ip(5), "ops", t), None);
    }

    /// 反向：同一个 IP 换 5 个用户名（用户名维度谁都不超限），靠 **IP** 维度收敛
    #[test]
    fn same_ip_locks_across_usernames() {
        let l = LoginLockout::default();
        let t = 1_000_000;
        for n in 1..5 {
            assert_eq!(l.record_failure(ip(7), &format!("u{n}"), t), None);
        }
        assert_eq!(
            l.record_failure(ip(7), "u5", t),
            Some(LOCK_SECS),
            "同一个 IP 换用户名也必须攒够"
        );
        // 别的 IP 用同一个用户名：只带自己那 1 次，不受这个 IP 的锁牵连
        assert_eq!(l.record_failure(ip(8), "u5", t), None);
    }

    /// 失败窗口从第一次失败起算；窗口走完就重新起算，不是"一辈子攒 5 次"
    #[test]
    fn stale_failures_do_not_accumulate_forever() {
        let l = LoginLockout::default();
        let t = 1_000_000;
        for i in 0..4 {
            assert_eq!(l.record_failure(ip(1), "admin", t + i), None);
        }
        assert_eq!(
            l.record_failure(ip(1), "admin", t + FAILURE_WINDOW_SECS),
            None,
            "窗口走完后重新起算，不能把一个月前的手抖算进来"
        );
        for i in 1..4 {
            assert_eq!(
                l.record_failure(ip(1), "admin", t + FAILURE_WINDOW_SECS + i),
                None,
                "新窗口内才第 {} 次",
                i + 1
            );
        }
        assert_eq!(
            l.record_failure(ip(1), "admin", t + FAILURE_WINDOW_SECS + 4),
            Some(LOCK_SECS),
            "新窗口内攒满 5 次照样锁"
        );
    }

    /// 冷静期会自己结束，且不会因为"锁定期内还在试"被往后推
    #[test]
    fn lock_expires_and_does_not_extend() {
        let l = LoginLockout::default();
        let t = 1_000_000;
        for _ in 0..5 {
            // 同一秒打满 5 次，locked_until 就是 t + LOCK_SECS，下面的断言才是整数
            l.record_failure(ip(1), "admin", t);
        }
        // 锁定期内反复试，剩余时间只该往下走
        assert_eq!(
            l.record_failure(ip(1), "admin", t + 300),
            Some(LOCK_SECS - 300)
        );
        assert_eq!(
            l.record_failure(ip(1), "admin", t + LOCK_SECS - 1),
            Some(1),
            "一直输错也不能把冷静期续长"
        );
        assert_eq!(
            l.record_failure(ip(1), "admin", t + LOCK_SECS),
            None,
            "冷静期一过就放行（重新起算）"
        );
    }
}
