import { allows } from "../auth/role";
import type { RoleCode } from "../api/types";

/**
 * 路由的显示信息：页面标题 + 上级分组 + 最低角色。页面标题区（`components/PageHeader`）、
 * 侧栏菜单、页面守卫（`RequireRole`）都读这一份，免得三处各写一遍对不上——尤其别出现
 * "菜单里藏掉了、直敲 URL 却照样进得去"。key 是完整路径；分组（如 `/system`）本身没有
 * 路由，只用来给面包屑和菜单分组提供标题。
 */
export interface RouteMeta {
  title: string;
  /** 上级分组的路径，面包屑里插在当前页前面；分组没有路由，所以只显示文字不给链接 */
  parent?: string;
  /**
   * 进这一页所需的**最低**角色（层级判定见 `auth/role.ts`，super_admin 恒过）；
   * 不写 = 任意登录态。这只是 UX 层，真正的判定在服务端，菜单与守卫共用它才不会打架。
   */
  requires?: RoleCode;
}

/**
 * 当前用户能不能进这一页。路径没登记（404、组件预览的 `/dev/*`）算"能进"——
 * 那些地方没有角色要求，交给 404 页处理。
 */
export function canVisit(path: string, roles: RoleCode[]) {
  const need = ROUTE_META[path]?.requires;
  return !need || allows(roles, need);
}

/** 面包屑的第一级（AdminLTE 的 Home）；当前页就是它时这一级省略 */
export const HOME_PATH = "/dashboard";

export const ROUTE_META: Record<string, RouteMeta> = {
  "/dashboard": { title: "仪表盘" },
  "/profile": { title: "个人中心" },
  "/system": { title: "系统管理" },
  "/system/users": { title: "用户管理", parent: "/system", requires: "admin" },
  "/system/biz-config": { title: "业务配置", parent: "/system", requires: "admin" },
  "/system/audit-logs": { title: "审计日志", parent: "/system", requires: "admin" },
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
