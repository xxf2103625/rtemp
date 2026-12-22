import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AxiosError } from "axios";
import type { AxiosResponse, InternalAxiosRequestConfig } from "axios";
import type { MessageInstance } from "antd/es/message/interface";
import http, { ApiError, api, registerAuthHooks, setMessageApi } from "./http";

// 可控 adapter：把假响应喂进真实拦截器链（axios 按 status 决定走 fulfilled/rejected 分支）
type Mock = { status: number; data: unknown } | { networkError: true };

let nextMock: Mock;
let seenAuth: string | undefined;

// lib=ES2022 无 Promise.withResolvers，此处用 executor 形式
const fakeAdapter = (config: InternalAxiosRequestConfig): Promise<AxiosResponse> =>
  new Promise((resolve, reject) => {
    const h = config.headers as unknown as { get?: (k: string) => unknown };
    seenAuth =
      typeof h?.get === "function" ? ((h.get("Authorization") as string) ?? undefined) : undefined;
    if ("networkError" in nextMock) {
      reject(new AxiosError("Network Error", AxiosError.ERR_NETWORK, config));
      return;
    }
    const m = nextMock as { status: number; data: unknown };
    const response: AxiosResponse = {
      data: m.data,
      status: m.status,
      statusText: "",
      headers: {},
      config,
      request: {},
    };
    // 模拟 axios 内置 settle：非 2xx 由 adapter reject（带 .response），驱动错误拦截器
    if (m.status >= 200 && m.status < 300) {
      resolve(response);
    } else {
      reject(
        new AxiosError(
          `Request failed with status code ${m.status}`,
          AxiosError.ERR_BAD_RESPONSE,
          config,
          {},
          response,
        ),
      );
    }
  });

// 捕获 notifyError（走 messageApi.error）与 onUnauthorized（清会话），不依赖 antd 静态渲染
const notify = { error: vi.fn() };
const onUnauthorized = vi.fn();
let token: string | null = null;

beforeEach(() => {
  notify.error.mockReset();
  onUnauthorized.mockReset();
  token = "tok123";
  seenAuth = undefined;
  http.defaults.adapter = fakeAdapter;
  setMessageApi(notify as unknown as MessageInstance);
  registerAuthHooks({ getToken: () => token, onUnauthorized });
  // 可控 window.location：handleUnauthorized 读写 pathname/href
  Object.defineProperty(window, "location", {
    configurable: true,
    writable: true,
    value: { pathname: "/users", search: "?page=2", href: "" },
  });
});

afterEach(() => {
  setMessageApi(null);
});

describe("请求拦截：Bearer 注入", () => {
  it("有 token 时注入 Authorization", async () => {
    nextMock = { status: 200, data: { code: 0, msg: "ok", data: null } };
    await api.get("/anything");
    expect(seenAuth).toBe("Bearer tok123");
  });

  it("无 token 时不注入", async () => {
    token = null;
    nextMock = { status: 200, data: { code: 0, msg: "ok", data: null } };
    await api.get("/anything");
    expect(seenAuth).toBeUndefined();
  });
});

describe("响应信封解包", () => {
  it("code=0 直接返回 data", async () => {
    nextMock = { status: 200, data: { code: 0, msg: "ok", data: { user_total: 8 } } };
    await expect(api.get("/api/dashboard/summary")).resolves.toEqual({ user_total: 8 });
    expect(notify.error).not.toHaveBeenCalled();
  });

  it("非信封响应（如静态资源）原样透传", async () => {
    nextMock = { status: 200, data: "plain-text" };
    await expect(api.get("/site")).resolves.toBeUndefined();
  });
});

describe("业务错误码", () => {
  it("code!=0 弹 msg 并 reject ApiError，不清会话", async () => {
    nextMock = { status: 200, data: { code: 40000, msg: "用户名或密码错误", data: null } };
    const err = await api.post("/auth/login").catch((e) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect((err as ApiError).code).toBe(40000);
    expect(notify.error).toHaveBeenCalledWith("用户名或密码错误");
    expect(onUnauthorized).not.toHaveBeenCalled();
  });

  it("code=40100 清会话并跳登录（带 redirect），不弹错", async () => {
    nextMock = { status: 200, data: { code: 40100, msg: "登录已过期", data: null } };
    const err = await api.get("/auth/me").catch((e) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect(onUnauthorized).toHaveBeenCalledTimes(1);
    expect(notify.error).not.toHaveBeenCalled();
    expect(window.location.href).toBe("/login?redirect=%2Fusers%3Fpage%3D2");
  });

  it("已在登录页时不重复跳转，但仍清会话", async () => {
    Object.defineProperty(window, "location", {
      configurable: true,
      writable: true,
      value: { pathname: "/login", search: "", href: "" },
    });
    nextMock = { status: 200, data: { code: 40100, msg: "登录已过期", data: null } };
    await api.get("/auth/me").catch(() => undefined);
    expect(onUnauthorized).toHaveBeenCalledTimes(1);
    expect(window.location.href).toBe("");
  });
});

describe("HTTP 层错误", () => {
  it("HTTP 500 带信封：走 fail 弹后端 msg", async () => {
    nextMock = { status: 500, data: { code: 50000, msg: "服务器开小差了", data: null } };
    await expect(api.get("/boom")).rejects.toBeInstanceOf(ApiError);
    expect(notify.error).toHaveBeenCalledWith("服务器开小差了");
  });

  it("HTTP 401 无信封：清会话，reject 原始 AxiosError", async () => {
    nextMock = { status: 401, data: "Unauthorized" };
    const err = await api.get("/x").catch((e) => e);
    expect(err).toBeInstanceOf(AxiosError);
    expect(err).not.toBeInstanceOf(ApiError);
    expect(onUnauthorized).toHaveBeenCalledTimes(1);
  });

  it("网络异常（无响应）：弹固定文案", async () => {
    nextMock = { networkError: true };
    await expect(api.get("/x")).rejects.toBeInstanceOf(AxiosError);
    expect(notify.error).toHaveBeenCalledWith("网络异常，请稍后重试");
  });
});
