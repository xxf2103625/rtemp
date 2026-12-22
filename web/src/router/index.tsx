import { lazy } from "react";
import { createBrowserRouter, Navigate } from "react-router";
import RequireAuth from "./RequireAuth";
import BasicLayout from "./BasicLayout";
import Login from "../pages/Login";
import NotFound from "../pages/NotFound";

// 路由级分包：登录页（首屏）不必下载表格/表单/配置编辑等重组件，
// 各管理页进路由时才拉自己的 chunk。Suspense 兜底在 BasicLayout 的 <Outlet /> 上。
const Dashboard = lazy(() => import("../pages/Dashboard"));
const Profile = lazy(() => import("../pages/Profile"));
const Users = lazy(() => import("../pages/system/Users"));
const BizConfig = lazy(() => import("../pages/system/BizConfig"));
const AuditLog = lazy(() => import("../pages/system/AuditLog"));

export const router = createBrowserRouter([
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
      { path: "dashboard", element: <Dashboard /> },
      { path: "profile", element: <Profile /> },
      { path: "system/users", element: <Users /> },
      { path: "system/biz-config", element: <BizConfig /> },
      { path: "system/audit-logs", element: <AuditLog /> },
    ],
  },
  { path: "*", element: <NotFound /> },
]);
