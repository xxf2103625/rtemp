// web/src/auth/role.ts —— 与 Rust Role 手工同步，改动必须两边同改
export type RoleCode = "super_admin" | "admin" | "viewer";
export const ROLE_RANK: Record<RoleCode, number> = { viewer: 1, admin: 2, super_admin: 3 };
export const allows = (roles: RoleCode[], required: RoleCode) =>
  roles.some(r => ROLE_RANK[r] >= ROLE_RANK[required]);
