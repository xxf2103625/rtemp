import { Breadcrumb, Flex, Typography } from "antd";
import { Link, useLocation } from "react-router";
import { crumbsFor } from "../router/meta";

/**
 * 页面标题区，对齐 AdminLTE 4 的 `.app-content-header`：左边 h1 级标题，右边面包屑，
 * 窄屏放不下时整块换行到标题下方（等价它的 `float-sm-end`）。
 *
 * 挂在 `BasicLayout` 的 `<Outlet />` 上方，所以每个业务页自动有，不用各页自己写；
 * 标题与上级查 `router/meta.ts`（侧栏菜单文案也是那一份）。路径没登记就整块不渲染，
 * 404 页和组件预览的 `/dev/*` 因此保持原样。
 */
export default function PageHeader() {
  const { pathname } = useLocation();
  const crumbs = crumbsFor(pathname);
  if (!crumbs) return null;

  return (
    <Flex
      wrap
      gap="small"
      justify="space-between"
      align="center"
      style={{ padding: "4px 0 16px" }}
      component="header"
    >
      <Typography.Title level={3} style={{ margin: 0 }}>
        {crumbs[crumbs.length - 1].title}
      </Typography.Title>
      {/* 只剩当前页一级（首页自己）就别摆了，一个孤零零的"仪表盘"没有信息量 */}
      {crumbs.length > 1 ? (
        <Breadcrumb
          items={crumbs.map((c) => ({
            key: c.key,
            title: c.href ? <Link to={c.href}>{c.title}</Link> : c.title,
          }))}
        />
      ) : null}
    </Flex>
  );
}
