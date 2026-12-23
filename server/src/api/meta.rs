use std::collections::HashMap;

use axum::Json;
use axum::extract::{Extension, State};
use chrono::{Local, NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth::Role;
use crate::auth::guard::AuthUser;
use crate::error::{AppError, AppResult};
use crate::extract::{Query, Resp};
use crate::respond::ok;
use crate::state::AppState;

/// 角色字典由枚举生成，与鉴权同源（docs/AUTH.md §1）
pub async fn roles() -> AppResult<Json<serde_json::Value>> {
    ok(json!(
        Role::ALL
            .iter()
            .map(|r| json!({ "code": r.code(), "name": r.name() }))
            .collect::<Vec<_>>()
    ))
}

pub async fn summary(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> AppResult<Json<serde_json::Value>> {
    // version 从公开 /api/health 移入鉴权面（指纹面收敛）
    ok(json!({
        "user_total": state.users.total().await?,
        "version": env!("CARGO_PKG_VERSION"),
        "default_password_in_use": uses_default_password(&state, &user.username).await?,
    }))
}

/// 趋势窗口天数：默认 7，合法 1~30。上限 30 是"折线图够用"与"不引预聚合表"的分界，
/// 再长的窗口该走离线统计，而不是每次加载仪表盘都扫全表分组。
const TREND_DAYS_DEFAULT: u32 = 7;
const TREND_DAYS_MIN: u32 = 1;
const TREND_DAYS_MAX: u32 = 30;

#[derive(Debug, Deserialize)]
pub(crate) struct TrendQuery {
    /// 统计窗口（含今天），缺省 7；越界 → 40000
    days: Option<u32>,
}

#[derive(Serialize)]
struct TrendDay {
    /// `YYYY-MM-DD`（UTC 日历日）
    date: String,
    new_users: u32,
    events: u32,
}

/// GET /api/dashboard/trend?days=7：近 N 天（含今天）的每日新增用户数与每日审计
/// 事件数，仪表盘折线图用。仓储只返回有数据的日（升序、缺日不补），连续窗口与补 0
/// 在这里做——两条数据源的日期轴必须完全对齐，否则前端画出来是两条错位的线。
pub async fn trend(
    State(state): State<AppState>,
    Query(q): Query<TrendQuery>,
) -> AppResult<Resp<serde_json::Value>> {
    let days = q.days.unwrap_or(TREND_DAYS_DEFAULT);
    if !(TREND_DAYS_MIN..=TREND_DAYS_MAX).contains(&days) {
        return Err(AppError::BadRequest(format!(
            "天数需为 {TREND_DAYS_MIN}~{TREND_DAYS_MAX}"
        )));
    }
    // "今天"按服务端进程时区算（部署时 TZ 设成业务要看的时区）：库里存的是瞬时，
    // 只有"算哪天"这一步用到时区，所以 DateTime<Local> 的 date_naive() 就是答案。
    let today = crate::repo::trend_date(Local::now());
    // 窗口起点取"最早那天"的本地零点，不是 `now - N*24h`：后者会切掉首日零点之后的
    // 数据，图上第一天的点数会跟着请求时刻漂。
    let first = today
        .checked_sub_days(chrono::Days::new(u64::from(days) - 1))
        .expect("窗口至多 30 天，日期下溢不可能");
    let since = crate::repo::local_day_bound(first, false);

    let (new_users, events) = tokio::join!(
        state.users.daily_new_since(since),
        state.audit.daily_events_since(since)
    );
    let new_users: HashMap<NaiveDate, u32> = new_users?.into_iter().collect();
    let events: HashMap<NaiveDate, u32> = events?.into_iter().collect();

    let mut list = Vec::with_capacity(days as usize);
    let mut day = first;
    for _ in 0..days {
        list.push(TrendDay {
            date: day.format("%Y-%m-%d").to_string(),
            new_users: new_users.get(&day).copied().unwrap_or(0),
            events: events.get(&day).copied().unwrap_or(0),
        });
        day += TimeDelta::days(1);
    }
    ok(json!({ "days": list }))
}

/// 当前账号是否还在用出厂默认口令（部署检查单里"种子账号密码已改"的运行时兜底）。
///
/// 只能拿种子明文去验当前哈希（argon2 加盐，哈希之间没法直接比）：一次校验
/// 约 20 ms，只在仪表盘加载时跑，比"上线忘了改密码被默认口令进门"便宜。
/// 用户名不在种子里（自建账号、或种子账号已改名）直接 false，不花这次校验。
async fn uses_default_password(state: &AppState, username: &str) -> AppResult<bool> {
    let Some((_, seed_password, _, _)) = crate::repo::SEED_ACCOUNTS
        .iter()
        .find(|(u, ..)| *u == username)
    else {
        return Ok(false);
    };
    let Some(rec) = state.users.find_by_username(username).await? else {
        return Ok(false); // token 有效但账号刚被删：下面 /auth/me 会先把它踢下线
    };
    crate::repo::verify_password(seed_password.to_string(), rec.password_hash).await
}
