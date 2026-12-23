# 本地检查入口（不挂 CI，理由见 docs/TECH.md 工具链一节）：改完跑 make check，绿了再提交。
# 拆成 server-check / web-check 是为了只改一边时不用等另一边。
.PHONY: check server-check web-check fmt

check: server-check web-check

server-check:
	cd server && cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test

web-check:
	cd web && pnpm lint && pnpm test && pnpm build

# 只格式化后端（rustfmt）；前端格式没有独立工具，靠 .editorconfig 兜底
fmt:
	cd server && cargo fmt
