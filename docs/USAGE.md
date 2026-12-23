# rtemp 使用文档

面向两类读者：直接使用本模版开发业务的开发者（第 1–5 节），以及部署运维（第 6–7 节）。

## 1. 快速开始

### 环境要求

| 工具 | 版本 | 说明 |
| --- | --- | --- |
| Rust | stable 1.100+ | `rustup update stable` |
| Node.js | ≥ 22.22，推荐 26 LTS | 下限来自 react-router 8 的 engines 约束，见 [TECH.md](TECH.md) |
| pnpm | 10.x | `npm i -g pnpm@10`（Node 26 起不再内置 corepack） |

需要 PostgreSQL 17+（推荐 brew 服务，无需容器）：

```bash
brew install postgresql@17 && brew services start postgresql@17
# 建角色与库（与默认 RTP_DATABASE_URL 匹配）
psql -d postgres -c "create role rtemp login password 'rtemp123' createdb" \
  -c "create database rtemp owner rtemp"
```

后端启动自动执行迁移与种子（用户、业务配置）。无数据库时可用
`cargo run --features memory-store`：数据仅存进程内、重启丢失，接口行为不变。

> **手上已经有旧库的**（迁移还是 `0001`~`0004` 那版时建的）要重建一次：迁移已合并成单个
> `0001_init.sql`，`_sqlx_migrations` 里记的校验和与版本号都对不上，sqlx 会拒绝启动。
> 开发库直接 `dropdb rtemp && createdb -O rtemp rtemp` 再启动即可（种子账号会重新写入，
> 你改过的业务配置值会回到 `config/default.yaml` 的默认值）。

### 启动

```bash
# 终端 1：后端，默认 http://localhost:8080（启动时自动迁移）
cd server && cargo run

# 终端 2：前端，默认 http://localhost:5173（/api 自动代理到 8080）
cd web && pnpm install && pnpm dev
```

浏览器打开 `http://localhost:5173`。

### 种子账号

| 账号 | 密码 | 角色 | 能做什么 |
| --- | --- | --- | --- |
| admin | admin123 | super_admin | 全部功能 |
| viewer | viewer123 | viewer | 仅仪表盘（看不到系统管理菜单，直连用户管理接口返回 403） |

> 种子账号仅在 `users` 表为空时写入（首启/重建库）：删掉的种子账号重启**不会**复活，改过的也不会被动。用户数据落库，重启不丢。生产部署后建议删掉或改掉 admin/viewer（登录页演示口令横幅已改为仅 dev 构建显示）。

## 2. 项目结构

```tree
rtemp/
├── server/src/
│   ├── main.rs            # 启动：配置 / 双通道日志 / 监听 / 优雅停机
│   ├── config.rs          # YAML 默认值 + RTP_* env 覆盖 → Config（含 biz 默认值）
│   ├── logging.rs         # 控制台 + 文件双通道装配、级别校验、旧日志回收（§3.2）
│   ├── biz_config.rs      # BizConfig + SharedBiz（热替换句柄）+ 校验
│   ├── state.rs           # AppState（config + SharedBiz + dyn UserRepo + dyn BizStore）
│   ├── error.rs           # AppError → 统一信封 + HTTP 状态码
│   ├── respond.rs         # ok / ok_empty / PageData 信封助手
│   ├── auth/
│   │   ├── role.rs        # Role 枚举（rank 层级）——权限唯一事实源
│   │   ├── access.rs      # Access trait：allows / max_rank
│   │   ├── jwt.rs         # Claims：sub + username + roles + exp
│   │   └── guard.rs       # AuthUser 提取器、required_role layer、auth_middleware
│   ├── repo/              # mod: UserRepo/BizStore trait；pg: sqlx 实现；memory: 无库实现
│   ├── extract.rs         # Json/Query 提取器包装：rejection 归一化进信封
│   ├── rate.rs            # 登录限流（按 IP 滑动窗口，10 次/60 秒）
│   └── api/               # health / auth / meta / users / biz_config + 路由组装 + HTTP 层测试
├── server/config/
│   └── default.yaml       # 唯一默认值入口：runtime + biz 两段
├── server/migrations/     # 0001 建表（不放种子）、0002 updated_by FK set null
├── web/src/
│   ├── api/               # types.ts 契约类型、http.ts axios 信封拦截、biz.ts 策略/品牌消费
│   ├── auth/role.ts       # RoleCode / ROLE_RANK / allows ——后端枚举的前端镜像
│   ├── store/             # auth.ts（token+user，persist）、theme.ts（明暗，persist）
│   ├── components/        # Auth（按钮级权限）、BatchTable（批量能力可选）、ThemeToggle、ChangePasswordModal
│   ├── router/            # index 路由表、RequireAuth 守卫、BasicLayout 布局
│   └── pages/             # Login / Dashboard / system/{Users,BizConfig} / NotFound
└── docs/                  # TECH / API / AUTH / USAGE
```

## 3. 配置项（后端）

后端配置分两套，边界清晰，**默认值统一在 `server/config/default.yaml`**（唯一默认值入口）：

- **运行时配置 `Config`**：进程怎么跑——端口、密钥、CORS、静态目录。YAML `runtime` 段给默认值，`RTP_*` 环境变量覆盖（部署侧注入，可写 `server/.env`；样例见 `server/.env.example`）。
- **业务共享配置 `BizConfig`**：业务参数——站点名、分页、密码策略。YAML `biz` 段只是默认值（表缺行时写入一次），运行期事实源是 `biz_config` 表，业务模块经 `state.biz` 共享读取。

### 3.1 运行时配置（YAML `runtime` 段 + `RTP_*` 覆盖）

| 变量（覆盖项） | YAML 默认 | 说明 |
| --- | --- | --- |
| `RTP_CONFIG_FILE` | `config/default.yaml` | 默认值文件路径本身 |
| `RTP_HOST` | `0.0.0.0` | 监听地址 |
| `RTP_PORT` | `8080` | 监听端口 |
| `RTP_DATABASE_URL` | `postgres://rtemp:rtemp123@localhost:5432/rtemp` | PostgreSQL 连接串 |
| `RTP_UPLOAD_DIR` | `./data/uploads` | 上传件（头像）落盘目录，启动即建；**要放持久化存储并随库备份**（文件不在数据库里） |
| `RTP_UPLOAD_MAX_MB` | `2` | 单张上传大小上限（1~20 MB） |
| `RTP_REQUEST_TIMEOUT_SECS` | `10` | 单个 `/api` 请求从进来到响应头就绪的上限（0 ~ 300 秒，0 = 不限制）。超时回 50400 信封（不是静默断开），access log 仍留下一行。没有它，一条被锁住的查询会让请求无限挂着：前端 15 秒就放弃了，服务端还占着连接。**只挂在会算不完的路由组上**（登录 + 登录态接口，见 `src/timeout.rs`）；`POST /uploads` 不吃这层，用自己的 120 秒预算（`api/upload.rs::UPLOAD_BUDGET`），因为 multipart 的 body 在 handler 里读，客户端上行时间会全算进来 |
| `RTP_DB_STATEMENT_TIMEOUT_SECS` | `8` | 单条 SQL 的上限（建连接时 `set statement_timeout`，0 = 交给 PG 默认不限）。**必须小于** `RTP_REQUEST_TIMEOUT_SECS`，否则永远是请求超时先响、只看到 504 而看不到真正的 DB 错误（启动即校验）。这层才是真正把 PG CPU 收回来的一方：请求超时只丢弃 future，SQL 还在服务端跑（`src/timeout.rs`） |
| `RTP_DB_MAX_CONNECTIONS` | `10` | 连接池上限（1~100，上限受 PG `max_connections` 约束）。并发 DB 请求的第一道天花板：实测 90 并发打列表、上限 10 时 p50 从 ~10ms 涨到 70ms（排队等连接）。经验值 = PG `max_connections` ÷ 实例数，留余量给运维连接 |
| `RTP_JWT_SECRET` | `rtemp-dev-secret-change-me` | **生产必改**，HS256 签名密钥；空值拒绝启动，出厂值 release 构建拒绝启动 |
| `RTP_JWT_EXPIRES_SECS` | `86400` | token 有效期（秒），合法区间 1 ~ 2592000。它同时决定吊销缓存的保留时长（TTL 取此值）；**调小**后已签发的旧 token 仍按旧 `exp` 存活，而吊销条目按新值提前回收，可能提前"复活"——调小后等旧 token 自然过期再依赖吊销 |
| `RTP_ALLOW_DEV_JWT_SECRET` | `false` | 演示场景显式放行出厂密钥（debug 构建隐式放行、仅告警） |
| `RTP_CORS_ORIGINS` | `http://localhost:5173` | 允许的跨域来源，逗号分隔；精确匹配（`*` 不是通配符），非法值启动即报错 |
| `RTP_TRUSTED_PROXIES` | 空（谁都不信） | 可信反向代理表，逗号分隔的 IP/CIDR（`127.0.0.1,10.42.0.0/16`）。**只有 TCP 对端本身在表里**才读它的 `X-Forwarded-For`，取"从右往左第一个不在表里的地址"；没有 XFF 降级读 `X-Real-IP`，再降级用 TCP 对端。access log、审计 `ip`、登录限流与口令锁定四处共用这一个解析结果（`src/client_ip.rs`）。反代部署漏配 = 全站共用一个 IP：某人输错 5 次密码会把别人一起挡在 IP 维度的锁定外（正确密码仍放行），审计里也看不到真客户端。写错的条目启动即失败 |
| `RTP_STATIC_DIR` | `../web/dist` | 前端产物目录，不存在则只暴露 API |
| `RTP_LOG_CONSOLE` | `true` | 是否写 stdout（控制台/容器日志） |
| `RTP_LOG_CONSOLE_LEVEL` | 空（回落 `RUST_LOG`） | 控制台级别，见 §3.2 |
| `RTP_LOG_FILE` | `false` | 是否写文件日志（**出厂默认关**） |
| `RTP_LOG_FILE_DIR` | `./logs` | 文件日志目录，**打开文件通道时**启动即建（相对启动目录，即 `server/logs/`，已 gitignore） |
| `RTP_LOG_FILE_LEVEL` | `info` | 文件级别，可与控制台不同，见 §3.2 |
| `RTP_LOG_FILE_ROTATE` | `daily` | `daily` 每天换文件 / `never` 单文件 |
| `RTP_LOG_FILE_KEEP_DAYS` | `14` | 启动时删掉更早的滚动文件，合法区间 `0 ~ 3650`，`0` = 不清理 |
| `RUST_LOG` | 未设 | 日志过滤的**总闸与兜底**：两个 `*_LEVEL` 留空时才用它，两者都没设则用构建默认（§3.2） |

### 3.2 日志：控制台与文件双通道

装配在 `server/src/logging.rs`：`Registry` 上挂两个 `fmt::Layer`，**每个 layer 各带一个 `EnvFilter`**——单个全局 filter 做不到"屏幕上只看 warn、文件里留 debug 备查"。

| | 控制台 | 文件 | access log（第三份，独立文件） |
| --- | --- | --- | --- |
| 开关 / 级别 | `RTP_LOG_CONSOLE` / `RTP_LOG_CONSOLE_LEVEL` | `RTP_LOG_FILE` / `RTP_LOG_FILE_LEVEL` | `RTP_LOG_ACCESS` / `RTP_LOG_ACCESS_LEVEL` |
| 出厂默认 | 开，级别随构建（debug 构建 `rtemp_server=debug,tower_http=debug`；release `rtemp_server=info,tower_http=warn`） | **关**；开起来默认 `rtemp_server=info,tower_http=warn` | **开**，级别 `info`（不依赖 `RTP_LOG_FILE`，它写自己的文件） |
| 格式 | 文本（时间戳 + 级别 + target + span 字段），TTY 才带颜色 | 同一种文本，无颜色 | 同一种文本，`target=rtemp_server::access`，一请求一行 |
| 落点 | stdout | `file_dir`（默认 `./logs` → `server/logs/`，已 gitignore） | `access_file`（默认 `./logs/access.log`） |
| 写法 | 同步 | `non_blocking` 后台线程，磁盘 IO 不占请求线程 | 同左（自己的 writer 与 guard） |

- **级别取值同 `RUST_LOG`**：单个级别 `trace|debug|info|warn|error|off`（由吵到静），或按 target 精调 `rtemp_server=debug,sqlx=warn`（逗号后可留空格，装配前会归一化）。数字 `0`~`5` 也合法（`3` = info）。
- **用户可控的字段（用户名、拒绝原因）按 `Debug` 写入**：带引号并转义换行，防止有人用 `username="a\n2099 ERROR 伪造"` 往日志里塞整行、伪造出假的 `rid=`（登录用户名/密码另有 64/128 字符上限兜长度）。
- **优先级定死**：`*_LEVEL` > `RUST_LOG` > 构建默认。留空是"交给上一层"的意思，不是"关掉"。
- **非法值启动即失败**（`runtime.log.file_level 无效: …`），不静默回落——静默回落会让人以为开了 debug 其实没开。注意 `EnvFilter` 的语义边界：**裸词是 target 名不是级别**，写 `nfo` 这种拼错的级别合法但一条都不打。
- **两条通道不能同时关**（等于进程静默，出事只能靠猜），启动即报错。两条通道的级别都填 `off` 是同一件事的另一种写法：进程活着但零输出，启动时会在 **stderr** 提示一次（那条走不了 filter）。
- **滚动与回收**：`daily` 产出 `rtemp-server.log.YYYY-MM-DD`（UTC 日期）；启动时删掉文件名日期早于 `file_keep_days` 的滚动文件（`never` 那个不带日期的主文件永不删）。按大小切割没做——`tracing-appender` 只自带时间滚动，真要按尺寸交给 logrotate 或平台。
- **时间戳与文件名都是 UTC**，日切等于北京时间 08:00；按天对账别拿本地零点去猜文件边界。
- **回收只按天数、不按字节**：`keep_days: 0`（永不清理）或 `file_rotate: never`（主文件永不删）都会无限涨，必须自己配外部清理；`file_level: debug` 下 sqlx 每条 SQL 摘要都进文件，一天几十 GB 不夸张。给 `file_dir` 所在卷配容量告警是部署侧的事。
- **与 logrotate 同用要 `copytruncate`**：appender 持有 fd 到下一个 UTC 零点才换文件，logrotate 默认的 rename+create 会让它继续写被改名的旧 inode，新文件一整天不动。按天（本模块）与按尺寸（logrotate）二选一。
- **写盘失败是静默的**：队列满时反压（`lossy(false)`，不丢行），但磁盘写满/卷被重挂只读这类 IO 错误 `tracing-appender` 自己不报，文件通道会从此无声无息——stdout 那条通道照常，所以现象是"文件里恰好缺了出事那一段"。
- **逐请求的 access log 默认开**（`runtime.log.access: true`，独立文件，与 `RTP_LOG_FILE` 无关）：业务日志本身只有登录/上传/用户 CRUD/错误/审计失败这类事件行，"每个请求一行"全在这里。实现见 `server/src/api/access.rs`，关掉用 `RTP_LOG_ACCESS=false`：
  - 只记 `/api/*`，且**探针 `health`/`ready` 不记**（LB 每几秒一发，会把真请求淹掉）；静态资源与 `/uploads` 不记。
  - `path` 记**路由模板**（`/api/users/{id}`）而不是真实路径——真实路径每个用户一个值，日志基数直接爆炸，也没法按 path 聚合。`MatchedPath` 只有在**顶层 Router** 的层里才拿得到（挂在 `nest` 出来的子 Router 上拿不到，axum#1462），所以这层挂在最外层 `router()` 上，别往子路由里挪。
  - 字段：`method path status latency_ms rid ip bytes`。**不记 query string**（搜索词、分页游标、偶尔被贴错位置的一次性 token）。`rid` 取请求头那份（`SetRequestId` 在外层写的），与响应头、业务日志、审计行是同一个，`grep rid=` 一条链拉通。
  - **量级**：一条约 130 B，100 rps ≈ 1.9 GB/天，比业务日志大一到两个数量级；轮转与保留沿用主日志的 `file_rotate` / `file_keep_days`（同一块盘、同一套回收策略，再配一遍只会配漏）。所以 `file_keep_days: 0`（永不清理）+ 开 access 是会写满盘的组合，检查单里那条就是防它。
  - **access 行不进主日志文件**（`ExcludeAccess` 滤掉，免得每请求一行把业务 info 冲散），但**控制台照收**——前台部署时人就想看一眼请求行。反过来业务日志也不进 `access.log`（`OnlyAccess`）。
  - `access_level` 填 `warn`/`error` 会让 access 一条都不落（access 行固定用 `info` 打），这不是"只记慢请求"的过滤器，真要按状态码筛请用 `status=` grep。
  - 关掉时那层中间件根本不挂（`router()` 里按配置决定），零开销。
- **同一 `file_dir` 只允许一个进程写**（滚动文件名不含 pid，多实例会交错）；多实例各配各的目录，或直接只走 stdout 交给平台采集。
- 按天滚动只在**写入时**换文件，空闲跨天不会自己切；`keep_days` 的清理在启动时跑一次，长期不重启的进程靠外部清理。
- 排障口径两边一致：`grep 'rid=<响应头里的 id>'`，stdout 与文件同一种格式（`X-Request-Id` 见 §4）。

### 3.3 业务共享配置

唯一事实源是 `biz_config` 表，**无 env 覆盖层**（设计依据见 [DB.md](DB.md) §4）。默认值 = YAML `biz` 段，仅在表缺对应行时写入（首启/删行后）；行存在后改 YAML 不影响运行值。运行期唯一编辑入口是页面 **系统管理 → 业务配置**（admin），保存即校验、落库、热生效，重启不丢。恢复出厂：删对应行后重启（按 YAML 补插）。

| section | 字段 | 默认 | 约束（服务端校验） |
| --- | --- | --- | --- |
| `site` | `name` / `short_name` | `rtemp 后台管理` / `rtemp` | 1–64 / 1–32 字符（`name` 即 `/api/health` 的 name） |
| `pagination` | `default_size` / `max_size` | 20 / 100 | ≥1；`max_size ≥ default_size`（列表 size 缺省/钳制值） |
| `password` | `min_len` / `max_len` | 6 / 64 | 1 ≤ min ≤ max ≤ 128，按字符计（中文=1，三条改密路径统一走 `biz.check_password`） |
| `audit` | `retention_days` | 0（永久保留） | 0 ~ 3650；>0 时后台任务每小时删掉更早的审计行（[DB.md](DB.md) §9）。改完不用重启，最长一小时后生效 |

新增业务参数：`BizConfig` 结构体加 section/字段 + YAML `biz` 段同步给默认值，handler 经 `state.biz` 读取。字段必须完整：YAML / 表行缺字段或多字段都直接报错（`deny_unknown_fields`，无静默回落）——已有库加字段后删行重启补插，或 UI 重存一次。

## 4. 功能使用说明

### 登录与会话

- 登录成功签发 JWT（24h），存 localStorage（key `rtemp-auth`），刷新页面自动恢复会话。
- 任何请求 401/40100 都会自动清会话并跳转 `/login?redirect=原地址`，登录后回跳。
- 角色编入 token：**改角色后需重新登录才生效**（模版无服务端会话表，JWT 无状态）。

### 权限行为矩阵（role 颗粒度）

角色层级 `viewer(1) < admin(2) < super_admin(3)`，判定 = 所持角色任一 rank ≥ 要求 rank。

| 接口 | 要求 | 说明 |
| --- | --- | --- |
| `/api/health`、`/api/site`、`POST /api/auth/login` | 公开 | |
| `/api/auth/me`、`logout`、`PUT /auth/password`、`PUT /auth/profile`、`GET /auth/policy`、`/api/roles`、`/api/dashboard/summary` | 任意登录态 | |
| `/api/users` 全部 CRUD | admin+ | viewer 一律 403 |

前端镜像同规则的地方有两处，读的是同一份 `web/src/router/meta.ts`（每条路由的 `requires`）：侧栏菜单按它过滤，页面守卫（`router/RequireRole.tsx`）按它把越权直敲 URL 的人换成 **403 页**（侧栏与顶栏保留，可直接跳走）。菜单藏了但 URL 进得去、或者反过来把管理员挡在门外，都是这两处不同步造成的，改路由时只改 `meta.ts` 一处。

跨资源约束（handler 内判定，前端镜像同规则）：

- 非 super_admin 对 super_admin 账号：列表不可见、单资源读与变更一律 404（不可见语义，不泄漏存在性）。
- 不能修改自己的角色（防自锁）、不能删除自己。
- 授权不能超出自身角色等级；非 super 不能创建/授予 super_admin（→ 403）。
- 重置他人密码：他人且角色不低于自己 → 403（super_admin 除外）。

### 个人中心（任意登录态）

右上角用户名 → 个人中心（`/profile`）：自助改**昵称**与**头像**。头像两种来源——内置卡通头像集（12 个动物/风景/元素，非真人，可选值由 `GET /api/auth/policy` 的 `avatars` 下发），或点**上传头像**传自己的图片（PNG/JPEG/WebP/GIF，单张 ≤ 2 MB，按文件内容判定类型，后缀不算）；也可**清除**。上传只改本地待保存值，点**保存**才写库，成功后 header 即时更新。用户名与角色只读（角色由管理员在用户管理里改）。

### 修改密码

右上角用户名 → 修改密码 → 输入**旧密码** + 新密码两次。旧密码错误 → 40000（防一次 token 泄漏即静默改密）。成功后**强制退出，用新密码重新登录**（服务端同时吊销旧 token，旧 token 立即失效）。

### 业务配置（admin+）

侧边栏 **系统管理 → 业务配置**：站点名称/简称、分页默认与上限、密码长度策略、审计日志保留天数。
保存即校验（服务端为准）、落库、热生效，重启不丢；参数含义与约束见 §3.3 表格。
审计保留天数改成 `>0` 后，超期记录由后台任务每小时清一批（重启后也会立刻清一次），改完不用重启。

### 排障：请求 ID

每个接口响应都带 `X-Request-Id`，同一个 id 串起三处：响应头 → 服务端日志的 `http{rid=…}` span（这条请求的所有日志，含 500 细节与审计写入失败）→ 前端错误提示尾部「（请求 ID …）」。用户报障只要给这句提示或截图，就能直接 `grep rid=` 定位到那次请求的全部日志。上游网关已带该头时后端原样复用，链路不会断；id 不参与鉴权也不入库。详见 [API.md](API.md) 通用约定。

### 审计日志（admin+）

侧边栏 **系统管理 → 审计日志**（`/system/audit-logs`）：倒序分页展示被审计接口的调用流水（操作人、方法、路径、HTTP 状态、耗时、IP）。

可按 **操作人 / 方法 / 路径 / 时间范围** 过滤，条件全部写进地址栏（`?method=DELETE&actor=admin`）——排障时直接复制链接就能把"某人某段时间"这个视图发给别人，刷新与后退都不丢筛选。

审计是 **opt-in**，不是全局拦截——默认只有三个示例接口被审计：业务配置变更、删除用户、本人改密。要给别的接口加审计见 §5「加审计」。操作人存了用户名快照，删号后日志仍可读。

### 批量操作（表格可选能力）

`components/BatchTable.tsx` 是 antd `Table` 的薄封装，批量是**页面显式开启**的能力：传 `batchActions` 才多出勾选列与「已选 N 项 + 动作按钮」工具条，不传就是普通表格（审计日志页即不启用）。

- 动作自带门槛：`enabled(rows)` 返回 false 就地禁用（如选中含当前账号时"批量删除"禁用，与后端"不能删除当前账号"同口径）；`confirm(rows)` 给出则点击先弹确认。
- 勾选只在当前页有效，数据一换（翻页、换搜索词）自动清空，避免看不见的行被顺手批量掉；动作成功后清空勾选，失败保留以便重试。
- 用户页的批量启用/停用/删除**逐条复用既有单条接口**（`Promise.allSettled` 汇总失败数并提示），权限判定、审计、业务校验全部原样生效，模板里不必多出第二套批量端点。
- 逐条请求带 `silent`：失败不在拦截器里各弹一条提示（一页最多 100 条会铺满屏），只保留那一条汇总。
- 批量参数取的是**列表快照**（`nickname`/`roles`/`status` 一起回写全量字段）：两个管理员同开一页时，后提交的一方会把另一方期间的修改写回旧值。要更强的并发语义就改成 PATCH 局部更新，模板阶段按快照口径用。
- 确认弹层停留期间本页数据变了（翻页、换搜索词、别人删了人）会清空勾选，此时点「确认」只提示"勾选已清空"，不会把 0 行报成执行成功。

### 明暗主题与配色

右上角一个图标按钮，点着轮换 **浅色 → 深色 → 跟随系统**，登录页也有；提示只有「明暗主题」（触屏不挂 tooltip，但无障碍名照样在），当前是哪一档看图标：太阳 = 浅色、月亮 = 深色、显示器 = 跟随系统。**没有缓存时默认跟随系统**：`store/theme.ts` 的初始 `mode` 与首帧脚本 `web/public/theme-boot.js` 的默认值是同一个 `system`，两处必须一起改（`src/store/theme.test.ts` 钉着这条一致性 + 轮换顺序），只改一处会首帧亮、挂载后闪成暗。存进 `rtemp-theme` 的是**偏好**，`跟随系统` 由 `prefers-color-scheme` 决定生效档，并且订阅了 OS 变更——系统改明暗立刻换肤，不用刷新。组件里要拿生效档请用 `useResolvedTheme()`（`main.tsx`、`BasicLayout`、预览的图表都走它），别直接读 `useTheme().mode`，那是偏好。

首帧不闪白：`global.css` 里 `html/body` 的底色是写死的亮色，而 `data-theme` 要等 React 挂载才挂上，暗色用户刷新就会闪一帧亮底。所以 `web/public/theme-boot.js` 在 `<head>` 里提前把 `data-theme` 定下来——它必须是**同源经典脚本文件**：响应头的 CSP 是 `script-src 'self'`（`server/src/api/mod.rs` 的安全头），写成内联 `<script>` 会被**静默**拦掉，页面照常渲染、只是每次都闪白。它读的是同一份存储契约与判定，`src/store/theme.test.ts` 钉住了键名、三档、以及「`index.html` 里不许出现内联脚本」。排查时控制台读 `window.__themeBoot` 就知道首帧定成了哪一档。

整套主题是一个 `ThemeConfig`：`web/src/styles/theme.ts` 的 `adminlteTheme(mode)`，`main.tsx` 直接喂给 `ConfigProvider`（`cssVar` 开着，组件里取色用 `var(--ant-color-primary)` 这类变量，别再写死 hex）。

**色板取自 AdminLTE 4 的扩展色板**（[adminlte.io/themes/v4/docs/colors.html](https://adminlte.io/themes/v4/docs/colors.html)），语义色沿用 Bootstrap 5.3：

| 用途 | 值 | 出处 |
| --- | --- | --- |
| `colorPrimary` / 链接（亮） | `sky #127caf` | AdminLTE 经典蓝的重做版（白字 4.6:1），对应 v2 的 skin-blue |
| `colorSuccess` / `colorError` | `#198754` / `#dc3545` | Bootstrap 5.3 theme colors |
| `colorWarning` | `amber #a56710` | 不用 Bootstrap 的 `#ffc107`：antd 里 warning 既当背景也当文字，黄底配白字只有 1.6:1 |
| `colorInfo` | `teal #12827d` | AdminLTE 原话：嫌 cyan 太亮时用的那个 info |
| 侧栏 | `navy #1d2d4c`（暗色压成 `#16233c`） | AdminLTE 的 semi-dark skin：深色侧栏 + 浅色头部，两个模式都这样 |
| 表头 / 页面底 / 描边 | `#f8f9fa`、`#2c3034`、`#dee2e6`、`rgba(255,255,255,.15)` | Bootstrap 的 body-tertiary / body-secondary / border |
| 圆角 | `6 / 8 / 4 / 2` | Bootstrap 的 `.375rem / .5rem / .25rem / .125rem`（显式钉住四档，不再靠 antd 默认推导） |

改色前先看这几条：

- **实心面**（按钮、选中项、进度条、实心 Tag）两个模式同一批种子色——AdminLTE 那批色就是按"配白字 ≥ 4.5:1"生成的；antd 的暗色算法会再压暗一档（sky→`#126c98`），压完配白字仍是 5.0:1。
- **当文字/链接用**时暗色必须换提亮档（Bootstrap 暗色 `*-text-emphasis` 的同一档位）：`#127caf` 当文字压在容器上只有 2.2:1。`lte` 里那五支 `*Text` 是按配方算的——色相角跟着种子，HSL 明度从 0.70 起、饱和度收到 ≤ 0.62（再高就是霓虹灯），不够就继续提亮，直到压在**容器** `#273341` 与**弹层** `#2f3d4e`（Modal/Drawer/Popover 的 `colorBgElevated`，比卡片浅一档）上都 ≥ 4.8:1——`dangerText` 就是栽在只按卡片定档：压卡片 4.80 刚好过，压弹层只剩 4.14，所以它是五支里被再提一档的那支。同一支颜色还要看它落在哪个组件上：`Pagination` 当前页、`Button` 的 danger 字、`Tag` 的字、`Form` 的校验错误文字与必填星号（读的是 `colorError` 而不是 `colorErrorText`）各自在自己的作用域里换成提亮档，实心面仍是种子。
- **次要文字、占位符、禁用态**按 Bootstrap 的不透明度档位：`colorTextDescription` 75%（Bootstrap 的 `--bs-secondary-color`）、`colorTextPlaceholder` 65%、`colorTextDisabled` 50%。antd 默认的 45% / 25% 压在容器上只有 2.7:1 / 1.7:1，而 `Statistic` 标题、`Form` 说明、`Empty` 描述、`Result` 副标题全是 45% 那档——整页"像蒙了层灰"就是它。
- **标签**（`<Tag color="red">` 这类）也不用 antd 的色板：它读种子的 `X1/X3/X6/X7` 四档，而 AdminLTE 这批种子又暗又灰（green `#198754` 的 `X1` 是 `#bbc7bf` 那种灰绿），字压在自己底上只有 3.4~4.3:1。`theme.ts` 的 `tagScale()` 按同一配方现算 底/边/字（亮色底 HSL 明度 0.955、暗色 0.13，字一路推到对底 ≥ 4.8:1），13 支预设色 + 4 档状态色共用，13×3×2 = 78 个组合实测最低 4.53:1。两点注意：
  - 标签的底比 Alert 的底暗得多（暗色 0.13 vs 0.37）是有意的：Alert 是块，要浮在容器上；标签是片，底越暗，同色相的浅字越有地方站；
  - 实心状态标签的字在暗色下由 `global.css` 换成深墨——`colorX` 被换成了提亮档，而 antd 给 `.ant-tag-solid` 一律配 `colorTextLightSolid`（白），没有分开的 token。
- **语义色块**（Alert 的底与描边）也不用 antd 的推导值，`theme.ts` 里按 Bootstrap 的 `*-bg-subtle / *-border-subtle` 自己配了一套：亮色底钉在 OKLab 明度 0.955（`#feeddd`/`#dcf7f4`/`#e2f6e9`/`#ffe9e8`），暗色底钉在 0.37（`#523a22`/`#1a4846`/`#284835`/`#573534`），边框各再拉开一档。三个要点：
  - 淡出时保持的是 **sRGB 色相角**（等价于往白/黑里兑），不是 OKLCH 色相角——种子红 `#dc3545` 的 OKLCH 角是 80°（偏橙），沿等色相角提亮会淡成砖茶色；
  - **彩度按 底 < 边 < 图标 递增**：色块只负责读出是哪档语义，边界交给边框，强调交给图标（暗色下 Alert 作用域里的 `colorX` 换成提亮档，实心种子压在自己的色块上只有 2.2:1）；
  - **暗色的"加色"是提亮不是压暗**：antd 推导出的暗色 Alert 底（`#111919`）比页面底还暗、边框对容器只有 1.03:1，等于在卡片里挖个黑洞；换完之后底对页面底 1.65~1.74:1、边框对容器 2.0~2.2:1。

剩下的已知妥协：亮色下 `Card`/`Button`/`Input` 的描边对白底只有 1.2:1 上下——Bootstrap 的 `--bs-border-color` 本来就是这个值，硬提到 WCAG 图形件的 3:1 就不是 AdminLTE 了；`volcano` 是 13 支预设色里唯一没有 AdminLTE 对应色、留 antd 原值的一支（实心配白字 4.3:1）。

对比度与明度层级不是口头承诺：`web/src/styles/theme.test.ts` 逐条断言（圆角两模式一致、语义实心值两模式一致、Alert 底色与种子同色相且彩度按底<边<图标递增、78 个标签组合的字压底 ≥4.8:1、暗色文字档压容器与弹层两个面都 ≥4.5:1、次要文字三档的不透明度），浏览器实测六个页面 124 个文字节点，暗色最低 4.56:1、亮色最低 4.5:1（禁用态除外）。侧栏标题色在 `BasicLayout` 里自己给死——侧栏恒为深色，亮色模式下继承来的是深色正文色，不给就看不见。

### 响应式布局与移动端导航

断点照抄 AdminLTE 4 的出厂设置（官方 demo 是 `<body class="layout-fixed sidebar-expand-lg">`），992px（Bootstrap 的 `lg`）是分水岭，实现在 `router/BasicLayout.tsx`：

| 视口 | 导航形态 |
| --- | --- |
| ≥ 992px | 侧栏常驻 250px（AdminLTE 的 `--lte-sidebar-width`）；顶栏汉堡把它折叠成 74px 图标条（它的 `sidebar-mini`，4.6rem）。antd 自带的那条底部触发条去掉了，开关只留顶栏一个 |
| < 992px | 侧栏整体离屏，汉堡把它拉成 250px 的离屏抽屉；遮罩 `rgba(0,0,0,.2)`（与 AdminLTE `.sidebar-overlay` 同值）一点即关，换页或窗口拉回宽屏也自动收起 |

顶栏自己始终展开（AdminLTE 是 `navbar-expand`，不做折叠汉堡），窄屏只按断点隐藏次要内容：昵称隐掉只留头像（等价 `d-none d-md-block`），内容边距 24 → 12。抽屉底色走 `styles/theme.ts` 新导出的 `siderBg()`，和常驻侧栏同一份 navy，不会差一档。

表格另有一处窄屏兜底：`components/BatchTable.tsx` 默认给 `scroll={{ x: "max-content" }}`（等价 AdminLTE 的 `.table-responsive`）。不兜的话 390px 下用户管理页有 331px 列宽被裁掉又不可横向滚动，最后的操作列根本够不到；页面自己传了 `scroll` 就以页面为准。

### 页面标题区与面包屑

对齐 AdminLTE 4，两处分开：

- **面包屑**（首页 → 上级分组 → 当前页）在**顶栏**，紧跟导航按钮右侧（`components/HeaderBreadcrumb`，占的就是 AdminLTE 顶栏那几项 `d-none d-md-block` 的位置）；窄屏（< md 768px）不渲染，顶栏只留汉堡和图标；
- **大标题**在内容区上方（`components/PageHeader`，对齐 `.app-content-header`），挂在 `BasicLayout` 的 `<Outlet />` 上方；它是布局内每页唯一的 `h1`（字号仍取 h3 那一档，只换语义不动外观），页内次级标题从 h4 起（登录页没有标题区，自己那行是 h3）。

两者都查 `router/meta.ts`，**业务页不用各自写**，加页面只要登记一行：

```diff web/src/router/meta.ts
+  "/system/roles": { title: "角色管理", parent: "/system" },
```

- 标题与上级只有这一份来源：侧栏菜单的文案也走 `titleOf()`，改一处两边同步；
- `parent` 指分组路径（`/system` 这类没有路由的条目），面包屑里只显示文字不给链接；唯一带链接的是第一级「首页」（站内 `<Link>`，不整页刷新）；
- 当前页就是首页时不摆面包屑——只剩孤零零一级没有信息量；
- 没登记的路径（404 页、组件预览的 `/dev/*`）整块不渲染，`crumbsFor()` 返回 `null`；
- 断点判定统一走 `hooks/useAtLeast.ts`（`lg`=992 侧栏、`md`=768 昵称与面包屑），首帧直接问 `matchMedia`，免得窄屏闪一帧宽屏布局。

顶栏本身是**不透明底 + 1px 下划线**（AdminLTE 的 `.app-header` 就是 `bg-body` + `border-bottom`，不是透明悬浮）：底色取 `styles/theme.ts` 的 `headerBg(mode)`，下划线用 `var(--ant-color-border-secondary)`（主题已开 `cssVar`，暗色自动换成 `rgba(255,255,255,.1)`）。sticky 时页面从顶栏底下滚过去不会透上来。

## 5. 开发指南

### 加页面（前端）

1. `pages/` 下新建组件（默认导出）；路由经 `router/index.tsx` 的 `page()` 注册即自带 `errorElement` 兜底（`RouteError`）——页面渲染抛错只替换内容区，布局与菜单保持可用，懒加载 chunk 因部署换代拉不到时提示重新加载，页面标题区自动有；
2. `router/index.tsx` 的布局子路由注册 path——布局子路由统一走 `lazy(() => import(...))` 做路由级分包（首屏不下发该页的 antd 组件），Suspense 兜底已在 `BasicLayout` 的 `<Outlet />` 上；`/login` 与 `*` 保持静态导入（首屏/兜底不该多一次往返）。
3. `router/meta.ts` 登记标题与上级（页面标题区与面包屑靠它，见 §4）；
4. `router/BasicLayout.tsx` 的 `items` 加菜单项（文案用 `titleOf(path)`，别再手打一遍），需要角色门槛的用 `allows(roles, "admin")` 控制显隐；
5. 按钮级权限包 `<Auth roles={["admin"]}>`；
6. 表格默认直接用 antd `Table`；要批量启停/删除就把组件换成 `BatchTable` 并传 `batchActions`（见 §4「批量操作」），不传就没有勾选列（窄屏的横向滚动它已经兜好了）。

### 组件预览（仅开发模式）

`pnpm dev` 起来后侧栏多出「组件预览」，八个二级页：通用 / 布局 / 数据录入 / 数据展示 / 反馈 / 导航 / 图表 / 业务组件。每个卡片右上角标了它在业务里的出处（`项目里用在 pages/system/Users.tsx`），`BatchTable` 批量启停、`Upload` 头像、`DatePicker` 时间过滤这些示例用的就是业务里那套封装；切主题时标签色阶、Alert 色块、图表配色（G2 的 `classicDark`）都跟着变。最后那页「业务组件」演示模板自带的封装（`Auth`、`BatchTable`、`ChangePasswordModal`、`Hint`、`ThemeToggle`，以及 `router/meta.ts` 那套标题区约定），渲染的是 `src/components` 里那份本体、不是预览复刻，所以这里点「打开改密码弹窗」会真的走 `PUT /auth/password`。正式包里这一整块不存在：

- 代码全在 `web/dev/preview/`，`web/src/` 只有两处引用它——`router/index.tsx` 挂路由、`router/BasicLayout.tsx` 挂菜单，两处都写成 `...(import.meta.env.DEV ? xxx() : [])`；
- 打包时 Vite 把 `import.meta.env.DEV` 换成字面量 `false`，三元折叠成 `[]`，`previewRoutes()` / `previewMenu()` 成为未引用；`dev/preview/index.tsx` 顶层只有类型、常量与函数声明（`lazy()` 写在函数体内，不在顶层执行），没有副作用，Rollup 于是整块摇掉：`dist/` 里搜不到「组件预览」，直接访问 `/dev/*` 落到 `*` 路由出 404 页；
- 只被预览引用的依赖同样不进包（预览页本身摇掉了，引用它的依赖也就没人引）。**这条现在对 `@ant-design/charts` 不成立**：仪表盘的近 14 天趋势图用的就是它，所以它是正经 `dependencies`。代价实测过——异步 chunk 1.46 MB（gzip 427 KB），`du -sh dist` 从 1.6M 涨到 3.0M；靠 `lazy(() => import(...))` 把它挡在首屏之外，只有打开仪表盘才下（`src/components/TrendChart.tsx`）；
- 加一页：`dev/preview/` 下新建默认导出组件，再在 `index.tsx` 的 `entries` 里加一行，菜单和路由都由它派生；`dev/preview/preview.test.ts` 钉住「菜单 key == 路由路径」，写错侧栏就永远选不中。

### 加接口（后端）

1. `api/` 下写 handler，返回 `ok(data)` / `ok_empty()`，错误用 `AppError` 五变体；
2. `api/mod.rs` 挂载：仅需登录态 → `plain_authed`；要角色门槛 → 新开一组路由，**层序必须** `.route_layer(auth_layer)` 在内、`.layer(required_role(Role::X))` 在外（写反则角色判定被整体跳过，见 [AUTH.md](AUTH.md) §3）；
3. DTO 用 `validator` derive，`ValidationErrors` 会自动转 40000；
4. 同步更新 `docs/API.md` 与前端 `api/types.ts`——文档里的 `#### METHOD /api/...` 标题要和路由表对得上，§7 的契约漂移测试会双向检查。

### 加审计（给某个接口开审计）

在 `api/mod.rs` 给目标 MethodRouter 挂 `audit_layer` 即可，去掉即关（默认不审计任何接口）：

```rust
// 整个方法审计
.route("/biz-config", get(biz_config::get).put(biz_config::put.layer(audit_layer.clone())))
// 只审计某个方法（如仅删除、不审计编辑）
.route("/users/{id}", put(users::update).delete(users::remove.layer(audit_layer.clone())))
```

`audit_layer` 记录 操作人 / 方法 / 路由路径 / HTTP 状态 / 耗时 / IP，失败请求也记。必须挂在 `auth_layer` 之内（读 `AuthUser`），对具体接口 `.layer(...)` 天然满足。详见 [DB.md](DB.md) §9。

### 加角色

1. `server/src/auth/role.rs`：`Role` 加枚举分支 + `rank/code/name`（match 穷尽会提示所有必改处）；
2. `web/src/auth/role.ts`：`RoleCode` 与 `ROLE_RANK` 同步加（手工镜像，两边必须同改）；
3. 前端展示用的角色中文名走 `GET /api/roles` 字典，无需硬编码。

### 前端请求约定

`api.get/post/put/delete<T>(url, ...)` 已拆信封直接返回 `data`；`code != 0` 会弹 message 并 reject，业务代码只需处理成功分支与 `isPending/isError`（react-query）。

## 6. 构建与部署

```bash
# 1. 前端产物
cd web && pnpm build            # 输出 web/dist

# 2. 后端二进制（自动托管 ../web/dist，含 SPA fallback）
cd server && cargo build --release
RTP_JWT_SECRET=<强随机> ./target/release/rtemp-server
```

单二进制即整站：`http://<host>:8080` 同时提供页面与 API，无跨域问题（此时 `RTP_CORS_ORIGINS` 可留空）。`RTP_STATIC_DIR` 指到别处的产物目录亦可。

**服务端时区就是"哪一天"的口径**：库里存瞬时，Rust 侧用 `DateTime<Local>`，所以仪表盘趋势的分桶、审计日志里裸日期筛选（`from=2026-12-23`）展开的整日区间都跟进程时区走（选型见 DB.md §3）。部署时显式写死，别让它跟着宿主机的 `localtime` 漂：容器加 `-e TZ=Asia/Shanghai`，systemd 加 `Environment=TZ=Asia/Shanghai`。换时区不用迁数据，重启即生效。

静态产物响应头由后端直接给好，不必再配 nginx：

- **压缩**：最外层 `CompressionLayer`（gzip + brotli，级别 4）。实测整站首屏 12 个文件传输 351 kB（原文 ~1 MB）；级别不用各算法默认值（br 默认 11）是因为 300 kB 的 react chunk 压一次要 ~100ms CPU/请求。小响应由 tower-http 默认谓词跳过。
- **缓存**：`/assets/*`（文件名带内容 hash）与 `/uploads/*`（UUID 文件名）→ `public, max-age=31536000, immutable`；`index.html` 与 SPA 兜底路由 → `no-cache`（每次校验 ETag）。**这条是分包的前提**：index.html 若被缓存，部署后浏览器仍引用旧 hash 的 chunk，直接 404。
- **`/api/*` 一律不带 `Cache-Control`**：HTTP 缓存键只有 URL（`Authorization` 不参与），而 API 是实时数据。给 `/api/auth/me` 打 immutable 会让换人在同一浏览器登录后读到上一个身份，改过的昵称/配置/审计在浏览器里最长一年不可见——`http_tests::api_responses_are_not_immutable_cached` 钉住这条。
- 前面真有 CDN/nginx 时，可改为构建期预压缩（`vite-plugin-compression` 出 `.br`/`.gz` + tower-http `precompressed` 特性），省掉每请求现压。

生产检查单：

- [ ] `RTP_JWT_SECRET` 已换强随机值
- [ ] 种子账号 admin 密码已改——没改的话仪表盘顶部会一直挂着"还在用出厂默认口令"的警告（`/api/dashboard/summary` 的 `default_password_in_use`），点「立即修改」即可
- [ ] 日志降噪：release 构建默认已是 `info`；要更静就 `RTP_LOG_CONSOLE_LEVEL=warn`（§3.2）
- [ ] access log 出厂就开着（每请求一行，100 rps ≈ 1.9 GB/天）：确认 `access_file` 所在卷有容量告警、`file_keep_days` 不是 0；不需要就 `RTP_LOG_ACCESS=false`，那层中间件会整个不挂（§3.2）
- [ ] 需要留档就打开 `RTP_LOG_FILE=true` 并确认 `RTP_LOG_FILE_KEEP_DAYS`（默认 14 天）与磁盘水位；容器里也可以只留 stdout 交给平台采集。`file_dir` 默认 `./logs`（相对启动目录），换路径要指到持久化卷
- [ ] 两条通道都开时同一份日志落两处：docker 要给 log driver 设 `--log-opt max-size=… --log-opt max-file=…`（json-file 默认无上限，只有文件那份会回收），或干脆 `RTP_LOG_CONSOLE=false` 只留文件。systemd 必须写 `WorkingDirectory=`（否则 cwd 是 `/`，`./logs` 会落在根分区），或直接用绝对路径 `RTP_LOG_FILE_DIR=/var/log/rtemp`
- [ ] 服务端时区已显式指定（`TZ=Asia/Shanghai`），趋势图与审计裸日期筛选的"今天"由此决定（§6）
- [ ] `RTP_DB_MAX_CONNECTIONS` 按实例数与 PG `max_connections` 核算（§3.1）
- [ ] `RTP_UPLOAD_DIR` 指向持久化卷并纳入备份（上传的头像不在数据库里，只备库会丢图）；多实例共享上传要换共享存储或对象存储
- [ ] 探针分开设：liveness 用 `GET /api/health`（不查库，库断了也 200），readiness 用 `GET /api/ready`（探库，失败 503 → LB 摘流量）。把 ready 当 liveness 会在数据库抖动时把好进程反复杀掉

## 7. 测试

```bash
make check                         # 一把梭：后端 fmt+clippy+test，前端 lint+test+build
make server-check                  # 只跑后端
make web-check                     # 只跑前端

cd server && cargo test            # 后端单测 + HTTP 层测试
cd server && cargo test -- --ignored --test-threads=1   # PG 集成测试（需 RTP_TEST_DATABASE_URL；必须串行，见 DB.md §7）
cd web && pnpm lint                # oxlint（hooks 正确性 + 可疑写法，见 TECH.md 工具链）
cd web && pnpm test                # 前端单测（vitest：role 逻辑 + http 信封拦截器）
cd web && pnpm build               # tsc 类型检查 + 构建
```

`cargo test` 里有个防漂移的钉子：`api::contract_tests::api_doc_and_route_table_agree` 解析 `docs/API.md` 的 `#### METHOD /api/...` 标题与 `api/mod.rs` 的 `.route(...)` 路由表，双向比对（参数段名 `{id}`/`{uid}` 视为同一位置）。文档写了但路由没有、或路由有而文档没写，都会失败并打印差集——改接口时不必指望人记得同步文档。

## 8. 常见问题

| 现象 | 原因与解法 |
| --- | --- |
| `pnpm install` 报 engine 不满足 | Node < 22.22（react-router 8 约束），升级 Node |
| 端口占用 | 后端 `RTP_PORT=8081`；前端 `pnpm dev --port 5174` 并同步 `RTP_CORS_ORIGINS` |
| 登录后接口全 401 | `RTP_JWT_SECRET` 中途改过，旧 token 验签失败，清 localStorage 重登 |
| 登录返回 42900 | 两种闸：同一客户端超过 10 次/分钟（`LoginLimiter`），或 15 分钟内口令连错 5 次（`LoginLockout`，按客户端 IP 与用户名两个维度分别记）。等冷静期过去或改 `src/rate.rs` 顶部阈值。反代部署先把 `RTP_TRUSTED_PROXIES` 配好，否则"同一客户端"退化成"全站同一个代理 IP"（见 §3.1） |
| release 构建拒绝启动 | 出厂 JWT 密钥 fail-fast：注入 `RTP_JWT_SECRET` 或显式 `RTP_ALLOW_DEV_JWT_SECRET=true` |
| 刚改完密码/被停用就 401 | 正常：吊销黑名单立即生效（AUTH.md §3）。重启服务会清空缓存，重启前被吊销的 token 重新可用直到自然过期 |
| 暗色主题四周白边 | 自定义全局样式覆盖了 `html/body` 底色（antd 变量作用域不含 body），参考 `web/src/styles/global.css` |
| 启动报"数据库连接失败" | PG 未启动或连接串不对：`brew services list` 确认 `postgresql@17 started`；或临时 `cargo run --features memory-store` |
| 415 Expected request with Content-Type | 手搓 curl 忘了 `-H 'Content-Type: application/json'`，前端 axios 无此问题 |
| 找不到日志文件 | 文件通道出厂默认关（`RTP_LOG_FILE=false`）；打开后落在 `file_dir`，默认相对启动目录的 `./logs`（即 `server/logs/`） |
| 日志/审计里的 IP 全是同一个地址 | 那是反代的地址：`RTP_TRUSTED_PROXIES` 出厂是空表（谁都不信，XFF 一律忽略），把代理的 IP/网段填进去才会取 `X-Forwarded-For`（§3.1、`src/client_ip.rs`）。填了之后仍然全是代理 IP → 表里写的网段不对，或对端根本不是它 |
| 配了级别却没效果 | 优先级是 `*_LEVEL` > `RUST_LOG` > 构建默认；另外裸词是 target 名不是级别（`nfo` 这种拼错不报错但一条不打），见 §3.2 |
| 启动报"日志无处可去" | `console` 与 `file` 被同时关掉了，至少留一条 |
