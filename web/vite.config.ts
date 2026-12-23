import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      "/api": {
        target: "http://localhost:8080",
        changeOrigin: true,
      },
    },
  },
  build: {
    outDir: "dist",
    rollupOptions: {
      output: {
        // react 核单独成 chunk：应用代码改动不会连带失效它的浏览器缓存。
        // antd 故意不并进来——留在各路由 chunk 里，登录页才不必下表格/表单。
        manualChunks: (id) =>
          /node_modules[/\\](react|react-dom|react-router|scheduler)[/\\]/.test(id)
            ? "react-core"
            : undefined,
      },
    },
  },
  test: {
    // jsdom：http.ts 拦截器读写 window.location
    environment: "jsdom",
    // 显式 import { describe, it, expect } —— 不开 globals（与 verbatimModuleSyntax 一致）
    // src 是业务代码的测试；dev 是组件预览自己的结构不变量（dev/preview/preview.test.ts）
    include: ["src/**/*.test.{ts,tsx}", "dev/**/*.test.{ts,tsx}"],
  },
});
