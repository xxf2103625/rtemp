// 与 docs/API.md「通用资源结构」严格同步

/** 角色码，取值域见 docs/AUTH.md 的 Role 枚举 */
export type RoleCode = "super_admin" | "admin" | "viewer";

/** 统一响应信封 */
export interface Res<T> {
  code: number;
  msg: string;
  data: T;
}

/** 分页返回 */
export interface PageData<T> {
  list: T[];
  total: number;
}

export interface UserMe {
  id: string; // uuid
  username: string;
  nickname: string;
  avatar: string | null;
  roles: RoleCode[];
  created_at: string; // RFC3339
}

/** 业务共享配置（GET/PUT /api/biz-config，docs/DB.md §4） */
export interface BizConfig {
  site: { name: string; short_name: string };
  pagination: { default_size: number; max_size: number };
  password: { min_len: number; max_len: number };
}

/** 列表行，比 UserMe 多状态、少头像 */
export interface UserRow {
  id: string;
  username: string;
  nickname: string;
  status: 0 | 1; // 1 启用 0 停用
  roles: RoleCode[];
  created_at: string;
  updated_at: string;
}

/** POST /api/auth/login 返回 */
export interface LoginResult {
  token: string;
  expires_in: number;
  user: UserMe;
}

/** GET /api/roles 字典项 */
export interface RoleItem {
  code: RoleCode;
  name: string;
}

/** GET /api/dashboard/summary 返回 */
export interface DashboardSummary {
  user_total: number;
}
