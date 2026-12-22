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
  },
  test: {
    // jsdom：http.ts 拦截器读写 window.location
    environment: "jsdom",
    // 显式 import { describe, it, expect } —— 不开 globals（与 verbatimModuleSyntax 一致）
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
