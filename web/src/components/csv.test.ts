import { describe, expect, it } from "vitest";
import { csvCell, toCsv } from "./csv";

describe("csvCell 转义", () => {
  it("含逗号 / 引号 / 换行的字段整体加引号，内部引号翻倍（RFC4180）", () => {
    expect(csvCell("a,b")).toBe('"a,b"');
    expect(csvCell('说"改"')).toBe('"说""改"""');
    expect(csvCell("两\n行")).toBe('"两\n行"');
    expect(csvCell("普通路径")).toBe("普通路径");
  });

  it("null / undefined 出空串，0 与 false 不被吞", () => {
    expect(csvCell(null)).toBe("");
    expect(csvCell(undefined)).toBe("");
    expect(csvCell(0)).toBe("0");
    expect(csvCell(false)).toBe("false");
  });
});

describe("toCsv", () => {
  it("首行 BOM、行分隔 CRLF——Excel 认中文和换行全靠这两个", () => {
    const csv = toCsv(
      ["路径", "状态"],
      [
        ["/biz-config", 400],
        ['说"改"', null],
      ],
    );
    expect(csv).toBe('\uFEFF路径,状态\r\n/biz-config,400\r\n"说""改""",\r\n');
  });

  it("空数据也给出表头行（Excel 打开不该是「一个单元格」）", () => {
    expect(toCsv(["时间"], [])).toBe("\uFEFF时间\r\n");
  });
});
