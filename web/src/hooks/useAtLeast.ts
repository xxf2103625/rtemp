import { Grid } from "antd";

const QUERY = { lg: "(min-width: 992px)", md: "(min-width: 768px)" } as const;

/**
 * 视口是否 ≥ 某个 Bootstrap 断点（lg=992 是 AdminLTE 出厂的 `sidebar-expand-lg`，
 * md=768 是它隐藏顶栏次要项的那一档）。
 *
 * `Grid.useBreakpoint` 首帧返回空对象，那一下直接问 `matchMedia`：否则会按"宽屏"渲染
 * 一帧，窄屏就闪一下常驻侧栏 / 面包屑。
 */
export function useAtLeast(breakpoint: keyof typeof QUERY) {
  const screens = Grid.useBreakpoint();
  return screens[breakpoint] ?? window.matchMedia(QUERY[breakpoint]).matches;
}
