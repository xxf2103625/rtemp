import { Segmented } from "antd";
import { DesktopOutlined, MoonFilled, SunFilled } from "@ant-design/icons";
import type { ReactNode } from "react";
import Hint from "./Hint";
import { useAtLeast } from "../hooks/useAtLeast";
import { useResolvedTheme, useTheme, type ThemeMode } from "../store/theme";

const OPTIONS: { value: ThemeMode; label: string; icon: ReactNode }[] = [
  { value: "light", label: "浅色", icon: <SunFilled /> },
  { value: "dark", label: "深色", icon: <MoonFilled /> },
  { value: "system", label: "跟随", icon: <DesktopOutlined /> },
];

/**
 * 三档主题开关：浅色 / 深色 / 跟随系统。
 *
 * 选中的是**偏好**（`mode`），所以「跟随」这一档在系统切明暗时自己会跟着变，而按钮上的
 * 选中态不会被改掉；`Hint` 里给的是**生效档**，两者不一致时（跟随 + 系统当前是暗）也能看懂。
 */
export default function ThemeToggle() {
  const mode = useTheme((s) => s.mode);
  const setMode = useTheme((s) => s.setMode);
  const resolved = useResolvedTheme();
  // 顶栏窄屏只有 390 - 汉堡 - 头像那点位置，带字是 190px，掉到只剩图标
  const medium = useAtLeast("md");

  const hint =
    mode === "system"
      ? `跟随系统：当前${resolved === "dark" ? "暗色" : "亮色"}`
      : resolved === "dark"
        ? "固定暗色"
        : "固定亮色";

  return (
    <Hint title={hint}>
      <Segmented
        size="small"
        aria-label="主题"
        options={medium ? OPTIONS : OPTIONS.map(({ value, icon }) => ({ value, icon, label: null }))}
        value={mode}
        onChange={(v) => setMode(v as ThemeMode)}
      />
    </Hint>
  );
}
