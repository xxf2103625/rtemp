import { lazy, type ComponentType, type ReactNode } from "react";
import { Navigate, type RouteObject } from "react-router";
import { ExperimentOutlined } from "@ant-design/icons";
import RouteError from "../../src/router/RouteError";

/**
 * 组件预览：只服务于开发模式的一棵子树，整棵都在 `web/dev/` 下，与业务代码（`web/src/`）分开。
 *
 * 业务侧只有两处引用它，且都包在 `import.meta.env.DEV` 里：
 *   - `src/router/index.tsx`：`...(import.meta.env.DEV ? previewRoutes() : [])`
 *   - `src/router/BasicLayout.tsx`：侧栏菜单同理
 * 生产构建时 Vite 把 `import.meta.env.DEV` 换成字面量 `false`，三元折叠成 `[]`，这两个导出
 * 就成了未引用；本模块顶层只有类型、常量与函数声明（`lazy()` 写在函数体内，不在顶层跑），
 * 没有任何副作用，Rollup 于是整块摇掉：`dist/` 里既没有这几个 chunk，也搜不到「组件预览」。
 * （@ant-design/charts 以前是靠这条混出包的，现在仪表盘的懒加载 chunk 也引它，所以它老实留在
 * dependencies 里——预览树摇掉只是不再多付一份，不代表整个包能省掉。）
 *
 * 加一页：在 entries 里加一行 + 新建一个默认导出组件即可，菜单和路由都由它派生。
 */

/** 直接访问 /dev 时落到哪一页 */
export const DEV_HOME = "/dev/general";

interface Entry {
  /** 路由片段，同时是菜单 key 的后半段 */
  path: string;
  /** 侧栏二级导航的文案 */
  label: string;
  load: () => Promise<{ default: ComponentType }>;
}

const entries: Entry[] = [
  { path: "general", label: "通用", load: () => import("./General") },
  { path: "blocks", label: "布局", load: () => import("./Blocks") },
  { path: "data-entry", label: "数据录入", load: () => import("./DataEntry") },
  { path: "data-display", label: "数据展示", load: () => import("./DataDisplay") },
  { path: "feedback", label: "反馈", load: () => import("./Feedback") },
  { path: "navigation", label: "导航", load: () => import("./Navigation") },
  { path: "charts", label: "图表", load: () => import("./Charts") },
  { path: "business", label: "业务组件", load: () => import("./Business") },
];

/** 挂进 BasicLayout 那层布局路由的子路由（侧栏 + 顶栏都在，跟业务页一致） */
export function previewRoutes(): RouteObject[] {
  return [
    {
      path: "/dev",
      children: [
        { index: true, element: <Navigate to={DEV_HOME} replace /> },
        ...entries.map(({ path, load }) => {
          const Page = lazy(load);
          return { path, element: <Page />, errorElement: <RouteError /> };
        }),
      ],
    },
  ];
}

/**
 * 侧栏菜单项。结构写死成具体类型，调用方（和测试）不用做断言就能读。
 * 必须是 `type` 而不是 `interface`：antd 的 MenuItemType 带 `data-*` 索引签名，
 * interface 拿不到隐式索引签名，spread 进 MenuProps["items"] 会报不可赋值。
 */
export type PreviewMenuItem = { key: string; label: string };

export type PreviewMenuGroup = {
  key: string;
  icon: ReactNode;
  label: string;
  children: PreviewMenuItem[];
};

/** 侧栏那一项。key 必须等于完整路径：BasicLayout 用 selectedKeys=[location.pathname] 选中 */
export function previewMenu(): PreviewMenuGroup[] {
  return [
    {
      key: "/dev",
      icon: <ExperimentOutlined />,
      label: "组件预览",
      children: entries.map(({ path, label }) => ({ key: `/dev/${path}`, label })),
    },
  ];
}
