# 数据库设计

> PostgreSQL 17+ + sqlx 0.9（runtime 查询 + `sqlx migrate`），选型依据见 [TECH.md](TECH.md)。
> 状态：已实现（`server/migrations/0001_init.sql` + `server/src/repo/pg.rs`），开发环境用本机 brew PostgreSQL 17。

## 1. 范围

本期只落两张表：`users`（业务实体）与 `biz_config`（业务共享配置，前端可编辑的持久化载体）。角色仍是代码级枚举（[AUTH.md](AUTH.md)），**不建 roles 表**——角色字典接口继续由 `Role::ALL` 生成，避免代码与库两套事实源。

## 2. 连接与启动时序

```
compose 起 PG → 连接池(PgPool, max 10) → sqlx::migrate!() → 种子写入(幂等) → 加载 BizConfig(见 §4) → 挂路由
```

- 连接串：`RTP_DATABASE_URL`（并入现有 `RTP_*` 运行时配置），例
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
- 分页排序按 `created_at desc, id`（id 做 tiebreaker 保证翻页稳定）。
- 骨架数据量小，不建额外索引；`username` 唯一约束自带 btree。

```sql
create table biz_config (
  key        text primary key,            -- 'site' | 'pagination' | 'password'
  value      jsonb not null,              -- 对应 section 的 JSON，字段见 API.md
  updated_at timestamptz not null default now(),
  updated_by uuid references users (id)   -- UI 编辑人；迁移种子为 NULL
);

-- 默认值随建表写入（DB 创建即有默认配置，无 env/文件层）
insert into biz_config (key, value) values
  ('site',       '{"name":"rtemp 后台管理","short_name":"rtemp"}'),
  ('pagination', '{"default_size":20,"max_size":100}'),
  ('password',   '{"max_len":64,"min_len":6}');
-- 键序与 serde_json 序列化一致（Value 为 BTreeMap，字典序），单测按字面断言
```

要点（一行一 section 的 KV-jsonb，而非单行宽表/一列一字段）：

- **加业务参数零迁移**：新 section = 新行；section 内加字段 = JSON 新键，反序列化缺键回落 `BizConfig` 内置默认（`#[serde(default)]` 已具备）。
- `value` 存**全量 section**（读-改-写整段 upsert），不做键级 merge，避免部分写入的半套配置。
- UI 编辑记录 `updated_by`，排查"谁改的"够用；完整审计另表规划，不混进配置表。

## 4. 业务配置加载：DB 唯一事实源，无 env/文件层

```
启动：读 biz_config 三行 → 反序列化（缺键回落 Rust Default）→ Arc<BizConfig>
     缺行（如手工删过）→ 按 Rust Default 补插（ON CONFLICT DO NOTHING）
编辑：PUT /api/biz-config → 校验 → 整段 upsert → 换内存 Arc，即时生效
```

- 默认值的唯一部署点 = **迁移建表时的 INSERT 种子**；`BIZ_*` env 与 `config/biz.toml` 已删除，配置只有一个来源、一个编辑入口（UI）。
- 迁移种子与 `BizConfig::default()`（缺键回落用）必须一致，由单测断言（解析 0001_init.sql 中的种子值比对），改默认值只改一处会立刻红。
- 恢复出厂：删对应行（或整表）后重启，按 `BizConfig::default()` 补插。

## 5. 种子数据（Rust 启动期，非 SQL）

- `users`：admin/viewer 两账号 `insert ... on conflict (username) do nothing`。argon2 哈希必须进程内计算（PHC 串含随机盐），SQL 里写死哈希会把演示口令固化进迁移文件。
- `biz_config`：默认值已在迁移内 INSERT（§3）；启动仅做缺行补插兜底。

## 6. 仓储接缝（对齐现有代码）

```
repo/user.rs   trait UserRepo (async_trait)   ← 现 UserStore 方法签名平移
               ├── PgUserStore   （sqlx runtime 查询，运行态）
               └── MemUserStore  （现 UserStore 改名，单测/无库开发用）
repo/biz.rs    PgBizConfigRepo: load_sections() / upsert_section(key, value, by)
```

- trait 为 async（`async_trait`），方法语义内存/PG 两实现一致（含排序、冲突转 40900）；`AppState.users: Arc<dyn UserRepo>`。
- 运行形态 `--features memory-store` 可切回内存（默认 postgres）；单测常跑内存版，CI 不依赖容器。
- SQL 全部 `sqlx::query` + `Row` 映射（TECH.md 既定：构建期不要求数据库在线），不引入 `query!` 宏。

## 7. 开发环境（本机 brew，无容器）

```bash
brew install postgresql@17 && brew services start postgresql@17
psql -d postgres -c "create role rtemp login password 'rtemp123' createdb" \
  -c "create database rtemp owner rtemp"
```

集成测试（`cargo test -- --ignored`）需 `RTP_TEST_DATABASE_URL` 指向开发库，
用后表内数据会被重置，勿指向生产。

## 8. 明确不做（防过度设计）

- 业务配置的 env/文件覆盖层——已删除，默认值随迁移落库，UI 是唯一编辑入口。
- roles/permissions 表、动态角色——AUTH.md 既定代码级枚举。
- 审计日志表——有真实需求再加 `audit_logs`，`updated_by` 先顶。
- 软删除、乐观锁——后台模版单管理员写路径，唯一约束 + 整段 upsert 足够。
- 连接池调优、读写分离——参数写死默认值，留 env 钩子即可。
