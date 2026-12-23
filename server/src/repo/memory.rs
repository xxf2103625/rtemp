//! 内存实现：单测与 `--features memory-store` 无库开发模式。

use std::collections::{BTreeMap, HashMap};
use std::sync::RwLock;

use chrono::NaiveDate;

use async_trait::async_trait;
use uuid::Uuid;

use crate::auth::{Access, Role};
use crate::biz_config::BizConfig;
use crate::error::{AppError, AppResult};
use crate::repo::{
    AuditEntry, AuditFilter, AuditRecord, AuditStore, BizStore, DUMMY_HASH, UserRec, UserRepo,
    hash_password_blocking, new_rec, random_avatar, trend_date, verify_password,
};

#[derive(Default)]
struct Inner {
    by_id: HashMap<Uuid, UserRec>,
    name_index: HashMap<String, Uuid>,
}

#[derive(Default)]
pub struct MemUserStore {
    inner: RwLock<Inner>,
}

impl MemUserStore {
    /// 种子账号取自唯一的 `SEED_ACCOUNTS`（与 `seed_users`、默认口令提醒同源）
    pub fn seed() -> Self {
        let store = Self::default();
        for (username, password, nickname, role_code) in crate::repo::SEED_ACCOUNTS {
            let role = Role::parse(role_code).expect("种子角色码必须合法");
            let id = Uuid::new_v4();
            let rec = UserRec {
                id,
                username: username.into(),
                nickname: nickname.into(),
                avatar: Some(random_avatar()),
                // 启动期/夹具路径，无 runtime 可阻塞，用同步版
                password_hash: hash_password_blocking(password),
                roles: vec![role],
                ..new_rec()
            };
            let mut inner = store.inner.write().unwrap();
            inner.name_index.insert(rec.username.clone(), id);
            inner.by_id.insert(id, rec);
        }
        store
    }
}

#[async_trait]
impl UserRepo for MemUserStore {
    async fn find_by_username(&self, username: &str) -> AppResult<Option<UserRec>> {
        let inner = self.inner.read().unwrap();
        Ok(inner
            .name_index
            .get(username)
            .and_then(|id| inner.by_id.get(id))
            .cloned())
    }

    async fn find_by_id(&self, id: Uuid) -> AppResult<Option<UserRec>> {
        Ok(self.inner.read().unwrap().by_id.get(&id).cloned())
    }

    async fn page(
        &self,
        keyword: &str,
        page: u32,
        size: u32,
        exclude_super: bool,
    ) -> AppResult<(Vec<UserRec>, u64)> {
        let mut list: Vec<UserRec> = self
            .inner
            .read()
            .unwrap()
            .by_id
            .values()
            .filter(|r| !exclude_super || !r.roles.allows(Role::SuperAdmin))
            .filter(|r| {
                keyword.is_empty()
                    || r.username.to_lowercase().contains(&keyword.to_lowercase())
                    || r.nickname.to_lowercase().contains(&keyword.to_lowercase())
            })
            .cloned()
            .collect();
        // 与 PG 版一致：created_at desc, id 做 tiebreaker
        list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        let total = list.len() as u64;
        let start = ((page - 1) as usize).saturating_mul(size as usize);
        Ok((
            list.into_iter().skip(start).take(size as usize).collect(),
            total,
        ))
    }

    async fn total(&self) -> AppResult<u64> {
        Ok(self.inner.read().unwrap().by_id.len() as u64)
    }

    /// 与 PG 版一致：按服务端本地日历日分组（`trend_date`）、升序、缺日不补
    async fn daily_new_since(
        &self,
        since: chrono::DateTime<chrono::Local>,
    ) -> AppResult<Vec<(NaiveDate, u32)>> {
        let mut by_day: BTreeMap<NaiveDate, u32> = BTreeMap::new();
        for rec in self.inner.read().unwrap().by_id.values() {
            if rec.created_at >= since {
                *by_day.entry(trend_date(rec.created_at)).or_default() += 1;
            }
        }
        Ok(by_day.into_iter().collect())
    }

    async fn insert(&self, mut rec: UserRec) -> AppResult<Uuid> {
        if rec.id.is_nil() {
            rec.id = Uuid::new_v4();
        }
        let id = rec.id;
        let mut inner = self.inner.write().unwrap();
        if inner.name_index.contains_key(&rec.username) {
            return Err(AppError::Conflict("用户名已存在".to_string()));
        }
        inner.name_index.insert(rec.username.clone(), id);
        inner.by_id.insert(id, rec);
        Ok(id)
    }

    async fn update_profile(
        &self,
        id: Uuid,
        nickname: &str,
        roles: &[Role],
        status: i8,
    ) -> AppResult<bool> {
        let mut inner = self.inner.write().unwrap();
        match inner.by_id.get_mut(&id) {
            Some(rec) => {
                rec.nickname = nickname.to_string();
                rec.roles = roles.to_vec();
                rec.status = status;
                rec.updated_at = chrono::Local::now();
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn update_self_profile(
        &self,
        id: Uuid,
        nickname: &str,
        avatar: Option<&str>,
    ) -> AppResult<bool> {
        let mut inner = self.inner.write().unwrap();
        match inner.by_id.get_mut(&id) {
            Some(rec) => {
                rec.nickname = nickname.to_string();
                rec.avatar = avatar.map(str::to_string);
                rec.updated_at = chrono::Local::now();
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn update_password(&self, id: Uuid, password_hash: &str) -> AppResult<bool> {
        let mut inner = self.inner.write().unwrap();
        match inner.by_id.get_mut(&id) {
            Some(rec) => {
                rec.password_hash = password_hash.to_string();
                rec.updated_at = chrono::Local::now();
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn remove(&self, id: Uuid) -> AppResult<bool> {
        let mut inner = self.inner.write().unwrap();
        match inner.by_id.remove(&id) {
            Some(rec) => {
                inner.name_index.remove(&rec.username);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn ping(&self) -> AppResult<()> {
        Ok(())
    }

    async fn verify_login(&self, username: &str, password: &str) -> AppResult<Option<UserRec>> {
        let rec = self.find_by_username(username).await?;
        if let Some(r) = &rec
            && verify_password(password.to_string(), r.password_hash.clone()).await?
        {
            return Ok(rec);
        }
        // 与 PG 版同构：失败路径也跑一次校验，抹平时间侧信道
        let _ = verify_password(password.to_string(), DUMMY_HASH.to_string()).await?;
        Ok(None)
    }
}

#[derive(Default)]
pub struct MemBizStore;

#[async_trait]
impl BizStore for MemBizStore {
    async fn load(&self, defaults: &BizConfig) -> AppResult<BizConfig> {
        Ok(defaults.clone())
    }

    async fn save(&self, _cfg: &BizConfig, _by: Uuid) -> AppResult<()> {
        Ok(())
    }
}

#[derive(Default)]
pub struct MemAuditStore {
    entries: RwLock<Vec<AuditEntry>>,
    /// 自增主键，与 PG 的 `bigserial` 同语义：**只增不回收**。用 `entries.len()` 生成
    /// 会在 `purge_older_than` 之后回退复用 id，前端 `rowKey="id"` 立刻撞 key，
    /// 也破坏了"内存版是 PG 版行为基线"这条约定。
    next_id: std::sync::atomic::AtomicI64,
}

#[async_trait]
impl AuditStore for MemAuditStore {
    async fn record(&self, rec: AuditRecord) -> AppResult<()> {
        let mut v = self.entries.write().unwrap();
        // 在写锁内取号：id 顺序与插入顺序保持一致（过滤后的倒序排序依赖这一点）
        let id = self
            .next_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        v.push(AuditEntry {
            id,
            created_at: chrono::Local::now(),
            actor_id: rec.actor_id,
            actor_username: rec.actor_username,
            method: rec.method,
            path: rec.path,
            status: rec.status,
            latency_ms: rec.latency_ms,
            ip: rec.ip,
        });
        Ok(())
    }

    async fn page(
        &self,
        filter: &AuditFilter,
        page: u32,
        size: u32,
    ) -> AppResult<(Vec<AuditEntry>, u64)> {
        let v = self.entries.read().unwrap();
        // 与 PG 版逐条对齐：空串/None = 不限制；actor/path 不区分大小写子串匹配
        // （PG 侧转义 LIKE 元字符后走 ilike，这里按字面子串匹配，两边对 `%_` 的观感一致）；
        // from/to 闭区间。
        let actor = filter.actor.as_deref().unwrap_or_default().to_lowercase();
        let path = filter.path.as_deref().unwrap_or_default().to_lowercase();
        let hit = |e: &AuditEntry| {
            (actor.is_empty()
                || e.actor_username
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&actor))
                && filter
                    .method
                    .as_ref()
                    .is_none_or(|m| e.method.eq_ignore_ascii_case(m))
                && (path.is_empty() || e.path.to_lowercase().contains(&path))
                && filter.from.is_none_or(|f| e.created_at >= f)
                && filter.to.is_none_or(|t| e.created_at <= t)
        };
        let matched: Vec<&AuditEntry> = v.iter().filter(|e| hit(e)).collect();
        let total = matched.len() as u64;
        // 倒序（最新在前），与 PG 版 order by created_at desc, id desc 语义一致
        let list: Vec<AuditEntry> = matched
            .into_iter()
            .rev()
            .skip((page as usize - 1) * size as usize)
            .take(size as usize)
            .cloned()
            .collect();
        Ok((list, total))
    }

    async fn purge_older_than(&self, cutoff: chrono::DateTime<chrono::Local>) -> AppResult<u64> {
        let mut v = self.entries.write().unwrap();
        let before = v.len();
        v.retain(|e| e.created_at >= cutoff);
        Ok((before - v.len()) as u64)
    }

    /// 与 PG 版一致：按服务端本地日历日分组（`trend_date`）、升序、缺日不补
    async fn daily_events_since(
        &self,
        since: chrono::DateTime<chrono::Local>,
    ) -> AppResult<Vec<(NaiveDate, u32)>> {
        let mut by_day: BTreeMap<NaiveDate, u32> = BTreeMap::new();
        for e in self.entries.read().unwrap().iter() {
            if e.created_at >= since {
                *by_day.entry(trend_date(e.created_at)).or_default() += 1;
            }
        }
        Ok(by_day.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 运行期路径只用 hash_password_blocking（种子），async 版仅此处验证
    use crate::repo::hash_password;

    #[tokio::test]
    async fn audit_purge_older_than() {
        let store = MemAuditStore::default();
        let rec = |p: &str| AuditRecord {
            actor_id: None,
            actor_username: Some("admin".into()),
            method: "PUT".into(),
            path: p.into(),
            status: 200,
            latency_ms: 1,
            ip: None,
        };
        store.record(rec("/auth/password")).await.unwrap();
        let past = chrono::Local::now() - chrono::TimeDelta::try_minutes(1).unwrap();
        let future = chrono::Local::now() + chrono::TimeDelta::try_minutes(1).unwrap();
        // 未到期：一条不动
        assert_eq!(store.purge_older_than(past).await.unwrap(), 0);
        // 到期：删掉并从分页里消失
        assert_eq!(store.purge_older_than(future).await.unwrap(), 1);
        assert_eq!(
            store.page(&AuditFilter::default(), 1, 10).await.unwrap().1,
            0
        );

        // 主键只增不回收（与 PG 的 bigserial 同口径）：清空后新增也不能回退复用 1 号，
        // 否则前端 rowKey="id" 会与历史行撞 key
        store.record(rec("/auth/password")).await.unwrap();
        let (list, _) = store.page(&AuditFilter::default(), 1, 10).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            list[0].id, 2,
            "purge 之后 id 必须继续递增，实际 {}",
            list[0].id
        );
    }

    /// 过滤语义必须与 PG 版一致：actor/path 子串且不分大小写、method 精确（不分大小写）、
    /// 时间闭区间、多条件 AND，且 `total` 是**过滤后**的条数
    #[tokio::test]
    async fn audit_page_filters_match_pg_semantics() {
        let store = MemAuditStore::default();
        let rec = |a: &str, m: &str, p: &str| AuditRecord {
            actor_id: None,
            actor_username: Some(a.into()),
            method: m.into(),
            path: p.into(),
            status: 200,
            latency_ms: 1,
            ip: None,
        };
        store
            .record(rec("alice", "DELETE", "/users/u1"))
            .await
            .unwrap();
        store
            .record(rec("bob", "PUT", "/biz-config"))
            .await
            .unwrap();
        // 闭包版会返回借用参数的 future（异步闭包推不出生命周期），这里用普通 async fn
        async fn page(
            store: &MemAuditStore,
            f: &AuditFilter,
        ) -> (Vec<crate::repo::AuditEntry>, u64) {
            store.page(f, 1, 10).await.unwrap()
        }

        let (list, total) = page(
            &store,
            &AuditFilter {
                actor: Some("ALI".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!((total, list.len()), (1, 1), "操作人子串不分大小写");
        assert_eq!(list[0].actor_username.as_deref(), Some("alice"));

        assert_eq!(
            page(
                &store,
                &AuditFilter {
                    method: Some("put".into()),
                    ..Default::default()
                },
            )
            .await
            .1,
            1,
            "方法大小写不敏感"
        );
        assert_eq!(
            page(
                &store,
                &AuditFilter {
                    path: Some("user".into()),
                    ..Default::default()
                },
            )
            .await
            .1,
            1,
            "路径子串"
        );
        assert_eq!(
            page(
                &store,
                &AuditFilter {
                    actor: Some("alice".into()),
                    method: Some("PUT".into()),
                    ..Default::default()
                },
            )
            .await
            .1,
            0,
            "多条件 AND"
        );
        assert_eq!(
            page(
                &store,
                &AuditFilter {
                    actor: Some("alice%".into()),
                    ..Default::default()
                },
            )
            .await
            .1,
            0,
            "LIKE 元字符按字面量，不该通配"
        );
        let future = chrono::Local::now() + chrono::TimeDelta::try_minutes(1).unwrap();
        assert_eq!(
            page(
                &store,
                &AuditFilter {
                    from: Some(future),
                    ..Default::default()
                },
            )
            .await
            .1,
            0,
            "时间下界之外无数据"
        );
        assert_eq!(
            page(&store, &AuditFilter::default()).await.1,
            2,
            "不填条件回到全量"
        );
    }

    #[tokio::test]
    async fn hash_verify_roundtrip() {
        let h = hash_password("admin123".to_string()).await.unwrap();
        assert!(
            verify_password("admin123".to_string(), h.clone())
                .await
                .unwrap(),
            "verify own hash"
        );
        assert!(
            !verify_password("wrong".to_string(), h).await.unwrap(),
            "错口令必须验不过"
        );
    }

    #[tokio::test]
    async fn mem_biz_store_defaults_and_noop_save() {
        let s = MemBizStore;
        let defaults = crate::config::Config::load().unwrap().1;
        let cfg = s.load(&defaults).await.unwrap();
        assert_eq!(cfg.site.short_name, "rtemp");
        // save 为 no-op：生效值由 SharedBiz 持有
        s.save(&cfg, Uuid::new_v4()).await.unwrap();
    }

    #[tokio::test]
    async fn seed_login_and_conflict() {
        let s = MemUserStore::seed();
        assert!(s.verify_login("admin", "admin123").await.unwrap().is_some());
        assert!(s.verify_login("admin", "bad").await.unwrap().is_none());

        let mut rec = new_rec();
        rec.username = "admin".into();
        rec.roles = vec![Role::Viewer];
        match s.insert(rec).await {
            Err(AppError::Conflict(_)) => {}
            other => panic!("重名必须 40900, got {other:?}"),
        }

        let (list, total) = s.page("", 1, 10, true).await.unwrap();
        assert_eq!(total, 1, "exclude_super 应隐藏 admin");
        assert_eq!(list[0].username, "viewer");
    }
}
