import { useEffect, type ReactNode } from "react";
import { Navigate, useLocation } from "react-router";
import { Spin } from "antd";
import { fetchMe, useAuth } from "../store/auth";

/** 无 token → /login（带 redirect）；有 token 无 user → 先 fetchMe 恢复会话 */
export default function RequireAuth({ children }: { children: ReactNode }) {
  const token = useAuth((s) => s.token);
  const user = useAuth((s) => s.user);
  const location = useLocation();

  useEffect(() => {
    if (token && !user) {
      // 失败时拦截器已清会话并跳 /login
      void fetchMe().catch(() => undefined);
    }
  }, [token, user]);

  if (!token) {
    const redirect = encodeURIComponent(location.pathname + location.search);
    return <Navigate to={`/login?redirect=${redirect}`} replace />;
  }
  if (!user) {
    return (
      <div
        style={{
          minHeight: "100vh",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 16,
        }}
      >
        <Spin size="large" />
        <span>正在恢复会话…</span>
      </div>
    );
  }
  return <>{children}</>;
}
