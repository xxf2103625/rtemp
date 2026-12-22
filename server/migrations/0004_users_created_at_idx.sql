-- 分页排序索引（设计见 docs/DB.md §3）。
-- 缺它时 `order by created_at desc, id desc` 走全表排序：实测 20 万行
-- `Sort Method: external merge  Disk: 2544kB`（排序落盘），深翻页 51ms。
-- 建索引后同一查询走 index scan，排序消失。

create index if not exists users_created_at_idx on users (created_at desc, id desc);
