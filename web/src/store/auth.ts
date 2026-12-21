import { create } from "zustand";
import { persist } from "zustand/middleware";
import { api, registerAuthHooks } from "../api/http";
import type { LoginResult, UserMe } from "../api/types";

interface AuthState {
  token: string | null;
  user: UserMe | null;
  setSession: (token: string, user: UserMe) => void;
  setUser: (user: UserMe) => void;
  clear: () => void;
}

export const useAuth = create<AuthState>()(
  persist(
    (set) => ({
      token: null,
      user: null,
      setSession: (token, user) => set({ token, user }),
      setUser: (user) => set({ user }),
      clear: () => set({ token: null, user: null }),
    }),
    {
      name: "rtemp-auth",
      partialize: (s) => ({ token: s.token, user: s.user }),
    },
  ),
);

// 接线 http 层：请求带 token；401/40100 时清会话
registerAuthHooks({
  getToken: () => useAuth.getState().token,
  onUnauthorized: () => useAuth.getState().clear(),
});

export async function login(username: string, password: string): Promise<void> {
  const data = await api.post<LoginResult>("/auth/login", { username, password });
  useAuth.getState().setSession(data.token, data.user);
}

/** 启动/守卫时恢复会话 */
export async function fetchMe(): Promise<UserMe> {
  const user = await api.get<UserMe>("/auth/me");
  useAuth.getState().setUser(user);
  return user;
}

export async function logout(): Promise<void> {
  try {
    await api.post<null>("/auth/logout");
  } catch {
    // 服务端无状态，失败也照常丢弃本地会话
  }
  useAuth.getState().clear();
}
