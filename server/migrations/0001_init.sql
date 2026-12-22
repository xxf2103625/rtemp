-- 初始结构（设计见 docs/DB.md §3）。
-- 只建表不放种子：业务配置默认值唯一入口是 config/default.yaml 的 biz 段，
-- 启动时对缺失行补插（docs/DB.md §4）。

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
  updated_by uuid references users (id)   -- UI 编辑人；启动补插为 NULL
);
