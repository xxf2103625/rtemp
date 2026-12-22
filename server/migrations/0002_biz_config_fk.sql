-- biz_config.updated_by 外键改为 on delete set null（docs/DB.md §3）。
-- 原约束 NO ACTION：删掉"最后编辑过业务配置的用户"必然 FK 违反 → HTTP 500，
-- 且该用户永远删不掉（save 会把三行 updated_by 全刷成操作人）。
-- 编辑人属追溯信息，随用户删除置空即可。

alter table biz_config drop constraint biz_config_updated_by_fkey;

alter table biz_config add constraint biz_config_updated_by_fkey
  foreign key (updated_by) references users (id) on delete set null;
