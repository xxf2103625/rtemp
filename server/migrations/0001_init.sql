-- 初始结构（设计见 docs/DB.md §3）。
-- 只建表不放种子：业务配置默认值唯一入口是 config/default.yaml 的 biz 段，
-- 启动时对缺失行补插（docs/DB.md §4）。
--
-- 这里只有一个文件是刻意的：0002~0004 都是"上线前的返工"（改一条外键动作、
-- 补一张表、补一个索引），对全新数据库来说只是三次空转，对读代码的人则是三段
-- 本来可以一次写对的历史。模版还没对外部署过，所以直接合并；**已经跑过旧迁移的
-- 库要重建**（`_sqlx_migrations` 里记着 0001~0004 的校验和，合并后 0001 变了、
-- 2~4 消失，sqlx 会拒绝启动），开发库重建办法见 docs/USAGE.md §1。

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

-- 分页排序索引：缺它时 `order by created_at desc, id desc` 走全表排序，
-- 实测 20 万行 `Sort Method: external merge  Disk: 2544kB`（排序落盘）、深翻页 51ms；
-- 建索引后同一查询走 index scan，排序消失。
create index users_created_at_idx on users (created_at desc, id desc);

create table biz_config (
  key        text primary key,            -- 'site' | 'pagination' | 'password' | 'audit'
  value      jsonb not null,              -- 对应 section 的 JSON，字段见 docs/API.md
  updated_at timestamptz not null default now(),
  -- 编辑人属追溯信息：`on delete set null` 而不是默认的 NO ACTION。用 NO ACTION 时，
  -- 删掉"最后编辑过业务配置的那个用户"必然 FK 违反 → HTTP 500，而且那个用户永远
  -- 删不掉（保存业务配置会把三行 updated_by 全刷成操作人）。
  updated_by uuid references users (id) on delete set null   -- UI 编辑人；启动补插为 NULL
);

-- 审计日志（docs/DB.md §9）。opt-in：只有挂了 audit_layer 的接口写入，非全局拦截。
-- actor_username 是操作人快照：账号删除后（actor_id 置空）日志仍可读、可追溯。
create table audit_log (
  id bigserial primary key,
  created_at timestamptz not null default now(),
  actor_id uuid references users (id) on delete set null,
  actor_username text,
  method text not null,
  path text not null,
  status int not null,          -- HTTP 状态码
  latency_ms bigint not null,
  ip text
);

-- 倒序翻页（最新在前）；id desc 做同一时刻的 tiebreaker
create index audit_log_created_at_idx on audit_log (created_at desc, id desc);
