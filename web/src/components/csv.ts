/** 表格导出用的纯前端 CSV（不引第三方库：真正要写对的只有转义那十行） */

/** 单元格能收的值；`null` / `undefined` 出空串（导出里 `null` 不是字符串 "null"） */
export type CsvValue = string | number | boolean | null | undefined;

/**
 * RFC4180：含逗号 / 引号 / 换行的字段整体加引号，字段内的引号翻倍。
 * 不转义会怎样：路径带逗号、昵称带引号，Excel 从那一列起整行错位，导出的表就不能看了。
 */
export function csvCell(v: CsvValue): string {
  if (v === null || v === undefined) return "";
  const s = String(v);
  return /[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

/** 表头 + 数据行 → 一整份 CSV 文本（首行 BOM，行分隔 CRLF） */
export function toCsv(headers: string[], rows: CsvValue[][]): string {
  const lines = [headers, ...rows].map((r) => r.map(csvCell).join(","));
  // BOM：Excel 靠它认出 UTF-8，缺了中文列就是乱码；CRLF 是 RFC4180 规定的行分隔
  return `${"\uFEFF"}${lines.join("\r\n")}\r\n`;
}

/** 触发浏览器下载：Blob + object URL，不占后端一个请求 */
export function downloadCsv(filename: string, csv: string): void {
  const url = URL.createObjectURL(new Blob([csv], { type: "text/csv;charset=utf-8" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}
