# rtemp

Rust (axum + sqlx + PostgreSQL) + React (antd) 后台管理模版。角色权限为代码级枚举（role 颗粒度），业务配置落库、UI 可编辑热生效（`--features memory-store` 可无库运行）。

## 文档

- [docs/USAGE.md](docs/USAGE.md) — 使用文档（启动、配置、权限矩阵、扩展指南、部署）
- [docs/TECH.md](docs/TECH.md) — 技术选型、工具链与运行环境
- [docs/API.md](docs/API.md) — 接口契约
- [docs/AUTH.md](docs/AUTH.md) — role 权限抽象设计
- [docs/DB.md](docs/DB.md) — 数据库设计（users + biz_config，业务配置落库）
- [docs/TODO.md](docs/TODO.md) — 待办（做完即删）

## 环境

- Rust：版本与组件由 `rust-toolchain.toml` 钉住（rustc 1.100.1 + rustfmt/clippy），rustup 会自动对齐，不用口头约定版本
- Node 26 LTS（`.nvmrc`，下限 22.22，见 TECH.md）+ pnpm 10（`npm i -g pnpm@10`）
- PostgreSQL 17（brew 服务即可，无容器；建角色与库见 [docs/USAGE.md](docs/USAGE.md) §1）

## 开发

```bash
# 后端（默认 :8080，种子账号 admin/admin123、viewer/viewer123）
cd server && cargo run

# 前端（默认 :5173，/api 代理到 :8080）
cd web && pnpm install && pnpm dev
```

默认值在 `server/config/default.yaml`（`runtime` + `biz` 两段），`RTP_*` 环境变量覆盖（可放 `server/.env`）：`RTP_HOST`、`RTP_PORT`、`RTP_JWT_SECRET`、`RTP_JWT_EXPIRES_SECS`、`RTP_CORS_ORIGINS`、`RTP_STATIC_DIR`。

## 构建与部署

```bash
cd web && pnpm build          # 产物 web/dist
cd server && cargo build --release
# release 构建拒绝出厂 JWT 密钥启动（防公开密钥伪造 token），必须注入真实密钥：
RTP_JWT_SECRET=<强随机> ./target/release/rtemp-server  # 自动托管 ../web/dist（SPA fallback），单二进制部署
```

## 检查

```bash
make check         # 一把梭：后端 fmt + clippy + test，前端 lint + test + build
make server-check  # 只跑后端
make web-check     # 只跑前端
```

不挂 CI（理由见 [docs/TECH.md](docs/TECH.md) 工具链一节），提交前跑 `make check`。拆开记：
`cargo fmt` / `cargo clippy --all-targets --all-features -- -D warnings` / `cargo test`；
`pnpm lint`（oxlint）/ `pnpm test`（vitest）/ `pnpm build`（tsc + vite）。
PG 集成测试要 `RTP_TEST_DATABASE_URL` 且必须串行，见 [docs/DB.md](docs/DB.md) §7。
