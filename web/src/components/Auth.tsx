import type { ReactNode } from "react";
import { allows, type RoleCode } from "../auth/role";
import { useAuth } from "../store/auth";

/** 按钮/入口级权限：满足 roles 中任一角色层级即渲染；super_admin 恒真 */
export function Auth({ roles, children }: { roles: RoleCode[]; children: ReactNode }) {
  const userRoles = useAuth((s) => s.user?.roles) ?? [];
  if (roles.some((r) => allows(userRoles, r))) {
    return <>{children}</>;
  }
  return null;
}

export default Auth;
