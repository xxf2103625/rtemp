//! PostgreSQL 实现：sqlx runtime 查询（构建期不要求数据库在线，docs/TECH.md）。

use async_trait::async_trait;
use sqlx::postgres::{PgPool, PgPoolOptions, PgRow};
use sqlx::{AssertSqlSafe, Row};
use uuid::Uuid;

use crate::auth::Role;
use crate::biz_config::BizConfig;
use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::repo::{
    AuditEntry, AuditFilter, AuditRecord, AuditStore, BizStore, DUMMY_HASH, UserRec, UserRepo,
    hash_password, random_avatar, verify_password,
};

const USER_COLS: &str =
    "id, username, nickname, avatar, password_hash, roles, status, created_at, updated_at";

const AUDIT_COLS: &str =
    "id, created_at, actor_id, actor_username, method, path, status, latency_ms, ip";

pub struct PgUserStore {
    pool: PgPool,
}

impl PgUserStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn row_to_rec(row: &PgRow) -> AppResult<UserRec> {
    let codes: Vec<String> = row.try_get("roles")?;
    let mut roles = Vec::with_capacity(codes.len());
    for c in &codes {
        roles.push(
            Role::parse(c)
                .ok_or_else(|| AppError::Internal(anyhow::anyhow!("数据库中未知角色码: {c}")))?,
        );
    }
    Ok(UserRec {
        id: row.try_get("id")?,
        username: row.try_get("username")?,
        nickname: row.try_get("nickname")?,
        avatar: row.try_get("avatar")?,
        password_hash: row.try_get("password_hash")?,
        roles,
        status: row.try_get::<i16, _>("status")? as i8,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// LIKE 元字符转义（PG 默认转义符即反斜杠）；keyword 原文绑定，SQL 侧拼 `%$n%`
fn like_escape(kw: &str) -> String {
    kw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(
        e,
        sqlx::Error::Database(d) if d.code().as_deref() == Some("23505")
    )
}

/// 按**服务端本地日历日**分组的每日计数（`users` / `audit_log` 的 created_at 同构，故共用）。
/// 升序、缺日不补（补 0 由 handler 做）。表名来自本文件常量，无外部输入。
async fn daily_counts(
    pool: &PgPool,
    table: &str,
    since: chrono::DateTime<chrono::Local>,
) -> AppResult<Vec<(chrono::NaiveDate, u32)>> {
    // 库里是 timestamptz（瞬时），`at time zone 'utc'` 折成 UTC 墙上时间，再加"服务端此刻
    // 相对 UTC 的偏移"得到本地墙上时间，最后取日期。偏移当参数传进来，与 Rust 侧
    // `trend_date`（`DateTime<Local>::date_naive()`）同源，不依赖数据库/服务器的 tzdata。
    // 注意：偏移取的是 `since` 那一刻的，有夏令时的时区在切换日附近会差一小时，影响的只是
    // 边界日的归属；要精确到命名时区得换 chrono-tz + 会话时区（docs/TODO.md 记了选型）。
    let offset_secs = since.offset().local_minus_utc();
    let rows = sqlx::query(AssertSqlSafe(format!(
        "select (created_at at time zone 'utc' + make_interval(secs => $2::int))::date as day, \
         count(*)::bigint as n \
         from {table} where created_at >= $1 group by 1 order by 1"
    )))
    .bind(since)
    .bind(offset_secs)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|r| {
            Ok((
                r.try_get::<chrono::NaiveDate, _>("day")?,
                r.try_get::<i64, _>("n")? as u32,
            ))
        })
        .collect()
}

// format! 拼入的列名/条件全部来自本文件常量，无外部输入；
// sqlx 0.9 动态 SQL 需显式 AssertSqlSafe 标记审计。

#[async_trait]
impl UserRepo for PgUserStore {
    async fn find_by_username(&self, username: &str) -> AppResult<Option<UserRec>> {
        let row = sqlx::query(AssertSqlSafe(format!(
            "select {USER_COLS} from users where username = $1"
        )))
        .bind(username)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|r| row_to_rec(&r)).transpose()
    }

    async fn find_by_id(&self, id: Uuid) -> AppResult<Option<UserRec>> {
        let row = sqlx::query(AssertSqlSafe(format!(
            "select {USER_COLS} from users where id = $1"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|r| row_to_rec(&r)).transpose()
    }

    async fn page(
        &self,
        keyword: &str,
        page: u32,
        size: u32,
        exclude_super: bool,
    ) -> AppResult<(Vec<UserRec>, u64)> {
        let cond = "where ($1 = '' or username ilike '%'||$1||'%' or nickname ilike '%'||$1||'%') \
                    and (not $2 or not roles && array['super_admin']::text[])";
        let kw = like_escape(keyword);
        let total: i64 =
            sqlx::query_scalar(AssertSqlSafe(format!("select count(*) from users {cond}")))
                .bind(&kw)
                .bind(exclude_super)
                .fetch_one(&self.pool)
                .await?;
        let rows = sqlx::query(AssertSqlSafe(format!(
            "select {USER_COLS} from users {cond} order by created_at desc, id desc limit $3 offset $4"
        )))
        .bind(&kw)
        .bind(exclude_super)
        .bind(size as i64)
        .bind(i64::from(page - 1) * i64::from(size))
        .fetch_all(&self.pool)
        .await?;
        Ok((
            rows.iter().map(row_to_rec).collect::<AppResult<_>>()?,
            total as u64,
        ))
    }

    async fn total(&self) -> AppResult<u64> {
        let n: i64 = sqlx::query_scalar("select count(*) from users")
            .fetch_one(&self.pool)
            .await?;
        Ok(n as u64)
    }

    async fn daily_new_since(
        &self,
        since: chrono::DateTime<chrono::Local>,
    ) -> AppResult<Vec<(chrono::NaiveDate, u32)>> {
        daily_counts(&self.pool, "users", since).await
    }

    async fn insert(&self, rec: UserRec) -> AppResult<Uuid> {
        let id = if rec.id.is_nil() {
            Uuid::new_v4()
        } else {
            rec.id
        };
        let codes: Vec<String> = rec.roles.iter().map(|r| r.code().to_string()).collect();
        let result = sqlx::query(
            "insert into users (id, username, nickname, avatar, password_hash, roles, status) \
             values ($1, $2, $3, $4, $5, $6, $7) returning id",
        )
        .bind(id)
        .bind(&rec.username)
        .bind(&rec.nickname)
        .bind(&rec.avatar)
        .bind(&rec.password_hash)
        .bind(&codes)
        .bind(rec.status as i16)
        .fetch_one(&self.pool)
        .await;
        match result {
            Ok(row) => Ok(row.try_get("id")?),
            // 唯一约束兜并发创建（docs/DB.md §3）
            Err(e) if is_unique_violation(&e) => {
                Err(AppError::Conflict("用户名已存在".to_string()))
            }
            Err(e) => Err(AppError::Internal(e.into())),
        }
    }

    async fn update_profile(
        &self,
        id: Uuid,
        nickname: &str,
        roles: &[Role],
        status: i8,
    ) -> AppResult<bool> {
        let codes: Vec<String> = roles.iter().map(|r| r.code().to_string()).collect();
        let res = sqlx::query(
            "update users set nickname = $2, roles = $3, status = $4, updated_at = now() \
             where id = $1",
        )
        .bind(id)
        .bind(nickname)
        .bind(&codes)
        .bind(status as i16)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn update_self_profile(
        &self,
        id: Uuid,
        nickname: &str,
        avatar: Option<&str>,
    ) -> AppResult<bool> {
        let res = sqlx::query(
            "update users set nickname = $2, avatar = $3, updated_at = now() where id = $1",
        )
        .bind(id)
        .bind(nickname)
        .bind(avatar)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn update_password(&self, id: Uuid, password_hash: &str) -> AppResult<bool> {
        let res =
            sqlx::query("update users set password_hash = $2, updated_at = now() where id = $1")
                .bind(id)
                .bind(password_hash)
                .execute(&self.pool)
                .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn remove(&self, id: Uuid) -> AppResult<bool> {
        let row = sqlx::query("delete from users where id = $1 returning id")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    async fn verify_login(&self, username: &str, password: &str) -> AppResult<Option<UserRec>> {
        let Some(rec) = self.find_by_username(username).await? else {
            // 时间均衡：用户不存在也跑一次 argon2（结果丢弃），
            // 否则响应时间差直接暴露"用户名不存在"
            let _ = verify_password(password.to_string(), DUMMY_HASH.to_string()).await?;
            return Ok(None);
        };
        let ok = verify_password(password.to_string(), rec.password_hash.clone()).await?;
        Ok(ok.then_some(rec))
    }

    async fn ping(&self) -> AppResult<()> {
        // 500ms：就绪探针要"快速失败"。连接池打满时 acquire 会一直等，
        // 不套超时就成了探针跟着挂死，LB 只能按超时算，拿不到明确的 503。
        const READY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);
        tokio::time::timeout(READY_TIMEOUT, sqlx::query("select 1").fetch_one(&self.pool))
            .await
            .map_err(|_| {
                AppError::Internal(anyhow::anyhow!(
                    "数据库探测超时（>{} ms），连接池可能已被打满",
                    READY_TIMEOUT.as_millis()
                ))
            })?
            .map_err(AppError::from)?;
        Ok(())
    }
}

/// 建连接池（启动时序第一步，docs/DB.md §2）。放在仓储层而不是 `main.rs` 里，是为了
/// 让 `after_connect` 那段进得了测试：`statement_timeout` 到底有没有设进会话，只有
/// 真库能验（memory-store 与不连库的单测根本不会走这条路径）。
pub async fn connect_pool(config: &Config) -> Result<PgPool, sqlx::Error> {
    let opts = PgPoolOptions::new()
        .max_connections(config.db_max_connections)
        .acquire_timeout(std::time::Duration::from_secs(5))
        // 连接最多活 30 分钟：PG 重启或主备切换后，不用等空闲回收才换掉旧连接
        .max_lifetime(std::time::Duration::from_secs(30 * 60))
        // 空闲 5 分钟就还回 PG：后台站大部分时间没流量，别长期占着 max_connections
        .idle_timeout(std::time::Duration::from_secs(5 * 60));
    let statement_timeout_ms = config.db_statement_timeout.as_millis() as u64;
    if statement_timeout_ms == 0 {
        return opts.connect(&config.database_url).await;
    }
    // 单条 SQL 的硬上限。PG 默认 `statement_timeout = 0`（不限）：一条被锁住的查询会
    // 无限持有连接，前端 15 秒就放弃了，服务端还在等一个不会回来的查询。
    // SET 不接受绑定参数，只能拼字面量；拼进去的是 u64，没有注入面，所以这里用
    // AssertSqlSafe 明确认领（sqlx 0.9 对动态 SQL 串的要求）。
    opts.after_connect(move |conn, _meta| {
        Box::pin(async move {
            sqlx::query(AssertSqlSafe(format!(
                "set statement_timeout = {statement_timeout_ms}"
            )))
            .execute(conn)
            .await
            .map(|_| ())
        })
    })
    .connect(&config.database_url)
    .await
}

/// 种子账号（docs/DB.md §5）：argon2 哈希进程内计算。
/// 仅空表写入：删掉的种子账号重启不复活；`on conflict` 只兜多实例首启竞态。
pub async fn seed_users(pool: &PgPool) -> AppResult<()> {
    let n: i64 = sqlx::query_scalar("select count(*) from users")
        .fetch_one(pool)
        .await?;
    if n > 0 {
        return Ok(());
    }
    for (username, password, nickname, role) in crate::repo::SEED_ACCOUNTS {
        sqlx::query(
            "insert into users (username, nickname, password_hash, roles, avatar) \
             values ($1, $2, $3, array[$4]::text[], $5) on conflict (username) do nothing",
        )
        .bind(username)
        .bind(nickname)
        .bind(hash_password(password.to_string()).await?)
        // 绑标量 + SQL 侧 array[]：直接绑 Vec 会被包成二维数组（实测）
        .bind(role)
        .bind(random_avatar())
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub struct PgBizStore {
    pool: PgPool,
}

impl PgBizStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl BizStore for PgBizStore {
    async fn load(&self, defaults: &BizConfig) -> AppResult<BizConfig> {
        // 缺行补插：首启种子 / 手工删行后的恢复出厂路径（docs/DB.md §4）
        for (key, value) in defaults.sections() {
            sqlx::query(
                "insert into biz_config (key, value) values ($1, $2) on conflict (key) do nothing",
            )
            .bind(key)
            .bind(&value)
            .execute(&self.pool)
            .await?;
        }
        let rows = sqlx::query("select key, value from biz_config")
            .fetch_all(&self.pool)
            .await?;
        // section 名单只有 sections() 一个来源：先铺 YAML 默认值，再用库里的行覆盖。
        // 这里曾手写第二份 match 名单，新增 section 时漏加分支就会被当"未知键"忽略，
        // audit 保留期失效过一次——所以键与结构体字段名一一对应，不再重复列举。
        let mut obj = serde_json::Map::new();
        for (key, value) in defaults.sections() {
            obj.insert(key.to_string(), value);
        }
        let mut from_db: Vec<String> = Vec::new();
        for row in &rows {
            let key: String = row.try_get("key")?;
            let value: serde_json::Value = row.try_get("value")?;
            match obj.get_mut(&key) {
                Some(slot) => {
                    *slot = value;
                    from_db.push(key);
                }
                // 高版本新增 section 回滚后残留：忽略不炸启动
                None => tracing::warn!(key = %key, "忽略未知业务配置行"),
            }
        }
        let cfg: BizConfig =
            serde_json::from_value(serde_json::Value::Object(obj)).map_err(|e| {
                AppError::Internal(anyhow::anyhow!(
                    "业务配置无效: {e}（库内行: {}）；若因字段演进（新版本加了字段），\
                     删除对应 biz_config 行后重启将按 YAML 默认值补插（docs/DB.md §4）",
                    from_db.join(", ")
                ))
            })?;
        // 存量行整体再过一遍业务校验（手工 SQL 改坏的库启动即红，不带病服务）
        cfg.validate()
            .map_err(|e| AppError::Internal(anyhow::anyhow!("存量业务配置未通过校验: {e}")))?;
        Ok(cfg)
    }

    async fn save(&self, cfg: &BizConfig, by: Uuid) -> AppResult<()> {
        // 单事务：所有 section 行要么全换要么全不动，杜绝"半套配置"落库（docs/DB.md §3）
        let mut tx = self.pool.begin().await?;
        for (key, value) in cfg.sections() {
            sqlx::query(
                "insert into biz_config (key, value, updated_by) values ($1, $2, $3) \
                 on conflict (key) do update \
                 set value = excluded.value, updated_at = now(), updated_by = excluded.updated_by",
            )
            .bind(key)
            .bind(&value)
            .bind(by)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

pub struct PgAuditStore {
    pool: PgPool,
}

impl PgAuditStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AuditStore for PgAuditStore {
    async fn record(&self, rec: AuditRecord) -> AppResult<()> {
        sqlx::query(
            "insert into audit_log \
             (actor_id, actor_username, method, path, status, latency_ms, ip) \
             values ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(rec.actor_id)
        .bind(rec.actor_username)
        .bind(rec.method)
        .bind(rec.path)
        .bind(rec.status as i32)
        .bind(rec.latency_ms)
        .bind(rec.ip)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn page(
        &self,
        filter: &AuditFilter,
        page: u32,
        size: u32,
    ) -> AppResult<(Vec<AuditEntry>, u64)> {
        // 条件全走占位符、SQL 本身是常量（与 users::page 的 `($1 = '' or …)` 同一套写法）：
        // 空串/NULL 即"该维度不限制"，不必动态拼 where，count 与取页天然共用同一段条件，
        // 「共 N 条」和列表永远对得上。审计是低频表，多几个恒真谓词不影响走 created_at 索引。
        const COND: &str = "where (coalesce($1, '') = '' or actor_username ilike '%'||$1||'%') \
                            and (coalesce($2, '') = '' or method = $2) \
                            and (coalesce($3, '') = '' or path ilike '%'||$3||'%') \
                            and ($4::timestamptz is null or created_at >= $4) \
                            and ($5::timestamptz is null or created_at <= $5)";
        let actor = filter.actor.as_deref().map(like_escape);
        let path = filter.path.as_deref().map(like_escape);

        let total: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
            "select count(*) from audit_log {COND}"
        )))
        .bind(&actor)
        .bind(&filter.method)
        .bind(&path)
        .bind(filter.from)
        .bind(filter.to)
        .fetch_one(&self.pool)
        .await?;
        let rows = sqlx::query(AssertSqlSafe(format!(
            "select {AUDIT_COLS} from audit_log {COND} order by created_at desc, id desc limit $6 offset $7"
        )))
        .bind(&actor)
        .bind(&filter.method)
        .bind(&path)
        .bind(filter.from)
        .bind(filter.to)
        .bind(size as i64)
        .bind((page as i64 - 1) * size as i64)
        .fetch_all(&self.pool)
        .await?;
        let list = rows
            .into_iter()
            .map(|r: PgRow| {
                Ok(AuditEntry {
                    id: r.try_get("id")?,
                    created_at: r.try_get("created_at")?,
                    actor_id: r.try_get("actor_id")?,
                    actor_username: r.try_get("actor_username")?,
                    method: r.try_get("method")?,
                    path: r.try_get("path")?,
                    status: r.try_get::<i32, _>("status")? as i16,
                    latency_ms: r.try_get("latency_ms")?,
                    ip: r.try_get("ip")?,
                })
            })
            .collect::<AppResult<Vec<_>>>()?;
        Ok((list, total as u64))
    }

    /// 分批删（每批 5000 行）：一次删掉几百万行会长时间持锁并留下等量死元组，
    /// 期间新审计插不进去。单轮最多 200 批（100 万行），剩下的下一小时接着删。
    async fn purge_older_than(&self, cutoff: chrono::DateTime<chrono::Local>) -> AppResult<u64> {
        const BATCH: i64 = 5_000;
        const MAX_ROUNDS: u32 = 200;
        let mut total = 0u64;
        for _ in 0..MAX_ROUNDS {
            let n = sqlx::query(
                "delete from audit_log where id in (\
                   select id from audit_log where created_at < $1 \
                   order by created_at, id limit $2\
                 )",
            )
            .bind(cutoff)
            .bind(BATCH)
            .execute(&self.pool)
            .await?
            .rows_affected() as u64;
            total += n;
            if n < BATCH as u64 {
                break;
            }
        }
        Ok(total)
    }

    async fn daily_events_since(
        &self,
        since: chrono::DateTime<chrono::Local>,
    ) -> AppResult<Vec<(chrono::NaiveDate, u32)>> {
        daily_counts(&self.pool, "audit_log", since).await
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::repo::new_rec;

    /// 集成测试需本地库：RTP_TEST_DATABASE_URL=... cargo test -- --ignored
    /// 会清空 users 测试行与 biz_config（开发库专用，勿指向生产）。
    async fn test_pool() -> PgPool {
        let url = std::env::var("RTP_TEST_DATABASE_URL")
            .expect("需要 RTP_TEST_DATABASE_URL（本地开发库）");
        let pool = PgPool::connect(&url).await.expect("连接测试库失败");
        sqlx::migrate!().run(&pool).await.expect("迁移失败");
        pool
    }

    /// 连接建立时那句 `set statement_timeout` 真的进了会话：慢 SQL 被 PG 掐掉，错误里
    /// 要能看出是谁掐的。配 0 时一个 SET 都不发，会话值必须和不经过这层的连接一致。
    /// 只能对真库验——after_connect 在 memory-store 与不连库的单测里压根不跑。
    #[tokio::test]
    #[ignore]
    async fn pool_sets_statement_timeout() {
        let (mut cfg, _) = crate::config::Config::load().expect("读不到 config/default.yaml");
        cfg.database_url = std::env::var("RTP_TEST_DATABASE_URL")
            .expect("需要 RTP_TEST_DATABASE_URL（本地开发库）");
        cfg.db_statement_timeout = std::time::Duration::from_millis(500);

        let pool = connect_pool(&cfg).await.expect("连接测试库失败");
        let e = sqlx::query("select pg_sleep(5)")
            .execute(&pool)
            .await
            .expect_err("500ms 的上限该把 5 秒的 pg_sleep 掐掉");
        assert!(
            e.to_string().contains("statement timeout"),
            "要看得出是 PG 侧掐的，不是请求超时那层丢弃 future: {e}"
        );
        pool.close().await;

        // 配 0 = 不限制：与一个完全没经过这层的连接读到的会话值必须一致
        cfg.db_statement_timeout = std::time::Duration::ZERO;
        let plain = test_pool().await;
        let baseline: (String,) = sqlx::query_as("select current_setting('statement_timeout')")
            .fetch_one(&plain)
            .await
            .unwrap();
        let pool = connect_pool(&cfg).await.expect("连接测试库失败");
        let got: (String,) = sqlx::query_as("select current_setting('statement_timeout')")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(got, baseline, "配 0 就不该改动会话默认值");
        pool.close().await;
        plain.close().await;
    }

    /// 审计写入 + 倒序分页（id desc 做 tiebreaker，最新在前）
    #[tokio::test]
    #[ignore]
    async fn audit_record_and_page() {
        let pool = test_pool().await;
        let store = PgAuditStore::new(pool.clone());
        sqlx::query("delete from audit_log")
            .execute(&pool)
            .await
            .unwrap();
        for i in 0..3i64 {
            store
                .record(AuditRecord {
                    actor_id: None,
                    actor_username: Some(format!("u{i}")),
                    method: "PUT".into(),
                    path: "/auth/password".into(),
                    status: 200,
                    latency_ms: i,
                    ip: Some("127.0.0.1".into()),
                })
                .await
                .unwrap();
        }
        let (list, total) = store.page(&AuditFilter::default(), 1, 2).await.unwrap();
        assert_eq!(total, 3);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].actor_username.as_deref(), Some("u2"), "最新在前");
        assert_eq!(list[0].status, 200);
        // 第二页拿到最早那条
        let (p2, _) = store.page(&AuditFilter::default(), 2, 2).await.unwrap();
        assert_eq!(p2[0].actor_username.as_deref(), Some("u0"));
        sqlx::query("delete from audit_log")
            .execute(&pool)
            .await
            .unwrap();
    }

    /// 过滤维度逐个钉死：PG 侧那条"常量 SQL + 空串/NULL 即不限制"的 where 是最容易
    /// 和内存版跑偏的地方（ilike 转义、timestamptz 边界、count 与取页共用条件）
    #[tokio::test]
    #[ignore]
    async fn audit_page_filters() {
        let pool = test_pool().await;
        let store = PgAuditStore::new(pool.clone());
        sqlx::query("delete from audit_log")
            .execute(&pool)
            .await
            .unwrap();
        let f = AuditFilter::default;
        store
            .record(AuditRecord {
                actor_id: None,
                actor_username: Some("alice".into()),
                method: "DELETE".into(),
                path: "/users/u1".into(),
                status: 200,
                latency_ms: 1,
                ip: None,
            })
            .await
            .unwrap();
        store
            .record(AuditRecord {
                actor_id: None,
                actor_username: Some("bob".into()),
                method: "PUT".into(),
                path: "/biz-config".into(),
                status: 500,
                latency_ms: 2,
                ip: None,
            })
            .await
            .unwrap();
        // record 只能写 now()，"上周"这条直接插，用来验时间边界
        sqlx::query(
            "insert into audit_log (actor_username, method, path, status, latency_ms, created_at) \
             values ('carol', 'POST', '/uploads', 404, 3, now() - interval '7 days')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let (list, total) = store
            .page(
                &AuditFilter {
                    actor: Some("ALI".into()),
                    ..f()
                },
                1,
                10,
            )
            .await
            .unwrap();
        assert_eq!((total, list.len()), (1, 1), "操作人子串不分大小写");
        assert_eq!(list[0].actor_username.as_deref(), Some("alice"));

        assert_eq!(
            store
                .page(
                    &AuditFilter {
                        method: Some("PUT".into()),
                        ..f()
                    },
                    1,
                    10
                )
                .await
                .unwrap()
                .1,
            1,
            "方法精确匹配"
        );
        assert_eq!(
            store
                .page(
                    &AuditFilter {
                        path: Some("user".into()),
                        ..f()
                    },
                    1,
                    10
                )
                .await
                .unwrap()
                .1,
            1,
            "路径子串"
        );
        assert_eq!(
            store
                .page(
                    &AuditFilter {
                        actor: Some("alice%".into()),
                        ..f()
                    },
                    1,
                    10
                )
                .await
                .unwrap()
                .1,
            0,
            "LIKE 元字符必须转义成字面量"
        );
        assert_eq!(
            store
                .page(
                    &AuditFilter {
                        actor: Some("alice".into()),
                        method: Some("POST".into()),
                        ..f()
                    },
                    1,
                    10
                )
                .await
                .unwrap()
                .1,
            0,
            "多条件 AND，total 也是过滤后的"
        );
        let (list, total) = store
            .page(
                &AuditFilter {
                    to: Some(chrono::Local::now() - chrono::TimeDelta::try_days(1).unwrap()),
                    ..f()
                },
                1,
                10,
            )
            .await
            .unwrap();
        assert_eq!(total, 1, "时间上界只看得到上周那条");
        assert_eq!(list[0].actor_username.as_deref(), Some("carol"));

        sqlx::query("delete from audit_log")
            .execute(&pool)
            .await
            .unwrap();
    }

    /// 保留期清理：只删 cutoff 之前的行、条数准确、重复调用幂等
    /// （分批 delete 的 SQL 正确性只有真库能验，内存版验的是同一套语义）
    #[tokio::test]
    #[ignore]
    async fn audit_purge_older_than() {
        let pool = test_pool().await;
        let store = PgAuditStore::new(pool.clone());
        sqlx::query("delete from audit_log")
            .execute(&pool)
            .await
            .unwrap();
        for i in 0..3i64 {
            store
                .record(AuditRecord {
                    actor_id: None,
                    actor_username: Some("admin".into()),
                    method: "PUT".into(),
                    path: format!("/p{i}"),
                    status: 200,
                    latency_ms: 1,
                    ip: None,
                })
                .await
                .unwrap();
        }
        // 两条挪到 10 天前，一条保持"刚刚"
        sqlx::query(
            "update audit_log set created_at = now() - interval '10 days' where path <> '/p2'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let cutoff = chrono::Local::now() - chrono::TimeDelta::try_days(5).unwrap();
        assert_eq!(store.purge_older_than(cutoff).await.unwrap(), 2);
        let (list, total) = store.page(&AuditFilter::default(), 1, 10).await.unwrap();
        assert_eq!(total, 1);
        assert_eq!(list[0].path, "/p2", "未到期的一条必须留下");
        assert_eq!(
            store.purge_older_than(cutoff).await.unwrap(),
            0,
            "再清一次无可删"
        );
        sqlx::query("delete from audit_log")
            .execute(&pool)
            .await
            .unwrap();
    }

    /// 0002 回归：删掉"最后编辑业务配置的用户"必须成功，引用行 updated_by 置空
    /// （旧 NO ACTION 约束下该删除必然 FK 违反 → HTTP 500，用户永远删不掉）
    #[tokio::test]
    #[ignore]
    async fn fk_updated_by_set_null() {
        let pool = test_pool().await;
        let repo = PgUserStore::new(pool.clone());
        let mut rec = new_rec();
        rec.username = format!("fk_{}", &Uuid::new_v4().simple().to_string()[..12]);
        rec.nickname = "fk 探针".into();
        rec.password_hash = hash_password("pwd12345".to_string()).await.unwrap();
        rec.roles = vec![Role::Admin];
        let id = repo.insert(rec).await.unwrap();

        let store = PgBizStore::new(pool.clone());
        let defaults = crate::config::Config::load().unwrap().1;
        store.save(&defaults, id).await.unwrap();
        let refs: i64 = sqlx::query_scalar("select count(*) from biz_config where updated_by = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            refs,
            defaults.sections().len() as i64,
            "save 应把每个 section 行的 updated_by 都指向探针账号"
        );

        assert!(repo.remove(id).await.unwrap(), "被引用用户必须可删除");
        let left: i64 = sqlx::query_scalar("select count(*) from biz_config where updated_by = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 0, "on delete set null 应清空引用");
    }

    #[tokio::test]
    #[ignore]
    async fn user_repo_roundtrip() {
        let pool = test_pool().await;
        let repo = PgUserStore::new(pool.clone());

        // 种子仅空表写入（回归：删掉的种子账号重启不复活）
        sqlx::query("delete from users")
            .execute(&pool)
            .await
            .unwrap();
        seed_users(&pool).await.unwrap();
        seed_users(&pool).await.unwrap(); // 二次调用表非空，跳过即可
        sqlx::query("delete from users where username = 'viewer'")
            .execute(&pool)
            .await
            .unwrap();
        seed_users(&pool).await.unwrap();
        assert!(
            repo.find_by_username("viewer").await.unwrap().is_none(),
            "非空表 seed 必须跳过，不得复活已删种子账号"
        );
        sqlx::query("delete from users")
            .execute(&pool)
            .await
            .unwrap();
        seed_users(&pool).await.unwrap(); // 还原种子账号供开发库使用

        assert!(
            repo.verify_login("admin", "admin123")
                .await
                .unwrap()
                .is_some()
        );
        assert!(repo.verify_login("admin", "bad").await.unwrap().is_none());

        let uname = format!("t_{}", &Uuid::new_v4().simple().to_string()[..16]);
        let mut rec = new_rec();
        rec.username = uname.clone();
        rec.nickname = "测试号".into();
        rec.password_hash = hash_password("pwd12345".to_string()).await.unwrap();
        rec.roles = vec![Role::Admin];
        let id = repo.insert(rec).await.unwrap();

        let mut dup = new_rec();
        dup.username = uname.clone();
        dup.roles = vec![Role::Viewer];
        assert!(matches!(repo.insert(dup).await, Err(AppError::Conflict(_))));

        let (list, total) = repo.page(&uname, 1, 10, true).await.unwrap();
        assert_eq!(total, 1);
        assert_eq!(list[0].roles, vec![Role::Admin]);

        // 非法角色码进不了库（CHECK 约束）
        let bad = sqlx::query(
            "insert into users (username, nickname, password_hash, roles) \
                               values ('__chk__', 'x', 'x', array['nope']::text[])",
        )
        .execute(&pool)
        .await;
        assert!(bad.is_err(), "CHECK 必须拒绝未知角色码");

        repo.update_profile(id, "改名", &[Role::Viewer], 0)
            .await
            .unwrap();
        let r = repo.find_by_id(id).await.unwrap().unwrap();
        assert_eq!((r.nickname.as_str(), r.status), ("改名", 0));
        assert_eq!(r.roles, vec![Role::Viewer]);

        repo.update_password(id, &hash_password("newpwd1".to_string()).await.unwrap())
            .await
            .unwrap();
        assert!(
            repo.verify_login(&uname, "newpwd1")
                .await
                .unwrap()
                .is_some()
        );

        assert!(repo.remove(id).await.unwrap());
        assert!(!repo.remove(id).await.unwrap());
        sqlx::query("delete from users where username = '__chk__'")
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore]
    async fn biz_store_load_save() {
        let pool = test_pool().await;
        seed_users(&pool).await.unwrap(); // updated_by FK 需要 admin 存在
        let store = PgBizStore::new(pool.clone());
        let defaults = crate::config::Config::load().unwrap().1;
        // 缺行补插：清表后 load 应写入 YAML 默认值
        sqlx::query("delete from biz_config")
            .execute(&pool)
            .await
            .unwrap();
        let cfg = store.load(&defaults).await.unwrap();
        assert_eq!(cfg.pagination.default_size, 20);
        let seeded: i64 = sqlx::query_scalar("select count(*) from biz_config")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            seeded,
            defaults.sections().len() as i64,
            "补插必须写回全部 section 行"
        );

        // updated_by 有 FK：必须用真实用户 id
        let admin_id: Uuid = sqlx::query_scalar("select id from users where username = 'admin'")
            .fetch_one(&pool)
            .await
            .unwrap();
        let mut edited = cfg.clone();
        edited.site.name = "改名测试".into();
        edited.pagination.max_size = 55;
        store.save(&edited, admin_id).await.unwrap();
        let back = store.load(&defaults).await.unwrap();
        assert_eq!(back.site.name, "改名测试");
        assert_eq!(back.pagination.max_size, 55);

        // 未知 section 行：忽略不炸
        sqlx::query("insert into biz_config (key, value) values ('future', '{}')")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(store.load(&defaults).await.unwrap().site.name, "改名测试");
        // section JSON 字段不完整：报错（无静默回落）
        sqlx::query("update biz_config set value = '{\"name\":\"x\",\"short_name\":\"y\",\"bogus\":1}' where key = 'site'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(store.load(&defaults).await.is_err());

        // 还原开发库默认态
        sqlx::query("delete from biz_config")
            .execute(&pool)
            .await
            .unwrap();
        store.load(&defaults).await.unwrap();
    }
}
