//! 仓储接缝（docs/DB.md §6）：`UserRepo` / `BizStore` trait + 两套实现。
//! - `pg`：sqlx runtime 查询，运行态默认。
//! - `memory`：进程内实现，单测与 `--features memory-store` 无库开发用。

// 默认运行态只用 PG；memory-store 下 pg 仅单测编译
#[cfg(any(test, feature = "memory-store"))]
pub(crate) mod memory;
#[cfg(any(test, not(feature = "memory-store")))]
mod pg;

#[cfg(not(feature = "memory-store"))]
pub use pg::{PgAuditStore, PgBizStore, PgUserStore, connect_pool, seed_users};

use async_trait::async_trait;
use chrono::{DateTime, Local, NaiveDate};
use uuid::Uuid;

use crate::auth::Role;
use crate::biz_config::BizConfig;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone)]
pub struct UserRec {
    pub id: Uuid,
    pub username: String,
    pub nickname: String,
    pub avatar: Option<String>,
    pub password_hash: String,
    pub roles: Vec<Role>,
    /// 1 启用 0 停用
    pub status: i8,
    pub created_at: DateTime<Local>,
    pub updated_at: DateTime<Local>,
}

pub fn new_rec() -> UserRec {
    let now = Local::now();
    UserRec {
        id: Uuid::nil(),
        username: String::new(),
        nickname: String::new(),
        avatar: None,
        password_hash: String::new(),
        roles: Vec::new(),
        status: 1,
        created_at: now,
        updated_at: now,
    }
}

/// argon2 单次 ~18ms CPU（m=19456/t=2/p=1，release 实测）。**只暴露 async 版**：
/// 阻塞成本关在 `spawn_blocking` 里，调用方无从忘记包——同步版曾让改密/建号
/// handler 占住 tokio worker，实测把无关接口的 p90 从 0.5ms 拉到 2.9ms。
pub async fn hash_password(password: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || hash_password_blocking(&password))
        .await
        .map_err(|e| AppError::Internal(e.into()))
}

/// 同步版仅供**启动期种子**与测试夹具（没有 runtime 可阻塞）；
/// 运行期一律走 [`hash_password`]。
pub(crate) fn hash_password_blocking(password: &str) -> String {
    use argon2::{Argon2, PasswordHasher};

    // argon2 0.6：内部自动生成随机 salt
    // panic 落在 spawn_blocking 里，由 JoinError 转成 50000，不会带走 worker
    Argon2::default()
        .hash_password(password.as_bytes())
        .expect("argon2 hash")
        .to_string()
}

/// 用户不存在时仍跑一次的固定哈希（真实 argon2 PHC 串，口令本身不可猜）：
/// 抹平"用户名不存在直接返回"的时间侧信道，见 verify_login 两实现。
/// 出厂种子账号：`(用户名, 默认明文口令, 昵称, 角色码)`。
/// PG 建库种子、内存夹具、以及"默认口令还没改"的提醒（`api/meta.rs`）都读这一张表——
/// 三处必须同源，否则提醒会拿着错的口令去验。
pub const SEED_ACCOUNTS: [(&str, &str, &str, &str); 2] = [
    ("admin", "admin123", "超级管理员", "super_admin"),
    ("viewer", "viewer123", "访客", "viewer"),
];

pub(crate) const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$mzGKTiy7VP/SeoYIRsnqmg$RRBzgcIUcioTQ1sfdXFBp/z+uKqAZKFb8QwJH/qcoJw";

/// 内置头像：卡通动物/风景/元素（Twemoji SVG，非真人），web/public/avatars
/// （vite 拷进 dist、由 Rust 静态托管），同源路径满足 CSP `img-src 'self'`
/// （外链头像会被 CSP 挡）。种子/新建随机分配。
pub(crate) const AVATARS: &[&str] = &[
    "/avatars/a01.svg",
    "/avatars/a02.svg",
    "/avatars/a03.svg",
    "/avatars/a04.svg",
    "/avatars/a05.svg",
    "/avatars/a06.svg",
    "/avatars/a07.svg",
    "/avatars/a08.svg",
    "/avatars/a09.svg",
    "/avatars/a10.svg",
    "/avatars/a11.svg",
    "/avatars/a12.svg",
];

/// 从 AVATARS 随机取一（uuid 字节取模，免为此引 rand crate）
pub(crate) fn random_avatar() -> String {
    let i = Uuid::new_v4().as_bytes()[0] as usize % AVATARS.len();
    AVATARS[i].to_string()
}

/// 「哪一天」的口径：**服务端进程时区**（`TZ` / `/etc/localtime`，容器里一般 `TZ=Asia/Shanghai`）。
/// 库里存的是瞬时（`timestamptz`），Rust 侧统一 `DateTime<Local>`（sqlx 对 `DateTime<Tz>` 编解码
/// 都映射到 `timestamptz`），所以 `date_naive()` 拿到的就是本地日，不需要任何换算。
/// 部署时把服务端时区设成业务要看的时区即可（USAGE §6）。
///
/// 两个实现的分桶都必须走这里：内存版直接调 [`trend_date`]，PG 版把当前偏移当参数喂进
/// SQL（`pg::daily_counts`），**改口径只能改这一处**。
pub(crate) fn trend_date(ts: DateTime<Local>) -> NaiveDate {
    ts.date_naive()
}

/// 本地日历日的边界时刻：`end_of_day=false` 给该日 00:00，`true` 给 23:59:59.999999999。
/// 趋势窗口起点和审计日志的裸日期筛选共用（`api/audit.rs::parse_bound`）。
/// 有夏令时的时区可能撞上"这个本地时刻不存在/有两个"（巴西历史上就在午夜切换）：
/// 歧义取最早那个，不存在就退回同日 UTC 零点，总之不让接口 500。
pub(crate) fn local_day_bound(day: NaiveDate, end_of_day: bool) -> DateTime<Local> {
    let naive = if end_of_day {
        day.and_hms_nano_opt(23, 59, 59, 999_999_999)
    } else {
        day.and_hms_opt(0, 0, 0)
    }
    .expect("固定时刻恒合法");
    naive
        .and_local_timezone(Local)
        .earliest()
        .unwrap_or_else(|| naive.and_utc().with_timezone(&Local))
}

/// 同 [`hash_password`]：CPU 密集的 argon2 校验跑在 `spawn_blocking` 里。
pub(crate) async fn verify_password(password: String, hash: String) -> AppResult<bool> {
    tokio::task::spawn_blocking(move || verify_password_blocking(&password, &hash))
        .await
        .map_err(|e| AppError::Internal(e.into()))
}

fn verify_password_blocking(password: &str, hash: &str) -> bool {
    use argon2::{Argon2, PasswordHash, PasswordVerifier};

    PasswordHash::new(hash)
        .map(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
        .unwrap_or(false)
}

#[async_trait]
pub trait UserRepo: Send + Sync {
    async fn find_by_username(&self, username: &str) -> AppResult<Option<UserRec>>;
    async fn find_by_id(&self, id: Uuid) -> AppResult<Option<UserRec>>;

    /// 分页查询：keyword 模糊匹配 username/nickname；
    /// `exclude_super` 隐藏 super_admin 账号（非 super 不可见，docs/API.md）。
    /// 排序 `created_at desc, id desc`（id 做 tiebreaker 保证翻页稳定，两实现一致）。
    async fn page(
        &self,
        keyword: &str,
        page: u32,
        size: u32,
        exclude_super: bool,
    ) -> AppResult<(Vec<UserRec>, u64)>;

    async fn total(&self) -> AppResult<u64>;

    /// 仪表盘趋势：`since`（含）之后按**服务端本地日历日**分组的每日新增用户数
    /// （口径见 [`trend_date`]）。日期升序、缺日不补——补 0 与窗口对齐由 handler 做，
    /// 两实现语义必须一致。
    async fn daily_new_since(&self, since: DateTime<Local>) -> AppResult<Vec<(NaiveDate, u32)>>;

    /// 用户名冲突 → 40900（DB 唯一约束 / 内存索引兜底）。
    async fn insert(&self, rec: UserRec) -> AppResult<Uuid>;

    /// 返回是否命中行（false = 账号已不存在，调用方转 404/401，不得静默成功）。
    async fn update_profile(
        &self,
        id: Uuid,
        nickname: &str,
        roles: &[Role],
        status: i8,
    ) -> AppResult<bool>;

    /// 本人自助改资料（昵称 + 头像），不碰角色/状态。返回是否命中行。
    async fn update_self_profile(
        &self,
        id: Uuid,
        nickname: &str,
        avatar: Option<&str>,
    ) -> AppResult<bool>;

    /// 返回是否命中行（false = 账号已不存在）。
    async fn update_password(&self, id: Uuid, password_hash: &str) -> AppResult<bool>;

    async fn remove(&self, id: Uuid) -> AppResult<bool>;

    /// 口令校验通过返回记录；否则 None（调用方统一报"用户名或密码错误"）。
    async fn verify_login(&self, username: &str, password: &str) -> AppResult<Option<UserRec>>;

    /// 就绪探针（`GET /api/ready`）用：探一次存储可用性。PG 走 `select 1` 并**自带超时**
    /// （连接池打满时 `acquire` 会一直等，没超时的探针只会跟着挂住，LB 看到的是探测超时
    /// 而不是明确 503）；内存实现恒 ok。
    async fn ping(&self) -> AppResult<()>;
}

#[async_trait]
pub trait BizStore: Send + Sync {
    /// 读全部 section；缺行按 `defaults`（来自 config/default.yaml 的 biz 段）
    /// 补插后返回（docs/DB.md §4）。内存实现直接返回 defaults。
    async fn load(&self, defaults: &BizConfig) -> AppResult<BizConfig>;

    /// 整段 upsert 全部 section，记录编辑人。内存实现为 no-op
    /// （生效值已由 `SharedBiz` 持有，进程内即时生效、重启丢失）。
    async fn save(&self, cfg: &BizConfig, by: Uuid) -> AppResult<()>;
}

/// 审计写入项：由 opt-in 的 `audit_layer` 采集（docs/DB.md §9）。
/// `actor_username` 是操作人快照，账号删除后日志仍可读。
pub struct AuditRecord {
    pub actor_id: Option<Uuid>,
    pub actor_username: Option<String>,
    pub method: String,
    pub path: String,
    pub status: i16,
    pub latency_ms: i64,
    pub ip: Option<String>,
}

/// 审计查询过滤条件：`None` = 该维度不限制，多个条件之间是 **AND**。
/// `actor` / `path` 不区分大小写做子串匹配，`method` 精确匹配（API 层已归一大写并校验），
/// `from` / `to` 是闭区间。两个仓储实现语义必须一致（内存版是 PG 版的行为基线）。
#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub actor: Option<String>,
    pub method: Option<String>,
    pub path: Option<String>,
    pub from: Option<DateTime<Local>>,
    pub to: Option<DateTime<Local>>,
}

/// 审计读取项（含自增 id 与时间）。
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub id: i64,
    pub created_at: DateTime<Local>,
    pub actor_id: Option<Uuid>,
    pub actor_username: Option<String>,
    pub method: String,
    pub path: String,
    pub status: i16,
    pub latency_ms: i64,
    pub ip: Option<String>,
}

/// 审计存储。只有被显式挂上 `audit_layer` 的接口才会调用 `record`（非全局）。
#[async_trait]
pub trait AuditStore: Send + Sync {
    async fn record(&self, rec: AuditRecord) -> AppResult<()>;

    /// 倒序分页（最新在前）。返回的 `total` 是**过滤后**的条数——前端拿它算页数，
    /// 若返回全表条数，翻页会翻到空页。
    async fn page(
        &self,
        filter: &AuditFilter,
        page: u32,
        size: u32,
    ) -> AppResult<(Vec<AuditEntry>, u64)>;

    /// 删除 `cutoff` 之前的行，返回删除条数（审计保留期清理，见 src/retain.rs）。
    /// `retention_days = 0`（永久保留）由调用方拦下，不会以"极大 cutoff"的形式传进来。
    async fn purge_older_than(&self, cutoff: chrono::DateTime<chrono::Local>) -> AppResult<u64>;

    /// 仪表盘趋势：`since`（含）之后按**服务端本地日历日**分组的每日审计事件数。
    /// 与 [`UserRepo::daily_new_since`] 同一套语义（本地日分桶、升序、缺日不补）。
    async fn daily_events_since(&self, since: DateTime<Local>) -> AppResult<Vec<(NaiveDate, u32)>>;
}
