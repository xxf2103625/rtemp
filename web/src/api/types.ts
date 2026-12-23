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
  audit: { retention_days: number }; // 0 = 永久保留
}

/** POST /api/uploads 返回：url 为同源路径，可直接进 avatar */
export interface UploadResult {
  url: string;
  size: number;
  content_type: string;
}

/** 列表行，比 UserMe 多 status/updated_at */
export interface UserRow {
  id: string;
  username: string;
  nickname: string;
  avatar: string | null;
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
  version: string; // 版本号只在鉴权面暴露（公开 health 已最小化）
  /** 当前账号是否还在用出厂默认口令（仪表盘据此提示改密） */
  default_password_in_use: boolean;
}

/** GET /api/dashboard/trend 的一天（日期是**服务端时区**的日历日，缺失日后端已补 0） */
export interface TrendPoint {
  date: string; // YYYY-MM-DD
  new_users: number;
  events: number;
}

/** GET /api/dashboard/trend 返回：升序、含今天、长度等于请求的 days */
export interface DashboardTrend {
  days: TrendPoint[];
}

/** GET /api/site 返回（公开品牌信息） */
export interface SiteInfo {
  name: string;
  short_name: string;
}

/** GET /api/auth/policy 返回（密码策略 + 分页默认值 + 可选头像集） */
export interface Policy {
  password: { min_len: number; max_len: number };
  pagination: { default_size: number; max_size: number };
  upload: { max_mb: number }; // 上传上限（部署配置，前端文案据此写）
  avatars: string[]; // 内置头像集（个人中心选择器；后端为唯一事实源）
}

/** GET /api/audit-logs 列表行（opt-in 审计，仅挂了 audit_layer 的接口会记录） */
export interface AuditEntry {
  id: number;
  created_at: string; // RFC3339
  actor_id: string | null; // 操作人账号可能已被删除
  actor_username: string | null; // 快照，删号后仍可读
  method: string;
  path: string; // 路由路径（不含 /api 挂载前缀）
  status: number; // HTTP 状态码
  latency_ms: number;
  ip: string | null;
}
