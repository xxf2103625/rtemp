import { Typography } from "antd";
import { useLocation } from "react-router";
import { titleOf } from "../router/meta";

/**
 * 页面标题区，对齐 AdminLTE 4 的 `.app-content-header`：只剩大标题——面包屑挪到顶栏
 * 导航按钮右侧去了（`components/HeaderBreadcrumb`）。
 *
 * 挂在 `BasicLayout` 的 `<Outlet />` 上方，业务页不用各自写；标题查 `router/meta.ts`
 * （侧栏菜单文案也是那一份）。路径没登记（404、组件预览的 `/dev/*`）就整块不渲染。
 */
export default function PageHeader() {
  const { pathname } = useLocation();
  const title = titleOf(pathname);
  if (!title) return null;

  return (
    <header style={{ padding: "4px 0 16px" }}>
      <Typography.Title level={3} style={{ margin: 0 }}>
        {title}
      </Typography.Title>
    </header>
  );
}
