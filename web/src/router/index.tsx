import { lazy, type ReactNode } from "react";
import { createBrowserRouter, Navigate } from "react-router";
import RequireAuth from "./RequireAuth";
import BasicLayout from "./BasicLayout";
import RouteError from "./RouteError";
import Login from "../pages/Login";
import NotFound from "../pages/NotFound";
import { previewRoutes } from "../../dev/preview";

// 路由级分包：登录页（首屏）不必下载表格/表单/配置编辑等重组件，
// 各管理页进路由时才拉自己的 chunk。Suspense 兜底在 BasicLayout 的 <Outlet /> 上。
const Dashboard = lazy(() => import("../pages/Dashboard"));
const Profile = lazy(() => import("../pages/Profile"));
const Users = lazy(() => import("../pages/system/Users"));
const BizConfig = lazy(() => import("../pages/system/BizConfig"));
const AuditLog = lazy(() => import("../pages/system/AuditLog"));

/**
 * 页面路由统一带兜底。errorElement 挂在**叶子**路由上：某页渲染抛错时只有
 * `<Outlet />` 的内容被换成兜底 UI，侧边栏/顶栏还活着，用户能直接跳去别的页面。
 * 挂在布局路由上会连布局一起卸载（errorElement 顶替的是本路由的 element 子树）。
 */
function page(element: ReactNode) {
  return { element, errorElement: <RouteError /> };
}

export const router = createBrowserRouter([
  {
    // 路径为空的父路由是最后一层网：登录页、404 页以及上面没被接住的错误都落在这里，
    // 否则一次 render 抛错会卸载整棵 React 树，用户只看到白屏。
    errorElement: <RouteError />,
    children: [
      {
        path: "/login",
        element: <Login />,
      },
      {
        path: "/",
        element: (
          <RequireAuth>
            <BasicLayout />
          </RequireAuth>
        ),
        children: [
          { index: true, element: <Navigate to="/dashboard" replace /> },
          { path: "dashboard", ...page(<Dashboard />) },
          { path: "profile", ...page(<Profile />) },
          { path: "system/users", ...page(<Users />) },
          { path: "system/biz-config", ...page(<BizConfig />) },
          { path: "system/audit-logs", ...page(<AuditLog />) },
          // 组件预览（web/dev/）：只在开发模式挂载。打包时 `import.meta.env.DEV` 是字面量
          // false，三元折叠成 []，previewRoutes 变成未引用，整个 dev/ 连同它的 chunk 一起
          // 被摇掉；直接访问 /dev 落到下面的 "*" → 404。详见 dev/preview/index.tsx。
          ...(import.meta.env.DEV ? previewRoutes() : []),
        ],
      },
      { path: "*", element: <NotFound /> },
    ],
  },
]);
