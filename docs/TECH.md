# rtemp 技术选型

> 2026-12-21 定稿。版本均为当日 crates.io / npm registry 最新稳定版。
>
> 文档索引：[USAGE.md](USAGE.md)（使用文档）· 本文件（选型与环境）· [API.md](API.md)（接口契约）· [AUTH.md](AUTH.md)（role 级权限抽象设计）· [DB.md](DB.md)（数据库设计）。

## 工具链

| 工具 | 版本 | 说明 |
| --- | --- | --- |
| rustup | 1.29.4 | 本次已更新 |
| rustc / cargo | 1.100.1 (2026-11-25) | stable，本次已更新；**由 `rust-toolchain.toml` 钉住**（含 rustfmt/clippy 组件），fork 出去不用口头约定版本 |
| Node.js | 26.15.1（Active LTS）| 本次由 22.17.0 经官方 pkg 升级（/usr/local/bin）；项目基线 >=22.22 |
| npm | 11.21.3 | 随 Node 26 |
| pnpm | 10.34.10 | `npm i -g pnpm@10`；Node 26 起 corepack 不再内置，旧断链 shim 已清理 |
| PostgreSQL | 17.11（brew services） | 开发库，无容器（见 USAGE §1） |
| 前端静态检查 | oxlint 1.99.0（`pnpm lint`） | **不用 eslint**：typescript-eslint 8.77 在 import 时就硬拒 TS 7（peer 上限 <6.1，本项目 typescript 7.1.2），没有能解析本项目 TS 的 eslint parser。等它支持 TS 7 再评估换回 eslint + typescript-eslint |

本地检查入口是 `make check`（fmt + clippy + `cargo test` + `pnpm lint` + `pnpm test` + `pnpm build`），提交前跑它。不挂 CI 是刻意的决定：模版阶段流水线是负担，把同一组命令收进一个目标就够。

## 前端运行环境（Node 版本依据）

antd 6 本身几乎不设限（官方文档仅要求 Node v16+，`antd` 包无 engines 字段，`@ant-design/cli` 要求 >=20）。真正的下限来自配套工具链的 engines 声明（2026-12-21 查自 npm registry）：

| 包 | engines.node | 说明 |
| --- | --- | --- |
| react-router 8.5.5 | >=22.22.0 | **最严约束，决定项目下限** |
| vite 8.4.4 | ^20.19.0 \|\| >=22.12.0 | |
| typescript 7.1.2 | >=16.20.0 | |
| pnpm 10.34.10 | >=18.12 | |
| antd 6.7.4 | 无 | 跟随 React 19 / Vite 8 |
| react 19.3.1 / zustand 5.1 / react-query 5.108 | 无实质约束 | |

Node.js 官方支持状态（2026-12，新发布节奏：每年 4 月一个大版本、10 月转 LTS）：

| 版本线 | 最新 | 状态 |
| --- | --- | --- |
| 26 LTS (Lithium) | 26.15.1 | Active LTS，推荐 |
| 24 LTS (Krypton) | 24.24.0 | Maintenance LTS，可作低版本兜底 |
| 22 LTS (Jod) | 22.24.0 | 维护末期，EOL 临近（2027-04） |
| 20 LTS (Iron) | 20.20.2 | 已退出支持 |

结论：

- 项目 `engines.node = ">=22.22.0"`（react-router 8 硬约束），`.nvmrc` 固定 `26.15.1`，部署镜像建议 `node:26-alpine`。
- 本机已按方案 ① 升级到 26.15.1（SHA256 校验通过）。附注：Node 26 的 pkg 不再内置 corepack，且升级会残留 /usr/local/bin 下指向已删除 corepack 的断链 shim（pnpm/pnpx/yarn/yarnpkg），需手动清理后以 `npm i -g pnpm` 安装。

## 后端

| 依赖 | 版本 | 用途 |
| --- | --- | --- |
| axum | 0.8.9 | HTTP 框架 |
| tokio | 1.55.0 | 异步运行时 |
| sqlx | 0.9.1 | PostgreSQL 驱动 + 迁移（runtime 查询，构建期不要求数据库在线） |
| jsonwebtoken | 12.0.0 | JWT（HS256） |
| argon2 | 0.6.0 | 密码哈希 |
| validator | 0.21.0 | 入参校验 |
| serde / serde_json | 1.0.230 | 序列化 |
| tower-http | 0.7.1 | CORS、Trace、静态文件（生产托管前端产物） |
| tracing / tracing-subscriber / tracing-appender | 0.1.45 / 0.3.24 / 0.2 | 日志：控制台与文件双通道、按天滚动（USAGE §3.2） |
| dotenvy | 0.15.7 | `.env` 注入 `RTP_*` 覆盖项（默认值在 YAML，env 只做覆盖） |
| serde_yaml_ng | 0.10 | `config/default.yaml` 解析（runtime + biz 默认值唯一入口；serde_yaml 官方后继） |
| mimalloc | 0.1.52 | 全局分配器 |
| chrono / uuid | 最新 | 时间 / 主键 |

约定：

- 统一响应信封 `{ "code": 0, "msg": "ok", "data": ... }`，业务错误用非零 code + 对应 HTTP 状态码。
- 分页响应 `data = { "list": [...], "total": n }`，入参 `page`（1 起）/ `size`。
- SQL 采用运行时 `sqlx::query` + `Row` 映射，保证 clone 后 `cargo run` 即可跑；追求编译期校验可自行切换 `query!` + `sqlx prepare`。
- 迁移用 `sqlx migrate`，文件在 `server/migrations/`；迁移只建表不放种子（用户种子 Rust 启动期幂等写入、业务配置默认值按 YAML 缺行补插，见 DB.md §4/§5）。
- 初始选型中的 `axum-extra`、`utoipa`+`swagger-ui`（OpenAPI 文档）未引入，接口契约以 docs/API.md 为准；引入时再回表登记。

## 前端

| 依赖 | 版本 | 用途 |
| --- | --- | --- |
| react / react-dom | 19.3.1 | UI |
| typescript | 7.1.2 | 原生编译器（tsgo） |
| vite | 8.4.4 | 构建 |
| antd | 6.7.4 | 组件库（表格/表单/权限） |
| react-router | 8.5.5 | 路由 |
| zustand | 5.1.0 | 客户端状态（token、用户信息、菜单） |
| @tanstack/react-query | 5.108.9 | 服务端状态 |
| axios | 1.22.0 | HTTP 客户端（拦截器统一拆信封、401 跳登录） |
| dayjs | 1.11.23 | 时间处理（antd 官方搭配） |
| @ant-design/charts | 2.6.7 | 仪表盘趋势折线 + 组件预览的折线/面积/柱/环图（底层 G2 v5）。**懒加载**成独立 chunk：1.46 MB / gzip 427 KB，只有仪表盘会下它 |

约定：

- 权限模型：颗粒度为 role（见 AUTH.md），前端按 `UserMe.roles` 做路由守卫 + `<Auth roles={...}>` 按钮级控制；菜单由前端路由表声明、按角色过滤，不做后端动态菜单（模版保持轻）。
- 开发期 Vite 代理 `/api -> http://localhost:8080`；生产构建产物 `web/dist` 由 axum `ServeDir` 托管，单二进制部署。
- 组件预览（`web/dev/`）与业务代码分目录，只在开发模式挂载：`web/src/` 里挂路由和挂菜单的两处引用都包在 `import.meta.env.DEV` 里，生产构建整块摇掉（细节与验证见 USAGE §5）。

## 结构

```tree
rtemp/
├── server/            # Rust 单 crate（axum 服务），独立 crate，不是 cargo workspace
│   └── migrations/    # sqlx 迁移 + 种子数据
├── web/               # React 前端，单包（pnpm 10，没有 pnpm-workspace.yaml）
│   ├── src/           # 业务代码
│   └── dev/           # 组件预览：仅开发模式，生产包摇掉
├── docs/              # TECH.md / API.md / AUTH.md / DB.md / USAGE.md
├── rust-toolchain.toml # 钉住 rustc 版本与组件（见下表说明）
├── .editorconfig      # 编辑器基线（缩进/换行，Rust 格式仍由 rustfmt 管）
└── Makefile           # make check：fmt + clippy + 前后端测试 + 前端构建
```

数据库不带容器：本机 brew PostgreSQL 17（`brew services start postgresql@17`），
建库命令见 USAGE §1；`--features memory-store` 可完全无库跑。

## 鉴权与 RBAC

- 登录换 JWT（access token，默认 24h，模版不引入 refresh token）；claims 携带 `sub` + `roles`，鉴权全程无 DB。即时吊销走进程内黑名单（条目 TTL = token 有效期），热路径仍不查库（AUTH.md §3）。
- 颗粒度为 role：角色是 Rust 代码级枚举（`super_admin / admin / viewer`，带 rank 层级），不落库、无动态权限表；设计见 [AUTH.md](AUTH.md)，接口约束见 [API.md](API.md)。
- 数据库已实现：[DB.md](DB.md)（`users` + `biz_config` 两表，sqlx migrate 启动期自动执行；角色仍为代码枚举不落库）。`--features memory-store` 切内存实现（单测/无库开发）。
