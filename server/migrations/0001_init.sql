-- 初始结构 + 种子（设计见 docs/DB.md §3）
-- biz_config 种子 JSON 必须与 BizConfig::default() 序列化一致，单测断言
-- （biz_config::tests::migration_seed_matches_defaults）。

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

create table biz_config (
  key        text primary key,            -- 'site' | 'pagination' | 'password'
  value      jsonb not null,              -- 对应 section 的 JSON，字段见 docs/API.md
  updated_at timestamptz not null default now(),
  updated_by uuid references users (id)   -- UI 编辑人；迁移种子为 NULL
);

-- 默认值随建表写入：DB 是业务配置唯一事实源，无 env/文件层（docs/DB.md §4）
insert into biz_config (key, value) values
  ('site',       '{"name":"rtemp 后台管理","short_name":"rtemp"}'),
  ('pagination', '{"default_size":20,"max_size":100}'),
  ('password',   '{"max_len":64,"min_len":6}');
