import { useEffect, useState, type Key } from "react";
import { App, Button, Popconfirm, Space, Table, Typography, type TableProps } from "antd";

/** 一个批量动作。只有页面显式传进 `batchActions` 时它才存在 */
export interface BatchAction<T> {
  key: string;
  label: string;
  danger?: boolean;
  /** 给出则点击后先弹确认（文案可依赖当前选中行，例如带上条数） */
  confirm?: (rows: T[]) => string;
  /** 当前选中集能否执行该动作（默认：有选中就行）。false 时按钮禁用 */
  enabled?: (rows: T[]) => boolean;
  /**
   * 执行动作。内部自己决定并发与提示（失败条数等）；reject 视为失败，
   * 组件不会清空勾选，方便就地重试。
   */
  run: (rows: T[]) => Promise<void>;
}

export interface BatchTableProps<T> extends TableProps<T> {
  /**
   * 传了就开启批量能力（多一列勾选 + 顶部动作条）；不传就是普通 `<Table>`，
   * 行为与不包这层完全一致——批量是页面的可选功能，不是全局默认。
   */
  batchActions?: BatchAction<T>[];
}

/// 缺 rowKey 的告警只打一次（keyOf 每行每次渲染都会走）
let warnedNoRowKey = false;

/**
 * 动作当前能不能执行：有勾选 + 页面给的 `enabled` 谓词放行。
/**
 * 动作当前能不能执行：有勾选 + 页面给的 `enabled` 谓词放行。
 * 抽成函数只为可测；组件里只做渲染与状态。
 */
export function isActionUsable<T>(action: Pick<BatchAction<T>, "enabled">, selected: T[]): boolean {
  return selected.length > 0 && (action.enabled?.(selected) ?? true);
}

/**
 * 本页主键序列，作为"数据换了"的信号：`dataSource` 每次渲染都是新数组，
 * 直接依赖引用会把刚勾上的 selection 立刻清掉；比主键序列才稳定。
 */
export function pageSignature<T>(rows: T[], keyOf: (row: T) => Key): string {
  return rows.map((r) => String(keyOf(r))).join("|");
}

/**
 * antd Table 的薄封装，只多一件事：把"批量选择 + 批量动作"做成可选能力。
 *
 * 勾选只在当前页有效：数据一换（翻页、换搜索词）就清空，避免看不见的行被顺手批量掉。
 * 行主键取自 `rowKey`（字符串或函数），与 antd 同一套约定。
 */
export default function BatchTable<T extends object>({
  batchActions,
  ...table
}: BatchTableProps<T>) {
  const [keys, setKeys] = useState<Key[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const { message } = App.useApp();
  const data = (table.dataSource ?? []) as T[];

  const keyOf = (row: T): Key => {
    const rk = table.rowKey;
    if (typeof rk === "function") return (rk as (r: T) => Key)(row);
    if (typeof rk === "string") return (row as Record<string, Key>)[rk];
    // 没主键时勾选会静默失效（签名恒定、selected 恒空、按钮永久禁用），
    // 新页面接入最容易踩；只叫一次，别每行每次渲染都刷日志
    if (!warnedNoRowKey) {
      warnedNoRowKey = true;
      console.error("BatchTable: 批量能力需要 rowKey（字符串字段名或取主键的函数）");
    }
    return "";
  };

  // 依赖"本页主键序列"而不是 dataSource 引用：后者每次渲染都是新数组，
  // 直接依赖它会把刚勾上的 selection 立刻清掉
  const pageKeys = pageSignature(data, keyOf);
  useEffect(() => {
    setKeys([]);
  }, [pageKeys]);

  const selected = data.filter((r) => keys.includes(keyOf(r)));

  /**
   * 窄屏兜底：列宽合计超过视口时，antd 默认把超出部分裁掉又不可横向滚动，手机上
   * 根本够不到最后的操作列（实测 390px 下用户管理页被裁掉 331px）。给 max-content
   * 的横向滚动，等价于 AdminLTE 的 `.table-responsive`；桌面 max-content ≤ 容器，
   * 不产生滚动条。页面自己传了 scroll 就听页面的。
   */
  const scroll = table.scroll ?? { x: "max-content" as const };

  if (!batchActions?.length) return <Table<T> {...table} scroll={scroll} />;

  const exec = async (action: BatchAction<T>) => {
    // 确认弹层是非受控的：弹层停留期间数据刷新会把 keys 清空，但弹层不会自己关，
    // 用户点"确认"时 selected 可能已经是空的——直接跑会把 0 行报成执行成功
    if (!selected.length) {
      message.info("勾选已清空，请重新选择");
      return;
    }
    setBusy(action.key);
    try {
      await action.run(selected);
      setKeys([]);
    } catch {
      // 失败原因由 run 内部提示过（走的是统一 http 拦截器），这里只保留勾选
    } finally {
      setBusy(null);
    }
  };

  return (
    <>
      <Space wrap align="center" style={{ marginBottom: 12 }}>
        <Typography.Text type={selected.length ? undefined : "secondary"}>
          {selected.length ? `已选 ${selected.length} 项` : "勾选行后可批量操作"}
        </Typography.Text>
        {batchActions.map((action) => {
          const usable = isActionUsable(action, selected);
          const button = (
            <Button
              size="small"
              danger={action.danger}
              disabled={!usable || (busy !== null && busy !== action.key)}
              loading={busy === action.key}
              onClick={action.confirm ? undefined : () => void exec(action)}
            >
              {action.label}
            </Button>
          );
          return action.confirm ? (
            <Popconfirm
              key={action.key}
              title={action.confirm(selected)}
              onConfirm={() => void exec(action)}
              okText="确认"
              cancelText="取消"
            >
              {button}
            </Popconfirm>
          ) : (
            <span key={action.key}>{button}</span>
          );
        })}
        {selected.length > 0 && (
          <Button size="small" type="link" onClick={() => setKeys([])}>
            清空
          </Button>
        )}
      </Space>
      <Table<T>
        {...table}
        scroll={scroll}
        rowSelection={{
          selectedRowKeys: keys,
          onChange: (next) => setKeys(next),
          ...table.rowSelection,
        }}
      />
    </>
  );
}
