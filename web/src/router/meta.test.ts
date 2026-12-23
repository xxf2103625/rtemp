import { describe, expect, it } from "vitest";
import { canVisit, crumbsFor, titleOf } from "./meta";

/**
 * 面包屑的层级与"哪一级该带链接"错了只会看着别扭，钉住比事后翻截图发现强。
 */
describe("路由标题与面包屑", () => {
  it("分组页是 首页 / 分组 / 当前页，只有首页那级带链接", () => {
    expect(crumbsFor("/system/users")).toEqual([
      { key: "home", title: "仪表盘", href: "/dashboard" },
      { key: "/system", title: "系统管理" },
      { key: "current", title: "用户管理" },
    ]);
  });

  it("首页自己不重复列一级", () => {
    expect(crumbsFor("/dashboard")).toEqual([{ key: "current", title: "仪表盘" }]);
  });

  it("没登记的路径整块不渲染（404、组件预览的 /dev/*）", () => {
    expect(crumbsFor("/dev/general")).toBeNull();
    expect(crumbsFor("/nope")).toBeNull();
    expect(titleOf("/nope")).toBe("");
  });
});

// 侧栏菜单与页面守卫都读这份 requires，判错方向要么把管理员挡在门外，要么把越权放行
describe("页面最低角色", () => {
  it("系统管理三页要 admin+，viewer 进不去", () => {
    for (const p of ["/system/users", "/system/biz-config", "/system/audit-logs"]) {
      expect(canVisit(p, ["viewer"]), p).toBe(false);
      expect(canVisit(p, ["admin"]), p).toBe(true);
    }
  });

  it("层级向上兼容：super_admin 进得去 admin 页", () => {
    expect(canVisit("/system/users", ["super_admin"])).toBe(true);
  });

  it("没写 requires 的页任意登录态可进", () => {
    expect(canVisit("/dashboard", ["viewer"])).toBe(true);
    expect(canVisit("/profile", ["viewer"])).toBe(true);
  });

  it("没登记的路径算能进，交给 404 页", () => {
    expect(canVisit("/nope", ["viewer"])).toBe(true);
    expect(canVisit("/dev/general", ["viewer"])).toBe(true);
  });
});
