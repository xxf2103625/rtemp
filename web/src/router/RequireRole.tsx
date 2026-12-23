import type { ReactNode } from "react";
import { useLocation } from "react-router";
import Forbidden from "../pages/Forbidden";
import { canVisit } from "./meta";
import { useAuth } from "../store/auth";

/**
 * 越权直敲 URL 的兜底：按**当前路径**查 `router/meta.ts` 的 `requires`，角色不够就换成
 * 403 页。挂在布局的 `<Outlet />` 外面（`BasicLayout`），所以侧栏与顶栏还活着，用户能
 * 直接跳去别的页面；也只用接一次，不必每条路由各包一层、把路径字符串抄第二遍。
 *
 * UX 层而已：服务端才是判定方，绕过这里也只会拿到接口的 403。
 */
export default function RequireRole({ children }: { children: ReactNode }) {
  const { pathname } = useLocation();
  const roles = useAuth((s) => s.user?.roles) ?? [];
  return canVisit(pathname, roles) ? <>{children}</> : <Forbidden />;
}
