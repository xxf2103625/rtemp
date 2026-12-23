import { isValidElement } from "react";
import { describe, expect, it } from "vitest";
import { DEV_HOME, previewMenu, previewRoutes } from "./index";

/**
 * 只测结构不变量：预览页本身靠眼睛看，但「菜单 key 必须等于路由路径」这类
 * 写错了只会静默失效（侧栏高亮不上）的关系值得钉住。
 */
const dev = previewRoutes()[0];

/** RouteObject 的 children 是联合类型，逐条收窄后取 path */
function childPaths(): string[] {
  const out: string[] = [];
  for (const child of dev.children ?? []) {
    if ("path" in child && typeof child.path === "string") out.push(`/dev/${child.path}`);
  }
  return out;
}

describe("组件预览的路由与菜单契约", () => {
  it("挂在 /dev 下，有二级页且路径不重复", () => {
    const paths = childPaths();
    expect(dev.path).toBe("/dev");
    // 页数本身不是契约（加一页就得多改一行），钉住"非空 + 不重复"这两个真会静默失效的
    expect(paths.length).toBeGreaterThan(0);
    expect(new Set(paths).size).toBe(paths.length);
  });

  it("侧栏菜单 key 与路由路径逐一对应", () => {
    // BasicLayout 用 selectedKeys=[location.pathname] 选中，key 写错就永远不高亮
    const [group] = previewMenu();
    expect(group.key).toBe("/dev");
    expect(group.children.map((c) => c.key)).toEqual(childPaths());
  });

  it("/dev 重定向到 DEV_HOME，且它确实是其中一个二级页", () => {
    const [first] = dev.children ?? [];
    expect(first && "index" in first && first.index).toBe(true);
    const element = first && "element" in first ? first.element : undefined;
    if (!isValidElement<{ to: string }>(element)) throw new Error("/dev 的 index 路由不是 Navigate");
    expect(element.props.to).toBe(DEV_HOME);
    expect(childPaths()).toContain(DEV_HOME);
  });
});
