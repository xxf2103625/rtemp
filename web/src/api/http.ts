import axios, { AxiosError, type AxiosRequestConfig } from "axios";
import { message as staticMessage } from "antd";
import type { MessageInstance } from "antd/es/message/interface";
import type { Res } from "./types";

/** 业务错误（code != 0），msg 为后端中文描述 */
export class ApiError extends Error {
  code: number;

  constructor(code: number, message: string) {
    super(message);
    this.name = "ApiError";
    this.code = code;
  }
}

// ---- message 桥：优先用 antd <App> 上下文的实例，兜底静态方法 ----
let messageApi: MessageInstance | null = null;
export const setMessageApi = (api: MessageInstance | null) => {
  messageApi = api;
};
const notifyError = (content: string) => {
  (messageApi ?? staticMessage).error(content);
};

// ---- 与 auth store 的接线（避免模块循环依赖）----
let tokenGetter: () => string | null = () => null;
let unauthorizedHandler: () => void = () => undefined;
export const registerAuthHooks = (hooks: {
  getToken: () => string | null;
  onUnauthorized: () => void;
}) => {
  tokenGetter = hooks.getToken;
  unauthorizedHandler = hooks.onUnauthorized;
};

const http = axios.create({ baseURL: "/api", timeout: 15000 });

/**
 * 上传单独放宽超时：XHR 的 `timeout` 覆盖含上传在内的整个请求周期，15s 是给 JSON
 * 接口定的——按上限 20 MB 在慢上行下光传输就超了，报"网络异常"还看不出为什么。
 */
const UPLOAD_TIMEOUT_MS = 120_000;

/**
 * 网络层错误的中文口径。拦截器的全局 toast 和页面级兜底
 * （`components/QueryState.tsx`）共用这一份——两处措辞不一致时，用户会以为
 * 是两个不同的故障。
 */
export function transportErrorText(status?: number): string {
  return status ? `请求失败（HTTP ${status}）` : "网络异常，请稍后重试";
}

/** axios 配置 + 一个请求级标记：`silent` 的请求失败不弹全局提示 */
export type ReqOpts = AxiosRequestConfig & { silent?: boolean };

// 请求拦截：注入 Authorization Bearer
http.interceptors.request.use((config) => {
  const token = tokenGetter();
  if (token) {
    config.headers.Authorization = `Bearer ${token}`;
  }
  return config;
});

const handleUnauthorized = () => {
  unauthorizedHandler(); // 清会话
  const { pathname, search } = window.location;
  if (pathname !== "/login") {
    window.location.href = `/login?redirect=${encodeURIComponent(pathname + search)}`;
  }
};

/** 后端 X-Request-Id：报错时一并给出，用户截图/复述就能对上服务端日志行 */
const ridOf = (headers: unknown): string | null => {
  if (!headers || typeof headers !== "object") return null;
  const v = (headers as Record<string, unknown>)["x-request-id"];
  return typeof v === "string" && v ? v : null;
};

const withRid = (msg: string, rid: string | null) =>
  rid ? `${msg}（请求 ID ${rid}）` : msg;

/**
 * 信封 code != 0：40100 清会话跳登录，其余弹 msg 并 reject。
 * `silent` 只压提示，不压 401 登出——会话过期必须立刻跳走。
 */
const fail = (
  body: Res<unknown>,
  rid: string | null = null,
  silent = false,
): Promise<never> => {
  if (body.code === 40100) {
    handleUnauthorized();
  } else if (!silent) {
    notifyError(withRid(body.msg, rid));
  }
  return Promise.reject(new ApiError(body.code, body.msg));
};

const isEnvelope = (v: unknown): v is Res<unknown> =>
  typeof v === "object" && v !== null && "code" in v && "msg" in v;

const silentOf = (config: unknown): boolean =>
  Boolean((config as ReqOpts | undefined)?.silent);

http.interceptors.response.use(
  (resp) => {
    // 后端约定 HTTP 状态码与 code 段一致，这里是防御性兜底（200 但 code != 0）
    if (isEnvelope(resp.data) && resp.data.code !== 0) {
      return fail(resp.data, ridOf(resp.headers), silentOf(resp.config));
    }
    return resp;
  },
  (error: AxiosError<Res<unknown>>) => {
    const body = error.response?.data;
    const rid = ridOf(error.response?.headers);
    const silent = silentOf(error.config);
    if (isEnvelope(body)) return fail(body, rid, silent);
    if (error.response?.status === 401) {
      handleUnauthorized();
      return Promise.reject(error);
    }
    if (!silent) {
      notifyError(withRid(transportErrorText(error.response?.status), rid));
    }
    return Promise.reject(error);
  },
);

/** 业务调用入口：成功时直接返回信封里的 data */
export const api = {
  get: async <T>(url: string, config?: AxiosRequestConfig): Promise<T> => {
    const resp = await http.get<Res<T>>(url, config);
    return resp.data.data;
  },
  post: async <T>(url: string, data?: unknown, config?: ReqOpts): Promise<T> => {
    const resp = await http.post<Res<T>>(url, data, config);
    return resp.data.data;
  },
  put: async <T>(url: string, data?: unknown, config?: ReqOpts): Promise<T> => {
    const resp = await http.put<Res<T>>(url, data, config);
    return resp.data.data;
  },
  delete: async <T>(url: string, config?: ReqOpts): Promise<T> => {
    const resp = await http.delete<Res<T>>(url, config);
    return resp.data.data;
  },
  /** multipart 上传（字段名固定 file）；错误与其他接口同一条路（信封 msg + 请求 ID 提示） */
  upload: async <T>(url: string, file: File | Blob): Promise<T> => {
    const fd = new FormData();
    fd.append("file", file);
    const resp = await http.post<Res<T>>(url, fd, { timeout: UPLOAD_TIMEOUT_MS });
    return resp.data.data;
  },
};

export default http;
