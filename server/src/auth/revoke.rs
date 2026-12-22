use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicI64, Ordering};
use uuid::Uuid;

/// Token 吊销黑名单：`user_id -> 吊销时刻（unix 秒）`。
///
/// 判定 `token.iat <= 吊销时刻` 即失效——"吊销时刻及之前签发的 token 全死"。
/// 吊销后重新登录拿到的新 token（`iat` 更大）自动放行，无需清理条目。
///
/// **条目 TTL = JWT 有效期**：最晚受害的是"与吊销同一秒签发"那枚，它在
/// `吊销时刻 + expires_in` 自然过期，此后条目再无判别意义。于是内存上界
/// = 一个 token 生命周期内被吊销过的用户数（每人 ~24B）。
///
/// 回收不需要后台任务：`revoke`（低频管理操作）顺手清一次，请求路径按
/// `sweep_secs` 周期清一次（`sweep_if_due`，CAS 保证同一周期只有一个线程干活）。
/// 因此"被吊销后再没来过请求"的用户条目也会随时间释放，不必等本人再出现。
///
/// 热路径（`is_revoked`）只取读锁、无副作用：判定本身不删条目，删除只发生在
/// 回收里——鉴权是每个请求都走的，不该为回收付写锁成本。
///
/// 已知边界（都是 `iat` 秒级粒度的固有代价，非实现缺陷）：
/// - 与吊销同秒签发的 token 一并判失效（含同秒内的新登录，多跳一次登录页，重登即好）；
/// - 进程内状态：**重启清空**，重启前被吊销的 token 重新可用直到自然过期；
/// - 多副本部署各副本缓存独立（模版按单实例设计，同 `SharedBiz`）。
pub struct Revocations {
    ttl_secs: i64,
    /// 请求路径上的回收周期：TTL/4，上限 1h（条目才 ~24B，回收不必积极）
    sweep_secs: i64,
    next_sweep_at: AtomicI64,
    revoked: RwLock<HashMap<Uuid, i64>>,
}

impl Revocations {
    /// `ttl_secs` 取 JWT 有效期（`config.jwt_expires_secs`）：再久的条目已无 token 可判别。
    pub fn new(ttl_secs: i64) -> Self {
        Self {
            ttl_secs,
            sweep_secs: (ttl_secs / 4).clamp(1, 3_600),
            next_sweep_at: AtomicI64::new(0),
            revoked: RwLock::new(HashMap::new()),
        }
    }

    /// 吊销该用户此刻（含本秒）之前签发的全部 token。
    /// 停用 / 本人改密 / 管理员重置密码 / 角色变更 / 删除时调用。
    pub fn revoke(&self, id: Uuid, now: i64) {
        self.revoked.write().unwrap().insert(id, now);
        self.sweep(now);
    }

    /// token 是否已被吊销。只读、无副作用；顺带按周期触发回收。
    ///
    /// 条目已过 TTL 时这里仍可能返回 true，但那枚 token 的 `exp` 也已到点，
    /// `jwt::verify` 会先一步拒掉，判定结果不影响行为。
    pub fn is_revoked(&self, id: Uuid, issued_at: i64, now: i64) -> bool {
        self.sweep_if_due(now);
        let map = self.revoked.read().unwrap();
        map.get(&id).is_some_and(|at| issued_at <= *at)
    }

    /// 到点才真清：CAS 抢本周期的回收权，并发下只有一个线程执行。
    fn sweep_if_due(&self, now: i64) {
        let due = self.next_sweep_at.load(Ordering::Relaxed);
        if now < due {
            return;
        }
        if self
            .next_sweep_at
            .compare_exchange(
                due,
                now + self.sweep_secs,
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .is_err()
        {
            return; // 别的线程已在本周期清过
        }
        self.sweep(now);
    }

    /// 丢弃已无 token 可判别的条目（`吊销时刻 + TTL <= now`）。
    fn sweep(&self, now: i64) {
        self.revoked
            .write()
            .unwrap()
            .retain(|_, at| now - *at < self.ttl_secs);
        self.next_sweep_at
            .store(now + self.sweep_secs, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uid(n: u8) -> Uuid {
        Uuid::from_bytes([n; 16])
    }

    const TTL: i64 = 86_400;

    #[test]
    fn revokes_tokens_up_to_the_boundary_second() {
        let r = Revocations::new(TTL);
        let (id, now) = (uid(1), 1_000);
        r.revoke(id, now);
        // 吊销时刻及之前签发 -> 失效
        assert!(r.is_revoked(id, now, now));
        assert!(r.is_revoked(id, now - 100, now));
        // 之后重新登录拿到的 token -> 放行
        assert!(!r.is_revoked(id, now + 1, now));
        // 未吊销的用户不受影响
        assert!(!r.is_revoked(uid(2), now - 100, now));
    }

    #[test]
    fn entry_is_kept_until_the_tokens_it_covers_have_expired() {
        let r = Revocations::new(10); // 回收周期 = 10/4 = 2s
        let (id, at) = (uid(1), 1_000);
        r.revoke(id, at);
        // 同秒签发的 token 最晚在 at+ttl 过期，此刻条目必须还在
        assert!(r.is_revoked(id, at, at + 9));
        assert!(r.revoked.read().unwrap().contains_key(&id));
    }

    #[test]
    fn idle_entries_are_reclaimed_by_time_alone() {
        let r = Revocations::new(10); // TTL 10s，回收周期 2s
        let (id, at) = (uid(1), 1_000);
        r.revoke(id, at); // 该用户此后再没出现过

        // 未到回收周期：条目仍在
        assert!(!r.is_revoked(uid(2), at, at + 1));
        assert!(r.revoked.read().unwrap().contains_key(&id));

        // 越过 TTL：受影响 token 已全部自然过期，
        // 由**别人的请求**触发回收，不需要本人再出现
        assert!(!r.is_revoked(uid(2), at, at + 11));
        assert!(
            r.revoked.read().unwrap().is_empty(),
            "回收应由时间驱动，而非依赖本人再登录"
        );
    }

    #[test]
    fn revoke_prunes_dead_entries_so_memory_stays_bounded() {
        let r = Revocations::new(10);
        for n in 0..5 {
            r.revoke(uid(n), 1_000);
        }
        assert_eq!(r.revoked.read().unwrap().len(), 5);
        // 一次新吊销把已过 TTL 的旧条目一并清掉
        r.revoke(uid(9), 2_000);
        let map = r.revoked.read().unwrap();
        assert_eq!(map.len(), 1);
        assert!(map.contains_key(&uid(9)));
    }

    #[test]
    fn hot_path_stays_correct_under_concurrent_revoke() {
        // 读侧只取读锁、写侧只在回收里：并发下不得死锁（RwLock 不可重入，
        // 若哪天有人在 is_revoked 里加写操作就会挂在这），且吊销结果必须可见
        let r = std::sync::Arc::new(Revocations::new(TTL));
        let target = uid(1);
        let handles: Vec<_> = (0..8)
            .map(|n| {
                let r = std::sync::Arc::clone(&r);
                std::thread::spawn(move || {
                    for i in 0..5_000 {
                        let who = if n % 2 == 0 { target } else { uid(n) };
                        r.is_revoked(who, i, 5_000);
                    }
                })
            })
            .collect();
        r.revoke(target, 4_000);
        for h in handles {
            h.join().unwrap();
        }
        assert!(r.is_revoked(target, 3_999, 5_000), "并发读不应吞掉吊销结果");
        assert!(!r.is_revoked(target, 4_001, 5_000));
    }
}
