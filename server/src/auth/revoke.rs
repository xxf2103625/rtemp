use std::collections::HashMap;
use std::sync::Mutex;
use uuid::Uuid;

/// Token 吊销黑名单：`user_id -> 吊销时刻（unix 秒）`。
///
/// 判定 `token.iat <= 吊销时刻` 即失效——"吊销时刻及之前签发的 token 全死"。
/// 吊销后重新登录拿到的新 token（`iat` 更大）自动放行，无需清理条目。
///
/// **条目 TTL = JWT 有效期**：最晚受害的是"与吊销同一秒签发"那枚，它在
/// `吊销时刻 + expires_in` 自然过期，此后条目再无判别意义，直接丢弃。于是内存上界
/// = 一个 token 生命周期内被吊销过的用户数，且**鉴权热路径不查库**（docs/AUTH.md §3）。
///
/// 已知边界（都是 `iat` 秒级粒度的固有代价，非实现缺陷）：
/// - 与吊销同秒签发的 token 一并判失效（含同秒内的新登录，多跳一次登录页，重登即好）；
/// - 进程内状态：**重启清空**，重启前被吊销的 token 重新可用直到自然过期；
/// - 多副本部署各副本缓存独立（模版按单实例设计，同 `SharedBiz`）。
pub struct Revocations {
    ttl_secs: i64,
    revoked: Mutex<HashMap<Uuid, i64>>,
}

impl Revocations {
    /// `ttl_secs` 取 JWT 有效期（`config.jwt_expires_secs`）：再久的条目已无 token 可判别。
    pub fn new(ttl_secs: i64) -> Self {
        Self {
            ttl_secs,
            revoked: Mutex::new(HashMap::new()),
        }
    }

    /// 吊销该用户此刻（含本秒）之前签发的全部 token。
    /// 停用 / 本人改密 / 管理员重置密码 / 角色变更 / 删除时调用。
    pub fn revoke(&self, id: Uuid, now: i64) {
        let mut map = self.revoked.lock().unwrap();
        map.insert(id, now);
        // 顺带回收已失效条目；条目数上界很小（见类型注释），不值得起后台任务
        map.retain(|_, at| now - *at < self.ttl_secs);
    }

    /// token 是否已被吊销。条目本身已过期时顺手删除并返回 false。
    pub fn is_revoked(&self, id: Uuid, issued_at: i64, now: i64) -> bool {
        let mut map = self.revoked.lock().unwrap();
        match map.get(&id).copied() {
            Some(at) if now - at >= self.ttl_secs => {
                map.remove(&id);
                false
            }
            Some(at) => issued_at <= at,
            None => false,
        }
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
    fn entry_expires_with_the_token_lifetime() {
        let r = Revocations::new(10);
        let (id, revoked_at) = (uid(1), 1_000);
        r.revoke(id, revoked_at);
        // 同秒签发的 token 最晚在 revoked_at + ttl 过期，此刻仍需保留条目
        assert!(r.is_revoked(id, revoked_at, revoked_at + 9));
        // 到点：所有受影响 token 都已自然过期，条目失去意义并被回收
        assert!(!r.is_revoked(id, revoked_at, revoked_at + 10));
        assert_eq!(r.revoked.lock().unwrap().len(), 0);
    }

    #[test]
    fn revoke_prunes_dead_entries_so_memory_stays_bounded() {
        let r = Revocations::new(10);
        for n in 0..5 {
            r.revoke(uid(n), 1_000);
        }
        assert_eq!(r.revoked.lock().unwrap().len(), 5);
        // 一次新吊销把已过 TTL 的旧条目一并清掉
        r.revoke(uid(9), 2_000);
        let map = r.revoked.lock().unwrap();
        assert_eq!(map.len(), 1);
        assert!(map.contains_key(&uid(9)));
    }
}
