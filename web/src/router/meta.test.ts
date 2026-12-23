import { describe, expect, it } from "vitest";
import { crumbsFor, titleOf } from "./meta";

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
