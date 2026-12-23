# 待办

> 只记"下次要做"的事；做完就把该条删掉，定稿的设计写进对应的正式文档（USAGE / TECH / API），别留在这里。

**当前无待办。**

## 候选（还没排期，动之前先确认要不要做）

- **`/api/*` 的 access log**：现在没有每请求一行日志（`tower_http` 的 `TraceLayer` 没挂），只有创建/删除/改密这类事件的 `info!`。要加就得同时定：只给 `/api` 前缀记（静态资源与 `/uploads` 不记）、放哪个通道、什么级别——加了就是每请求一行，文件日志量直接翻几十倍，与 `file_level` 默认值得一起定（USAGE §3.2）。
- **日志级别热调**：现在改级别要重启。`EnvFilter` 自带 `reload`  handle（`tracing_subscriber::reload`），可以挂到超级管理员的系统设置里；代价是多一层间接与一个全局句柄。
- **命名时区支持**：现在"哪天"的口径 = 服务端进程时区（`DateTime<Local>`，见 DB.md §2）。要按**用户各自的时区**看数据（或部署在带夏令时的时区、要求切换日也精确），得引入 `chrono-tz` 并给连接池 `after_connect` 里 `set time zone`——sqlx 0.9 没有 `DateTime<chrono_tz::Tz>` 的 `Decode` 实现，得自己包 newtype。等真有跨时区用户再做。
