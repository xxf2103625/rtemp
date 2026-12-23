# 待办

> 只记"下次要做"的事；做完就把该条删掉，定稿的设计写进对应的正式文档（USAGE / TECH / API），别留在这里。

## 主题切换（下次先做这个）

- **改回单个图标按钮**：顶栏现在是三档 Segmented（浅色 / 深色 / 跟随，`web/src/components/ThemeToggle.tsx`），改回一个图标按钮点着轮换（浅色 → 深色 → 跟随），当前档仍要在 tooltip/aria-label 里说清（含"跟随系统时现在是哪一档"）。
- **没有缓存时默认跟随系统**：两处默认值要一起改成 `system`，只改一处会出现"首帧亮、挂载后闪成暗"——`web/src/store/theme.ts` 的初始 `mode: "light"`，以及首帧脚本 `web/public/theme-boot.js` 的 `var mode = "light"`。
- **改主题要落浏览器缓存**：这条现在**已经成立**（`store/theme.ts` 用 zustand persist 写 `localStorage["rtemp-theme"]`，`setMode` 即时落盘，`theme-boot.js` 读的就是同一个键，契约由 `src/store/theme.test.ts` 钉住）。做上面两条时别顺手把它改成"关闭时才写"或换键名；真要换键就得同时改首帧脚本，否则老用户的偏好会被当成"没有缓存"。

## 候选（还没排期，动之前先确认要不要做）

- **日志级别热调**：现在改级别要重启。`EnvFilter` 自带 `reload`  handle（`tracing_subscriber::reload`），可以挂到超级管理员的系统设置里；代价是多一层间接与一个全局句柄。
- **上传件孤儿文件回收**：`api/upload.rs` 只写不删——换头像、删号留下的文件永远留在 `upload_dir`，库里 `users.avatar` 是唯一引用。做法与保留期清理同构（`src/retain.rs` 那种定时任务）：取 `select avatar from users` 的引用集合，扫目录删掉不在集合里、且 mtime 早于 N 小时的文件。N 必须大于"上传到写库"的最长间隔（否则删掉刚上传还没保存的文件）；误删的代价是头像全裂，所以第一版先只 warn 不删，跑几天看清单再放开。
- **命名时区支持**：现在"哪天"的口径 = 服务端进程时区（`DateTime<Local>`，见 DB.md §3）。要按**用户各自的时区**看数据（或部署在带夏令时的时区、要求切换日也精确），得引入 `chrono-tz` 并给连接池 `after_connect` 里 `set time zone`——sqlx 0.9 没有 `DateTime<chrono_tz::Tz>` 的 `Decode` 实现，得自己包 newtype。等真有跨时区用户再做。
