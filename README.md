# rtemp

Rust (axum + sqlx + PostgreSQL) + React (antd) 后台管理模版。角色权限为代码级枚举（role 颗粒度），业务配置落库、UI 可编辑热生效（`--features memory-store` 可无库运行）。

## 文档

- [docs/USAGE.md](docs/USAGE.md) — 使用文档（启动、配置、权限矩阵、扩展指南、部署）
- [docs/TECH.md](docs/TECH.md) — 技术选型、工具链与运行环境
- [docs/API.md](docs/API.md) — 接口契约
- [docs/AUTH.md](docs/AUTH.md) — role 权限抽象设计
- [docs/DB.md](docs/DB.md) — 数据库设计（users + biz_config，业务配置落库）
- [docs/TODO.md](docs/TODO.md) — 待办（下一件事：日志双通道 + 级别分设 + 文件滚动）

## 环境

- Node 26 LTS（`.nvmrc`，下限 22.22，见 TECH.md）+ pnpm 10（`npm i -g pnpm@10`）
- Rust stable（1.100+）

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

## 测试

```bash
cd server && cargo test    # 后端单测 + HTTP 层测试（PG 集成测试见 docs/USAGE.md）
cd web && pnpm test        # 前端单测（vitest：role 逻辑 + http 信封拦截器）
cd web && pnpm build       # tsc 类型检查 + vite 构建
```
