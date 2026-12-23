/**
 * 路由的显示信息：页面标题 + 上级分组。页面标题区（`components/PageHeader`）和侧栏菜单
 * 都读这一份，免得两处各写一遍文案对不上。key 是完整路径；分组（如 `/system`）本身
 * 没有路由，只用来给面包屑和菜单分组提供标题。
 */
export interface RouteMeta {
  title: string;
  /** 上级分组的路径，面包屑里插在当前页前面；分组没有路由，所以只显示文字不给链接 */
  parent?: string;
}

/** 面包屑的第一级（AdminLTE 的 Home）；当前页就是它时这一级省略 */
export const HOME_PATH = "/dashboard";

export const ROUTE_META: Record<string, RouteMeta> = {
  "/dashboard": { title: "仪表盘" },
  "/profile": { title: "个人中心" },
  "/system": { title: "系统管理" },
  "/system/users": { title: "用户管理", parent: "/system" },
  "/system/biz-config": { title: "业务配置", parent: "/system" },
  "/system/audit-logs": { title: "审计日志", parent: "/system" },
};

/** 菜单/分组文案；没登记的路径返回空串（调用方自己决定兜底） */
export function titleOf(path: string) {
  return ROUTE_META[path]?.title ?? "";
}

export interface Crumb {
  key: string;
  title: string;
  /** 有值则渲染成站内链接，没有就是纯文字（分组、当前页） */
  href?: string;
}

/**
 * 面包屑：首页 → 上级分组 → 当前页。路径没登记（404、组件预览的 /dev/*）返回 null，
 * 标题区整块不渲染。
 */
export function crumbsFor(path: string): Crumb[] | null {
  const meta = ROUTE_META[path];
  if (!meta) return null;
  const crumbs: Crumb[] = [];
  if (path !== HOME_PATH) crumbs.push({ key: "home", title: titleOf(HOME_PATH), href: HOME_PATH });
  if (meta.parent) crumbs.push({ key: meta.parent, title: titleOf(meta.parent) });
  crumbs.push({ key: "current", title: meta.title });
  return crumbs;
}
