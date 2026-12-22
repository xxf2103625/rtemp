// 业务共享配置的前端消费入口：品牌（公开）与策略（登录态）。
// 规则值一律来自后端（GET /site、GET /auth/policy），前端不再硬编码。
import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { api } from "./http";
import type { Policy, SiteInfo } from "./types";

/** 品牌信息（GET /api/site，公开）；后端不可达时调用方用默认文案兜底 */
export function useSite() {
  return useQuery({
    queryKey: ["site"],
    queryFn: () => api.get<SiteInfo>("/site"),
    staleTime: 5 * 60_000,
    retry: 0,
  });
}

/** 密码策略 + 分页默认值（GET /api/auth/policy，登录态） */
export function usePolicy() {
  return useQuery({
    queryKey: ["policy"],
    queryFn: () => api.get<Policy>("/auth/policy"),
    staleTime: 5 * 60_000,
  });
}

/** antd 表单的密码长度规则（与后端 biz.check_password 镜像，后端仍是最终裁判） */
export function passwordRules(policy: Policy | undefined) {
  const min = policy?.password.min_len ?? 6;
  const max = policy?.password.max_len ?? 64;
  return [
    { required: true, message: "请输入密码" },
    { min, max, message: `${min}–${max} 位` },
  ];
}

/** 站点名接入页面标题（site.name 的承诺出口） */
export function useSiteTitle(name: string | undefined, fallback: string) {
  useEffect(() => {
    document.title = name || fallback;
  }, [name, fallback]);
}
