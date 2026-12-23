# 数据库设计

> PostgreSQL 17+ + sqlx 0.9（runtime 查询 + `sqlx migrate`），选型依据见 [TECH.md](TECH.md)。
> 状态：已实现（`server/migrations/0001_init.sql` + `server/src/repo/pg.rs`），开发环境用本机 brew PostgreSQL 17。
> 迁移只有 `0001` 一个文件：上线前的三次返工（外键动作、审计表、排序索引）已合并进去，
> 旧库需重建一次（USAGE.md §1）。

## 1. 范围

本期只落两张表：`users`（业务实体）与 `biz_config`（业务共享配置，前端可编辑的持久化载体）。角色仍是代码级枚举（[AUTH.md](AUTH.md)），**不建 roles 表**——角色字典接口继续由 `Role::ALL` 生成，避免代码与库两套事实源。

## 2. 连接与启动时序

```
读 config/default.yaml（runtime + biz 两段默认值，RTP_* env 覆盖 runtime）
  → 连接池(PgPool, max_connections 取 runtime.db_max_connections) → sqlx::migrate!() → 用户种子(幂等)
  → 业务配置加载：缺行按 YAML biz 段补插(见 §4) → 挂路由
```

- 连接串：YAML `runtime.database_url`，`RTP_DATABASE_URL` env 可覆盖，例
  `postgres://rtemp:rtemp123@localhost:5432/rtemp`。
- 启动失败即退出（配置错误不降级跑）。

## 3. 表结构（migrations/0001_init.sql）

```sql
create extension if not exists pgcrypto;  -- gen_random_uuid()

create table users (
  id            uuid primary key default gen_random_uuid(),
  username      text not null unique,
  nickname      text not null,
  avatar        text,
  password_hash text not null,            -- argon2 PHC 串
  status        smallint not null default 1 check (status in (0, 1)),
  roles         text[] not null default '{}'
                check (roles <> '{}'
                       and roles <@ array['super_admin','admin','viewer']::text[]),
  created_at    timestamptz not null default now(),
  updated_at    timestamptz not null default now()
);
```

要点：

- `roles text[]`：角色是枚举不是表，数组列 + `<@` CHECK 做库级兜底，应用层 `Role::parse` 仍是唯一校验入口。改角色枚举时 CHECK 里的取值域要同步迁移（0002 起用 `add constraint` 重建）。
- 唯一约束兜底并发创建：sqlx 捕获 `23505` → `40900 用户名已存在`（替代内存版的先查后插）。
- 分页排序按 `created_at desc, id desc`（id 做 tiebreaker 保证翻页稳定，两实现一致）。
- 索引只有两个：`username` 唯一约束自带 btree；`users_created_at_idx (created_at desc, id desc)`（0004）服务分页排序——缺它时 20 万行实测 `Sort Method: external merge  Disk: 2544kB`（排序落盘、深翻页 51ms），建后走 index scan。其余一律不预建，等真实慢查询出现再加。

```sql
create table biz_config (
  key        text primary key,            -- 'site' | 'pagination' | 'password'
  value      jsonb not null,              -- 对应 section 的 JSON，字段见 API.md
  updated_at timestamptz not null default now(),
  updated_by uuid references users (id) on delete set null  -- UI 编辑人；启动补插为 NULL
);
-- 迁移只建表不放种子：默认值唯一入口是 config/default.yaml 的 biz 段（§4）
```

要点（一行一 section 的 KV-jsonb，而非单行宽表/一列一字段）：

- **加业务参数零迁移**：新 section = 新行（YAML 加段即自动补插）；section 内加字段 = JSON 新键，但**字段必须完整**（无 `serde(default)`，缺/多字段反序列化即报错）。字段演进后存量行缺新键 → 启动报错退出（错误信息带恢复指引），**删该行重启按 YAML 补插**——此时 UI 还起不来，"UI 重存一次"只适用于字段未变的场景。
- `value` 存**全量 section**（读-改-写整段 upsert，单事务），不做键级 merge，避免部分写入的半套配置。
- UI 编辑记录 `updated_by`，排查"谁改的"够用；完整审计另表规划，不混进配置表。外键 `on delete set null`（0002）：`save` 把每个 section 行的 `updated_by` 全刷成操作人，若沿用 NO ACTION，删掉"最后编辑过配置的用户"必然 FK 违反 → 500 且永远删不掉。

### 时间类型：列 `timestamptz`，Rust 侧 `DateTime<Local>`

- **列一律 `timestamptz`**：PG 存的是瞬时（微秒数，不带时区名），显示时才按会话 `TimeZone` 折算；`timestamp`（不带 tz）会把"没有时区"这件事写进数据里，跨时区部署直接错位，不用。
- **Rust 侧一律 `chrono::DateTime<Local>`**（`UserRec` / `AuditEntry` / `AuditFilter` / 保留期 cutoff / 趋势窗口）。sqlx 0.9 对 `DateTime<Tz: TimeZone>` 的 `Type`/`Encode` 是泛型实现、`Decode` 只给了 `Utc` / `Local` / `FixedOffset` 三种（见 `sqlx-postgres/src/types/chrono/datetime.rs`），三者都映射 `timestamptz`，编解码时都折成同一个瞬时。选 `Local` 而不是 `Utc` 的理由只有一个：**"哪一天"跟着服务端进程时区走**，`date_naive()` 直接就是业务要看的日历日，不需要在每处查询里手写偏移。
- **进程时区由部署决定**：`TZ` 环境变量或 `/etc/localtime`（本机就是 `CST+0800`；容器里 `TZ=Asia/Shanghai`）。同一个二进制换 TZ 重启，趋势图与审计裸日期筛选的口径一起变，数据本身不动。
- **序列化**：`DateTime<Local>` 的 serde 输出是带偏移的 RFC3339（`2026-12-23T16:30:00.123+08:00`），前端 `dayjs` 直接解析并按浏览器时区显示；JWT 的 `iat`/`exp` 仍是 epoch 秒（`Utc::now().timestamp()`），那是瞬时不是日历，不参与本条约定。
- **口径集中在一处**：`repo::trend_date`（分桶）与 `repo::local_day_bound`（裸日期区间），PG 侧把当前偏移当参数喂进 SQL（`pg::daily_counts` 的 `make_interval`），不依赖数据库 tzdata。夏令时地区在切换日附近会有一小时的边界误差，要精确到命名时区见 TODO.md「命名时区支持」。

## 4. 业务配置加载：DB 唯一事实源，YAML 只提供默认值

```
启动：读 biz_config 行 → 反序列化（字段必须完整，缺/多字段报错）→ Arc<BizConfig>
     缺行（首启/手工删过）→ 按 config/default.yaml 的 biz 段补插（ON CONFLICT DO NOTHING）
编辑：PUT /api/biz-config → 校验 → 整段 upsert → 换内存 Arc，即时生效
```

- **默认值唯一入口 = `config/default.yaml` 的 `biz` 段**（部署人员手动修改）：只在表缺对应行时写入；行存在后改 YAML 不影响运行值——已有库改值走 UI。
- 无 env 覆盖层、无 Rust `Default` 回落：YAML / DB 行字段不完整直接启动报错，杜绝静默半套配置。
- 启动加载后对合并结果整体 `validate()`（YAML 默认值同样在加载时校验）：手工 SQL 改坏的库启动即红，不带病服务。
- 恢复出厂：删对应行（或整表）后重启，按 YAML 补插。
- **多副本**：`SharedBiz` 是进程内热替换，A 副本保存不会自动刷新 B 副本（B 重启才收敛），且 B 上的一次保存会整段覆盖 A 的改动（无乐观锁，§8）。模版按单实例设计；多副本需保证单写或接受收敛窗口。

## 5. 种子数据（Rust 启动期，非 SQL）

- `users`：admin/viewer 两账号 `insert ... on conflict (username) do nothing`。argon2 哈希必须进程内计算（PHC 串含随机盐），SQL 里写死哈希会把演示口令固化进迁移文件。种子与新建用户都从内置卡通头像集（`web/public/avatars`，12 个 Twemoji 动物/风景/元素 SVG，非真人）随机分配一个 `avatar`（`random_avatar()`，uuid 字节取模）；同源路径满足 CSP `img-src 'self'`。
- `biz_config`：迁移不写行；启动按 YAML `biz` 段缺行补插（§4），补插行 `updated_by` 为 NULL。

## 6. 仓储接缝（对齐现有代码）

```
repo/mod.rs    trait UserRepo / BizStore (async_trait)
repo/pg.rs     ├── PgUserStore / PgBizStore（sqlx runtime 查询，运行态）
repo/memory.rs └── MemUserStore / MemBizStore（单测 / --features memory-store）
BizStore::load(defaults) 的 defaults 即 YAML biz 段，由 main 传入。
```

- trait 为 async（`async_trait`），方法语义内存/PG 两实现一致（含排序、冲突转 40900）；`AppState.users: Arc<dyn UserRepo>`。
- 运行形态 `--features memory-store` 可切回内存（默认 postgres）；单测常跑内存版，无需数据库即可运行。
- SQL 全部 `sqlx::query` + `Row` 映射（TECH.md 既定：构建期不要求数据库在线），不引入 `query!` 宏。

## 7. 开发环境（本机 brew，无容器）

```bash
brew install postgresql@17 && brew services start postgresql@17
psql -d postgres -c "create role rtemp login password 'rtemp123' createdb" \
  -c "create database rtemp owner rtemp"
```

集成测试需 `RTP_TEST_DATABASE_URL` 指向开发库，用后表内数据会被重置，勿指向生产：

```bash
cd server && RTP_TEST_DATABASE_URL=postgres://rtemp:rtemp123@localhost:5432/rtemp \
  cargo test -- --ignored --test-threads=1
```

`--test-threads=1` 是必须的，不是保险：这些测试共用同一张 `audit_log` / `biz_config`，
开头就 `delete from audit_log`，并行跑会互相抹掉对方刚插的行（表现为条数断言对不上，
跟业务代码无关）。

## 8. 明确不做（防过度设计）

- 业务配置的 env 覆盖层——已删除；YAML 只供默认值（缺行时），运行期唯一编辑入口是 UI。
- roles/permissions 表、动态角色——AUTH.md 既定代码级枚举。
- 软删除、乐观锁——后台模版单管理员写路径，唯一约束 + 整段 upsert 足够。
- 读写分离、多库路由——单实例单库假设不变；池上限已可配（`runtime.db_max_connections` + `RTP_DB_MAX_CONNECTIONS`），`acquire_timeout` 5s / `max_lifetime` 30min / `idle_timeout` 5min 是常量（`main.rs`），单条 SQL 的上限走 `runtime.db_statement_timeout_secs`。

## 9. 审计日志（opt-in，表在 §3 的 `0001_init.sql` 里）

不是全局拦截：**只有显式挂了 `audit_layer` 的接口才写审计**。在 `api/mod.rs` 给某个 MethodRouter 加 `.layer(audit_layer)` 即开启，去掉即关——默认不审计任何接口，按需手动加。

- 表 `audit_log`：`actor_id`（FK users `on delete set null`）+ `actor_username`（操作人快照，删号后日志仍可读）、`method`、`path`（路由路径，nest 已剥 `/api` 前缀）、`status`（HTTP 状态码）、`latency_ms`、`ip`。索引 `(created_at desc, id desc)` 供倒序翻页。
- **写入是 fire-and-forget**：响应算完后 `tokio::spawn` 插入，不占客户端等待时间（实测本地 ~2ms，跨网络按 RTT 放大）。代价是进程被强杀/优雅停机时未完成的写入可能丢最后几条——审计本就低频，换每请求少一次 RTT 值。要"零丢失"就把 `audit_layer` 里的 spawn 改回 `await`。
- 记录点 `api/audit.rs::audit_layer`：响应返回后写一条，**失败请求也记**（审计看"谁试过什么"，不只成功）；写失败只 warn，绝不影响业务响应。
- 层序：`audit_layer` 必须挂在 `auth_layer` 之内（读 `AuthUser` 扩展位）；对具体接口 `put(h).layer(audit_layer)` 天然满足（route 层比 nest 的 auth 更靠内）。
- 模版默认给三个示例：`PUT /biz-config`、`DELETE /users/{id}`、`PUT /auth/password`；按需在 `api/mod.rs` 增删。
- 查询 `GET /api/audit-logs`（admin+，倒序分页）。
- **保留期清理**（`src/retain.rs`）：保留天数是业务配置 `audit.retention_days`（超级管理员在「系统管理 → 业务配置」改，落 `biz_config` 表）。`0` = 永久保留（出厂默认，老库升级不会突然删历史）；`>0` 删 `now() - days` 之前的行。任务每小时 tick 一次并现读配置（改完不用重启，最长一小时生效），`tokio::interval` 首 tick 立即触发所以重启后马上清一次。分批删（每批 5000、单轮上限 100 万行）避免长事务持锁挡住新审计插入；清理幂等，进程中途被杀下次接着删。

## 10. 备份与恢复

**要备份的是三样，缺一不可**，最容易漏的是第二样：

| 东西 | 在哪 | 漏了会怎样 |
| --- | --- | --- |
| 数据库 | PG 库（用户、角色、`biz_config`、`audit_log`） | 账号与业务配置全没 |
| 上传件 | `runtime.upload_dir`（默认 `server/data/uploads/`，头像，UUID 文件名） | **库里 `users.avatar` 还指着文件，文件没了** → 头像全裂。文件不在库里，pg_dump 备份不到它 |
| 配置 | `RTP_*` env / `config/default.yaml`，尤其 `RTP_JWT_SECRET` | 数据不丢，但所有已签发 token 验签失败，所有人重登 |

### 备份

```bash
# 库：自定义压缩格式（可并行恢复、可单独恢复某张表）
pg_dump -Fc -f rtemp-$(date +%F).dump postgres://rtemp:rtemp123@localhost:5432/rtemp
# 上传件：只同步新增
rsync -a server/data/uploads/ /backup/rtemp/uploads-$(date +%F)/
```

- **顺序：先 dump 库，再拷上传目录**。反过来会留下"库里有记录、文件没备份到"的引用，恢复出来就是裂图；先库后文件最坏只是备份里多几个还没被引用的文件。
- `pg_dump` 自带一致性快照（单事务），不需要停服；但它不锁写入，所以 dump 的时间点与 rsync 的时间点本来就不是同一刻——后台站的头像写入频率，这个误差无所谓。
- 备份文件自己也要轮转，否则一年就是几百份：`find /backup/rtemp -name 'rtemp-*.dump' -mtime +14 -delete`。挂 cron 或 systemd timer 都是一行命令的事。
- 审计表可能是最大的那张（出厂 `audit.retention_days: 0` 是永久保留，见 §9）。备份吃紧就先定保留期，而不是去调压缩级别。

### 恢复

```bash
createdb rtemp postgres://rtemp:rtemp123@localhost:5432/rtemp
pg_restore --no-owner -d postgres://rtemp:rtemp123@localhost:5432/rtemp rtemp-2026-12-23.dump
# 上传件放回 runtime.upload_dir 指的目录（默认相对启动目录的 ./data/uploads）
```

- `--no-owner` 基本是必须的：dump 里记的是备份时那个 PG 角色名，换实例多半没有同名角色，不带就一路报错。
- **恢复后不要手动改表**：服务启动会自己跑 `sqlx::migrate!()`（§2 的时序），迁移幂等；手动补列只会让 `_sqlx_migrations` 的版本号对不上，下次启动直接炸。
- 恢复完的三条验收：`select count(*) from users;` 与 `select count(*) from audit_log;` 跟备份前对得上；`GET /api/ready` 返回 `code:0`；用一个备份前就知道存在的账号登录一次（能登录 = 密码哈希与密钥都还在正确状态）。
- 恢复到空新库时 `biz_config` 的值会随 dump 一起回来（库是事实源，YAML 的 `biz` 段只在缺行时补插，§4）——别指望"改 YAML 就能改回默认"。

### 密钥不是备份，是另一件事

`RTP_JWT_SECRET` 不在库里。换掉它不影响任何数据，但所有已签发的 token 立刻验签失败（前端跳登录页）。备份脚本里要带上它（或从部署平台注入），但别跟 dump 放在同一个可读位置。
