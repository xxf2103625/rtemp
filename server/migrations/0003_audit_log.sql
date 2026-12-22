-- 审计日志（docs/DB.md §9）。opt-in：仅挂了 audit_layer 的接口写入，非全局拦截。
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

create index audit_log_created_at_idx on audit_log (created_at desc, id desc);
