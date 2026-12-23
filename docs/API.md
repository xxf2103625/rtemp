# rtemp API 契约

> axum 0.8.9（当日最新稳定版）。权限颗粒度为 role，设计见 `docs/AUTH.md`；数据落库设计见 `docs/DB.md`，本文只约定资源与接口。

## 通用约定

### 响应信封

所有接口（含错误）返回统一信封，HTTP 状态码与 code 段一致：

```json
{ "code": 0, "msg": "ok", "data": { } }
```

| code | HTTP | 含义 |
| --- | --- | --- |
| 0 | 200 | 成功 |
| 40000 | 400 | 参数校验失败（msg 为首条中文错误描述） |
| 40100 | 401 | 未认证：token 缺失 / 无效 / 过期 / 已被吊销（停用、改密、角色变更后，见 [AUTH.md](AUTH.md) §3）/ 账号停用（`/auth/me` 二次兜底） |
| 40300 | 403 | 角色权限不足 / 账号停用（登录时检查） |
| 40400 | 404 | 资源不存在 |
| 40900 | 409 | 冲突（如用户名已存在） |
| 42900 | 429 | 频率/冷静期限制（当前仅登录：同 IP 10 次/分钟；口令连错 5 次锁 15 分钟） |
| 50400 | 504 | 服务端处理超时（`runtime.request_timeout_secs`，默认 10 秒；单条 SQL 另有 `db_statement_timeout_secs` 8 秒上限，见 `src/timeout.rs`） |
| 50000 | 500 | 服务端内部错误（msg 固定"服务器开小差了"，细节只进日志） |
| 50300 | 503 | 服务未就绪——**仅就绪探针** `/api/ready` 会给出（数据库探测失败或超时） |

错误示例（`data` 恒为 `null`）：

```json
{ "code": 40100, "msg": "登录已过期，请重新登录", "data": null }
```

框架层错误同样走信封：请求体/查询参数解析失败 → 40000（`请求体格式错误` / `查询参数格式错误`，原始 rejection 只进 debug 日志）；未知 `/api/*` 路径 → 40400 `接口不存在`（不会被 SPA fallback 吞成 index.html）。

### 请求 ID

每个响应都带 `X-Request-Id`：请求头已带（上游网关已生成）就原样复用，没有才生成 UUID。同一个 id 出现在三处：

- 响应头 `X-Request-Id`；跨域时经 `Access-Control-Expose-Headers` 放行，前端脚本才读得到。
- 服务端日志的 span 上下文：`WARN http{rid=8f3c…}: rtemp_server::api::auth: login failed …`。这条请求内的所有日志（含 500 细节、审计写入失败、spawn 出去的异步写入）自动带，handler 无需传参。
- 前端错误提示尾部：`用户名或密码错误（请求 ID 8f3c…）`。

纯排障线索：不参与鉴权、不入库、不进信封。

### 认证

- `Authorization: Bearer <jwt>`，HS256，有效期 24h。
- claims 载荷：`sub`（用户 id）、`roles`（角色码数组）、`exp`、`iat`。角色直接编入 token：角色是代码级枚举、变更即重新登录生效，模版不做服务端会话表。
- 过期与缺失均返回 40100，前端拦截器统一跳登录页。

### 分页

入参 query：`page`（1 起，默认 1，封顶 1000000）、`size`（默认/上限取业务共享配置 `pagination.default_size` / `pagination.max_size`，出厂 20/100）、`keyword`（可选，模糊匹配用户名/昵称）。
返回 `data = { "list": [...], "total": 42 }`。排序 `created_at desc, id desc`（两仓储实现一致，保证翻页稳定）。

### 通用资源结构

```ts
// 角色码为 snake_case 字符串，取值域见 docs/AUTH.md 的 Role 枚举
type RoleCode = "super_admin" | "admin" | "viewer";

interface UserMe {
  id: string;            // uuid
  username: string;
  nickname: string;
  avatar: string | null; // 同源路径 /avatars/xxx.svg（内置卡通头像集，见 DB.md §5）
  roles: RoleCode[];
  created_at: string;    // RFC3339
}

interface UserRow {      // 列表行，比 UserMe 多 status/updated_at
  id: string;
  username: string;
  nickname: string;
  avatar: string | null;
  status: 0 | 1;         // 1 启用 0 停用
  roles: RoleCode[];
  created_at: string;
  updated_at: string;
}
```

### 校验规则

| 字段 | 规则 |
| --- | --- |
| username | 3–32 位，`[a-zA-Z0-9_]`，创建后不可改 |
| password | 长度取业务共享配置 `password.min_len` / `max_len`（出厂 6–64），按字符计 |
| nickname | 1–32 位 |
| avatar | 内置头像集（`GET /auth/policy` 的 `avatars`）内的同源路径，或本人上传件路径（`POST /uploads` 返回的 `/uploads/<uuid>.<ext>`），或 `null`；个人中心可自助改（`PUT /auth/profile`） |
| roles | 非空，元素必须落在 RoleCode 取值域内。数据层是数组（一人可多角色，见 `docs/AUTH.md`）；用户管理表单是**单选**，提交单元素数组 |
| status | 0 或 1 |

## 接口清单

「要求」列为访问所需最低角色；`super_admin` 恒通过。角色实现细节（层级比较、路由挂载方式）见 `docs/AUTH.md`。

### 公开接口

#### GET /api/health

存活探针，最小暴露面，**不碰任何依赖**：数据库断了它照样 200（进程本身是好的，LB 不该因此杀进程）。→ `data: { "status": "ok" }`（版本号在鉴权面 `/api/dashboard/summary`，品牌走 `/api/site`）

#### GET /api/ready

就绪探针：探一次数据库（PG 侧 `select 1`，自带 500 ms 超时——连接池被打满时 `acquire` 会一直等，探针必须快速失败）。可用 → `200 data: { "db": "up" }`；不可用 → `503 code 50300`（详情只进日志，响应体不带连接串）。

给 LB 摘流量与滚动发布放量用，**别拿它当存活探针**：库抖动时它 503，若配成 liveness 会把好进程反复杀掉。

#### GET /api/site

公开品牌信息，登录页与页面标题消费（业务配置对未登录用户的唯一出口，纯文本、前端 React 转义渲染）。→ `data: { "name": "rtemp 后台管理", "short_name": "rtemp" }`

#### POST /api/auth/login

```json
// 请求
{ "username": "admin", "password": "admin123" }
// data
{ "token": "<jwt>", "expires_in": 86400, "user": UserMe }
```

- 用户名或密码错误 → 40000 `用户名或密码错误`（不区分二者，避免探测；用户不存在时也执行一次 argon2 校验，抹平时间侧信道）。
- 账号停用（status=0）→ 40300 `账号已停用`。
- 同 IP 每分钟最多 10 次尝试，超出 → 42900 `登录尝试过于频繁，请一分钟后再试`（反代后按代理 IP 计，见 `src/rate.rs`）。
- 口令失败按 **IP 与用户名两个维度**各记账：任一维度 15 分钟内错满 5 次 → 该维度进 15 分钟冷静期，期间的失败尝试 → 42900 `登录失败次数过多，请 N 秒后再试`。两个维度都要：只按 IP 挡不住"每个 IP 试三次"的分布式撞库，只按用户名挡不住"一个 IP 换一堆用户名"。
- **冷静期拦不住知道密码的人**：锁定期内仍然照常验密，密码正确就放行并把两边计数一起清零。否则攻击者一直输错密码就能把管理员锁在门外——拒绝服务由防守方承担，这不做。登录成功（含"密码对但账号停用"的 40300）都算清零。

### 登录态接口（任意角色）

#### POST /api/auth/logout

无状态 JWT，服务端仅记日志，客户端丢弃 token。→ `data: null`

#### GET /api/auth/me

当前用户信息，前端启动时调用以恢复会话。→ `data: UserMe`

- 账号已删除或停用（status=0）→ 40100。停用/删除对已签发 token 的即时生效由鉴权中间件的吊销黑名单覆盖**全部接口**（[AUTH.md](AUTH.md) §3）；本接口的查库校验是二次兜底（覆盖重启后缓存清空等情形）。

#### GET /api/auth/policy

登录后可编辑项镜像（任意登录态）：密码策略、分页默认值、可选头像集。前端表单/选择器据此渲染，不再硬编码。
→ `data: { "password": { "min_len": 6, "max_len": 64 }, "pagination": { "default_size": 20, "max_size": 100 }, "avatars": ["/avatars/a01.svg", …] }`

#### PUT /api/auth/profile

本人自助改资料（个人中心），id 取自 token，任意登录态可用。只改昵称与头像，**不碰角色/状态**。

```json
{ "nickname": "小艾", "avatar": "/avatars/a03.svg" }
```

- `nickname` 1–32 位；`avatar` 可为 `null`（清除）、内置头像集内的同源路径（见 `GET /api/auth/policy` 的 `avatars`），或本服务生成的上传件路径 `/uploads/<uuid>.<png|jpg|webp|gif>`。其它一律 40000 `头像不在可选范围内`——两类都是服务端生成的同源路径，杜绝任意字符串注入 `<img src>`（`javascript:`、外链、`data:` 长串等）。
- 成功返回最新 `UserMe`，前端直接刷新会话（header 即时更新），省一次 `/auth/me`。

#### POST /api/uploads

图片上传（目前唯一用途是头像），任意登录态。`multipart/form-data`，字段名固定 `file`。

→ `data: { "url": "/uploads/6f1c….png", "size": 70, "content_type": "image/png" }`；拿到 `url` 后由调用方存进 `avatar`（本接口不写库）。

- **类型按 magic bytes 判定**，只认 PNG / JPEG / WebP / GIF；客户端声明的 Content-Type 与文件名一概不信，后缀叫 `.png` 的 SVG/文本 → 40000。svg 故意不支持：内嵌脚本会同源执行。
- **文件名服务端生成**（UUID + 探测出的扩展名），用户输入不参与路径，`../` 与畸形文件名免疫；因此每个文件内容不可变，响应带 `Cache-Control: public, max-age=31536000, immutable`（404 不带，避免"先请求后写入"被钉死）。
- 大小上限 `runtime.upload_max_mb`（默认 2 MB，框架层 body 上限同步放宽到"上限 + 1 MiB 边界开销"）。超限/非图片/无 `file` 字段 → 40000 中文描述。
- `/uploads/*` **公开可读**（`<img>` 带不了 Authorization，UUID 名即不可枚举的凭证），不鉴权；文件落在 `runtime.upload_dir`。模版不建 uploads 表、不做缩略图，也不回收"上传后没保存"或删号后的残留文件。
- **服务端不存原图、不缩放**：前端（`web/src/components/AvatarCrop.tsx`）在浏览器里就把图裁成 256×256 并压成 WebP（该浏览器不支持 WebP 时回落 JPEG），传上来的就是这张几 KB 的成品（实测 1.2 MB 的 PNG → 4.3 KB）。服务端只嗅探字节 + 落盘，没有图像解码器。
- **这条路由不吃 `runtime.request_timeout_secs`**，用自己的 120 秒预算（`api/upload.rs::UPLOAD_BUDGET`，与前端 `UPLOAD_TIMEOUT_MS` 对齐）：multipart 的 body 在 handler 里读，客户端上行时间会全算进全局那 10 秒——实测 2 MB 按 120 KB/s 上行时 3.2 秒就 504。

#### PUT /api/auth/password

本人修改密码，用户 id 取自 token，任意登录态可用（低角色用户够不到 `/users/{id}/password` 的 admin 路由组，故独立成接口）。

```json
{ "old_password": "oldpass123", "password": "newpass456" }
```

→ `data: null`。必须提供正确的 `old_password`（否则 40000 `旧密码不正确`）——否则一次 token 泄漏即可静默改密。成功后服务端**立即吊销本人旧 token**，前端应清会话跳登录（[AUTH.md](AUTH.md) §3）。

### 元信息（任意登录态）

#### GET /api/roles

角色字典（由 Rust `Role` 枚举生成，不落库），供用户表单的角色下拉。
→ `data: [ { "code": "super_admin", "name": "超级管理员" }, { "code": "admin", "name": "管理员" }, { "code": "viewer", "name": "访客" } ]`

#### GET /api/dashboard/summary

仪表盘聚合数。→ `data: { "user_total": 8, "version": "0.1.0", "default_password_in_use": true }`（版本号只在鉴权面暴露；按需扩展）

`default_password_in_use`：当前账号是否**还在用出厂默认口令**（拿 `SEED_ACCOUNTS` 里的明文验一次当前哈希）。仪表盘顶部据此提示改密，是部署检查单"种子账号密码已改"的运行时兜底；自建账号恒 `false`。

#### GET /api/dashboard/trend

近 N 天（含今天）的每日新增用户数与每日审计事件数，仪表盘折线图用。

`days`：可选，默认 `7`，合法区间 `1~30`；越界（`0`、`99`）或非数字 → 40000。

```json
// data
{ "days": [ { "date": "2026-12-17", "new_users": 0, "events": 4 },
            { "date": "2026-12-18", "new_users": 2, "events": 11 } ] }
```

- `date`：`YYYY-MM-DD`，按**服务端进程时区**的日历日切分（`TZ` / `/etc/localtime`；库里存的是瞬时，只有算"哪天"时用到时区，见 [DB.md](DB.md) §3）。
- `days` 数组**连续升序、末项是今天**，没有数据的日补 `0`，长度恰为 `days`。
- `new_users`：当天创建的账号数；`events`：当天写入的审计日志条数（只有显式挂审计层的接口会记，见 [DB.md](DB.md) §9），因此长期为 `0` 是常态而非故障。

### 业务配置（admin+）

#### GET /api/biz-config

当前**生效**业务配置（来源与优先级见 [DB.md](DB.md) §4）。

```json
// data
{ "site": { "name": "rtemp 后台管理", "short_name": "rtemp" },
  "pagination": { "default_size": 20, "max_size": 100 },
  "password": { "min_len": 6, "max_len": 64 },
  "audit": { "retention_days": 0 } }
```

#### PUT /api/biz-config

全量替换（整段读-改-写）。→ `data` 为新的生效值。

- 请求体必须提供全部字段（缺字段/未知字段 → 400），无默认回落。
- 服务端校验：`site.name` 1–64、`short_name` 1–32（均不含控制字符）；`pagination.default_size ≥ 1`、`default_size ≤ max_size ≤ 10000`；`1 ≤ password.min_len ≤ max_len ≤ 128`；`audit.retention_days ≤ 3650`（`0` = 永久保留，不自动删）。失败 → 40000（首条中文描述，按字段名排序取首条，确定性）。
- 成功即落库（`biz_config` 表，单事务写各 section 行，记录 `updated_by`）并热生效，无需重启。`audit.retention_days` 由后台清理任务每小时读一次，改完最长一小时后生效（[DB.md](DB.md) §9）。DB 是业务配置唯一事实源，无 env 覆盖层；YAML 只供缺行时的默认值（[DB.md](DB.md) §4）。

### 用户管理（admin+）

#### GET /api/users

分页列表。非 `super_admin` 看不到 `super_admin` 账号（列表过滤 + 单资源 404）。
→ `data: { "list": UserRow[], "total": n }`

#### POST /api/users

```json
// 请求
{ "username": "alice", "nickname": "小艾", "password": "secret123",
  "roles": ["viewer"], "status": 1 }
```

→ `data: null`。约束：

- 用户名重复 → 40900 `用户名已存在`。
- 非 `super_admin` 不能创建含 `super_admin` 角色的账号 → 40300。

#### PUT /api/users/{id}

```json
// 请求（不含 password，改密走独立接口）
{ "nickname": "新昵称", "roles": ["admin"], "status": 1 }
```

→ `data: null`。约束：

- 非 `super_admin` 访问 `super_admin` 账号一律 40400 `用户不存在`（按不可见处理，不泄漏存在性；GET/PUT/DELETE/重置密码统一此语义）。
- 不能授予自己角色集合之外的更高角色（授权者角色 ⊇ 被授予角色，`super_admin` 除外）。
- 不能修改自己的角色（防自锁）。

#### PUT /api/users/{id}/password

```json
{ "password": "newpass456" }
```

→ `data: null`。管理员重置他人密码；不能重置自己以外且角色不低于自己的账号（`super_admin` 除外）。

#### DELETE /api/users/{id}

→ `data: null`。约束：不能删除自己（40000 `不能删除当前账号`）；非 `super_admin` 删 `super_admin` → 40400（不可见语义）。`updated_by` 外键为 `on delete set null`（0002），删掉"最后编辑业务配置的用户"不会受阻。

### 审计日志（admin+）

#### GET /api/audit-logs

倒序分页审计日志（最新在前）。入参 query：`page`/`size`（同分页约定）+ 过滤条件（都可选，多条件之间 **AND**）：

| 参数 | 含义 | 匹配方式 |
| --- | --- | --- |
| `actor` | 操作人用户名 | 子串、不区分大小写；`%`/`_` 按字面量（已转义） |
| `method` | HTTP 方法 | 精确、大小写不敏感；非法值 → 40000 并在 msg 里列出可用方法 |
| `path` | 路由路径 | 子串、不区分大小写 |
| `from` / `to` | 时间闭区间 | RFC3339（`2026-12-22T16:00:00.000Z`）或 `YYYY-MM-DD`（按**服务端本地日**展开成整日的起点/终点） |

`total` 是**过滤后**的条数（前端据此算页数）。空串/纯空白当"没填"，不会把结果打成空集；`from > to` → 40000。
→ `data: { "list": [ AuditEntry ], "total": n }`

```json
// AuditEntry
{
  "id": 1,
  "created_at": "2026-12-22T18:00:00+08:00",  // 服务端时区的 RFC3339（DB.md §3）
  "actor_id": "uuid | null",        // 操作人账号可能已删除
  "actor_username": "admin | null", // 快照，删号后仍可读
  "method": "PUT",
  "path": "/biz-config",            // 路由路径（不含 /api 挂载前缀）
  "status": 200,                     // HTTP 状态码
  "latency_ms": 12,
  "ip": "203.0.113.9 | null"     // 客户端地址：反代后面是 XFF 里解析出来的那个，不是代理
}
```

- **opt-in**：只有后端显式挂了 `audit_layer` 的接口才记录（默认三个示例见 [DB.md](DB.md) §9），非全局拦截。
- 失败的请求也记录（审计关注"谁试过什么"，不只成功）。
- `ip` 取解析后的**客户端**地址：只有 TCP 对端在 `runtime.trusted_proxies` 里才读 `X-Forwarded-For`（取值规则见 `src/client_ip.rs`、USAGE §3.1）。反代部署没配这张表时，这里记的是代理 IP。

## 前端行为约定

- axios 拦截器：HTTP 401 或 code=40100 → 清 token、跳 `/login`；code≠0 且非 401 → message 弹 `msg` 并 reject。
- 菜单与入口按 `UserMe.roles` 过滤；按钮级用 `<Auth roles={["admin"]}>`，`super_admin` 恒真。
- 用户管理页对非 `super_admin` 隐藏角色下拉中的 `super_admin` 选项（与后端约束镜像，后端仍是最终裁判）。

## 版本策略

路径前缀 `/api` 不带版本号；破坏性变更时引入 `/api/v2` 并保留 v1 一个次版本周期。
