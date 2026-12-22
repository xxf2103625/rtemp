import { describe, expect, it } from "vitest";
import { isActionUsable, pageSignature, type BatchAction } from "./BatchTable";

type Row = { id: string; status: 0 | 1 };
const rows: Row[] = [
  { id: "u1", status: 1 },
  { id: "u2", status: 0 },
];
const noop = async () => {};

describe("isActionUsable", () => {
  it("没勾选就没有任何批量动作", () => {
    const plain: BatchAction<Row> = { key: "k", label: "k", run: noop };
    expect(isActionUsable(plain, [])).toBe(false);
  });

  it("不声明 enabled 时，有勾选即可执行", () => {
    const plain: BatchAction<Row> = { key: "k", label: "k", run: noop };
    expect(isActionUsable(plain, rows)).toBe(true);
  });

  it("enabled 决定按钮可用性（用户页的批量启停语义）", () => {
    const enable: BatchAction<Row> = {
      key: "enable",
      label: "批量启用",
      enabled: (rs) => rs.some((r) => r.status !== 1),
      run: noop,
    };
    const disable: BatchAction<Row> = {
      key: "disable",
      label: "批量停用",
      enabled: (rs) => rs.some((r) => r.status === 1),
      run: noop,
    };
    // 一启用一停用：两个动作都还有意义
    expect(isActionUsable(enable, rows)).toBe(true);
    expect(isActionUsable(disable, rows)).toBe(true);
    // 全选已启用：再「批量启用」没意义，按钮该禁用
    expect(isActionUsable(enable, rows.filter((r) => r.status === 1))).toBe(false);
    expect(isActionUsable(disable, rows.filter((r) => r.status === 1))).toBe(true);
  });

  it("选中含当前账号时删除不可用（与后端「不能删除当前账号」同口径）", () => {
    const me = "u1";
    const del: BatchAction<Row> = {
      key: "delete",
      label: "批量删除",
      enabled: (rs) => !rs.some((r) => r.id === me),
      run: noop,
    };
    expect(isActionUsable(del, [rows[1]])).toBe(true);
    expect(isActionUsable(del, rows)).toBe(false);
  });
});

describe("pageSignature", () => {
  const keyOf = (r: Row) => r.id;

  it("内容相同即同一页，即使数组是新引用", () => {
    // dataSource 每次渲染都是新数组；签名不稳定，勾选会被清空勾选的 effect 立刻抹掉
    expect(pageSignature([...rows], keyOf)).toBe(pageSignature([...rows], keyOf));
  });

  it("换页、换搜索词、换顺序都算换页（勾选必须清空）", () => {
    const p1 = pageSignature(rows, keyOf);
    expect(pageSignature([rows[0]], keyOf)).not.toBe(p1);
    expect(pageSignature([{ id: "u9", status: 1 }], keyOf)).not.toBe(p1);
    expect(pageSignature([...rows].reverse(), keyOf)).not.toBe(p1);
  });

  it("空表也有稳定签名", () => {
    expect(pageSignature([], keyOf)).toBe("");
  });
});
