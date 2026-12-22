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

/** 信封 code != 0：40100 清会话跳登录，其余弹 msg 并 reject */
const fail = (body: Res<unknown>, rid: string | null = null): Promise<never> => {
  if (body.code === 40100) {
    handleUnauthorized();
  } else {
    notifyError(withRid(body.msg, rid));
  }
  return Promise.reject(new ApiError(body.code, body.msg));
};

const isEnvelope = (v: unknown): v is Res<unknown> =>
  typeof v === "object" && v !== null && "code" in v && "msg" in v;

http.interceptors.response.use(
  (resp) => {
    // 后端约定 HTTP 状态码与 code 段一致，这里是防御性兜底（200 但 code != 0）
    if (isEnvelope(resp.data) && resp.data.code !== 0) {
      return fail(resp.data, ridOf(resp.headers));
    }
    return resp;
  },
  (error: AxiosError<Res<unknown>>) => {
    const body = error.response?.data;
    const rid = ridOf(error.response?.headers);
    if (isEnvelope(body)) return fail(body, rid);
    if (error.response?.status === 401) {
      handleUnauthorized();
      return Promise.reject(error);
    }
    notifyError(
      withRid(
        error.response
          ? `请求失败（HTTP ${error.response.status}）`
          : "网络异常，请稍后重试",
        rid,
      ),
    );
    return Promise.reject(error);
  },
);

/** 业务调用入口：成功时直接返回信封里的 data */
export const api = {
  get: async <T>(url: string, config?: AxiosRequestConfig): Promise<T> => {
    const resp = await http.get<Res<T>>(url, config);
    return resp.data.data;
  },
  post: async <T>(url: string, data?: unknown): Promise<T> => {
    const resp = await http.post<Res<T>>(url, data);
    return resp.data.data;
  },
  put: async <T>(url: string, data?: unknown): Promise<T> => {
    const resp = await http.put<Res<T>>(url, data);
    return resp.data.data;
  },
  delete: async <T>(url: string): Promise<T> => {
    const resp = await http.delete<Res<T>>(url);
    return resp.data.data;
  },
  /** multipart 上传（字段名固定 file）；错误与其他接口同一条路（信封 msg + 请求 ID 提示） */
  upload: async <T>(url: string, file: File | Blob): Promise<T> => {
    const fd = new FormData();
    fd.append("file", file);
    const resp = await http.post<Res<T>>(url, fd);
    return resp.data.data;
  },
};

export default http;
