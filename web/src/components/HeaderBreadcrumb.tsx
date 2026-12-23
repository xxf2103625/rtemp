import { Breadcrumb } from "antd";
import { Link, useLocation } from "react-router";
import { useAtLeast } from "../hooks/useAtLeast";
import { crumbsFor } from "../router/meta";

/**
 * 顶栏面包屑，紧跟导航按钮右侧（AdminLTE 顶栏里那几项 `d-none d-md-block` 的导航项就占这个位）。
 *
 * 窄屏（< md 768px）不渲染：顶栏要留给汉堡和右侧图标，位置在哪由下方标题区的大标题说。
 * 文案与侧栏同源（`router/meta.ts`），当前页就是首页时只剩一级，也不摆。
 */
export default function HeaderBreadcrumb() {
  const { pathname } = useLocation();
  const medium = useAtLeast("md");
  const crumbs = crumbsFor(pathname);
  if (!medium || !crumbs || crumbs.length < 2) return null;

  return (
    <Breadcrumb
      items={crumbs.map((c) => ({
        key: c.key,
        title: c.href ? <Link to={c.href}>{c.title}</Link> : c.title,
      }))}
    />
  );
}
