import { describe, expect, it } from "vitest";
import { adminlteTheme, lte } from "./theme";

/** WCAG 相对亮度与对比度（色板是死值，用不着引库） */
const lum = (hex: string) => {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
};
const ratio = (a: string, b: string) => {
  const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};

/** 会当实心面用（按钮、选中项、Tag、进度条）的那批，必须配白字读得下来 */
const solidSurfaces: [string, string][] = [
  ["sky", lte.sky],
  ["indigo", lte.indigo],
  ["violet", lte.violet],
  ["fuchsia", lte.fuchsia],
  ["pink", lte.pink],
  ["orange", lte.orange],
  ["amber", lte.amber],
  ["olive", lte.olive],
  ["teal", lte.teal],
  ["success", lte.success],
  ["danger", lte.danger],
  ["navy", lte.navy],
  ["steel", lte.steel],
  ["graphite", lte.graphite],
  ["midnight", lte.midnight],
];

describe("AdminLTE 色板", () => {
  it.each(solidSurfaces)("%s 配白字过 WCAG AA 4.5:1", (_name, hex) => {
    expect(ratio(hex, "#ffffff")).toBeGreaterThanOrEqual(4.5);
  });

  it("Bootstrap 的 warning/info 配白字不过关，所以 colorWarning/colorInfo 换成 amber/teal", () => {
    expect(ratio(lte.warning, "#ffffff")).toBeLessThan(2.1); // #ffc107 是给深色字的背景
    expect(ratio(lte.info, "#ffffff")).toBeLessThan(2.1);
    expect(adminlteTheme("light").token?.colorWarning).toBe(lte.amber);
    expect(adminlteTheme("light").token?.colorInfo).toBe(lte.teal);
  });

  it("暗色的文字档压在暗色容器上仍过 4.5:1", () => {
    const onContainer: [string, string][] = [
      ["skyText", lte.skyText],
      ["tealText", lte.tealText],
      ["amberText", lte.amberText],
      ["successText", lte.successText],
      ["dangerText", lte.dangerText],
    ];
    for (const [name, hex] of onContainer) {
      expect(ratio(hex, "#212529"), `${name} 在 #212529 上只有 ${ratio(hex, "#212529")}`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("亮色的链接与语义文字压在白底上过 4.5:1", () => {
    const light = adminlteTheme("light").token!;
    for (const [name, key] of [
      ["colorLink", "colorLink"],
      ["colorPrimary", "colorPrimary"],
      ["colorSuccess", "colorSuccess"],
      ["colorWarning", "colorWarning"],
      ["colorError", "colorError"],
      ["colorInfo", "colorInfo"],
    ] as const) {
      const hex = light[key] as string;
      expect(ratio(hex, "#ffffff"), `${name}(${hex}) 在白底上只有 ${ratio(hex, "#ffffff")}`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("圆角是 Bootstrap 的 .375/.5/.25/.125rem 刻度，两个模式一致", () => {
    for (const mode of ["light", "dark"] as const) {
      const t = adminlteTheme(mode).token!;
      expect([t.borderRadius, t.borderRadiusLG, t.borderRadiusSM, t.borderRadiusXS]).toEqual([6, 8, 4, 2]);
    }
  });

  it("语义实心值两个模式同一批，只有文字档随模式变", () => {
    const l = adminlteTheme("light").token!;
    const d = adminlteTheme("dark").token!;
    for (const key of ["colorPrimary", "colorSuccess", "colorWarning", "colorError", "colorInfo"] as const) {
      expect(d[key], `${key} 不该在暗色里换色`).toBe(l[key]);
    }
    expect(d.colorLink).not.toBe(l.colorLink);
    // 暗色的侧栏仍是 navy 一族，只是压暗一档与容器分开
    expect(adminlteTheme("dark").components?.Layout?.siderBg).not.toBe(
      adminlteTheme("light").components?.Layout?.siderBg,
    );
  });
});
