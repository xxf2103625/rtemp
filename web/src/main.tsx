import { StrictMode, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { RouterProvider } from "react-router";
import { App as AntdApp, ConfigProvider, theme as antdTheme } from "antd";
import zhCN from "antd/locale/zh_CN";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import dayjs from "dayjs";
import "dayjs/locale/zh-cn";
import { router } from "./router";
import { MessageBridge } from "./MessageBridge";
import { useTheme } from "./store/theme";
import "./styles/global.css";

dayjs.locale("zh-cn");

const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: 1, refetchOnWindowFocus: false },
  },
});

/** 把 antd <App> 上下文的 message 实例交给 http 拦截器 */
function Bridge() {
  return (
    <>
      <MessageBridge />
      <RouterProvider router={router} />
    </>
  );
}

function ThemedApp() {
  const mode = useTheme((s) => s.mode);

  // 装饰层（渐变等 CSS）按 data-theme 切换
  useEffect(() => {
    document.documentElement.dataset.theme = mode;
  }, [mode]);

  return (
    <ConfigProvider
      locale={zhCN}
      theme={{
        algorithm: mode === "dark" ? antdTheme.darkAlgorithm : antdTheme.defaultAlgorithm,
        cssVar: {},
        token: { colorPrimary: "#2563eb", borderRadius: 8 },
      }}
    >
      <AntdApp>
        <QueryClientProvider client={queryClient}>
          <Bridge />
        </QueryClientProvider>
      </AntdApp>
    </ConfigProvider>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemedApp />
  </StrictMode>,
);
