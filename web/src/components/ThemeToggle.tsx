import { Button } from "antd";
import { DesktopOutlined, MoonFilled, SunFilled } from "@ant-design/icons";
import type { ReactNode } from "react";
import Hint from "./Hint";
import { useResolvedTheme, useTheme, type ThemeMode } from "../store/theme";

const ICONS: Record<ThemeMode, ReactNode> = {
  light: <SunFilled />,
  dark: <MoonFilled />,
  system: <DesktopOutlined />,
};

const NAMES: Record<ThemeMode, string> = {
  light: "浅色",
  dark: "深色",
  system: "跟随系统",
};

/** 单按钮的轮换顺序：浅色 → 深色 → 跟随系统 → 浅色 */
const NEXT: Record<ThemeMode, ThemeMode> = {
  light: "dark",
  dark: "system",
  system: "light",
};

/**
 * 主题开关：一个图标按钮，点着轮换 浅色 → 深色 → 跟随系统。
 *
 * 图标画的是**偏好**（`mode`）而不是生效档：跟随系统且 OS 当前是暗的时候，图标仍是
 * "显示器"，点一下才跳到固定浅色。所以当前档与生效档都写进 tooltip/aria-label，
 * 只看图标分不出"跟随 + OS 暗"和"固定暗"这两种状态。触屏不挂 Tooltip（见 `Hint`），
 * 无障碍名照样在按钮上。
 */
export default function ThemeToggle() {
  const mode = useTheme((s) => s.mode);
  const setMode = useTheme((s) => s.setMode);
  const resolved = useResolvedTheme();
  const next = NEXT[mode];
  const current =
    mode === "system"
      ? `跟随系统（当前${resolved === "dark" ? "暗色" : "亮色"}）`
      : `固定${NAMES[mode]}`;
  const label = `主题：${current}，点击切换到${NAMES[next]}`;

  return (
    <Hint title={label}>
      {/* size 与旁边的「切换导航」按钮一致，顶栏两个图标按钮同高 */}
      <Button
        type="text"
        size="large"
        aria-label={label}
        icon={ICONS[mode]}
        onClick={() => setMode(next)}
      />
    </Hint>
  );
}
