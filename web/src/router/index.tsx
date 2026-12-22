import { createBrowserRouter, Navigate } from "react-router";
import RequireAuth from "./RequireAuth";
import BasicLayout from "./BasicLayout";
import Login from "../pages/Login";
import Dashboard from "../pages/Dashboard";
import Profile from "../pages/Profile";
import Users from "../pages/system/Users";
import BizConfig from "../pages/system/BizConfig";
import AuditLog from "../pages/system/AuditLog";
import NotFound from "../pages/NotFound";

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
