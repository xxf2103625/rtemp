import { Line } from "@ant-design/charts";
import { useResolvedTheme } from "../store/theme";
import type { TrendPoint } from "../api/types";

/**
 * 仪表盘趋势折线（新增用户 / 审计事件，按服务端时区的日历日，前端不再折算）。
 *
 * 单独成文件只为切 chunk：Dashboard 里是 `lazy(() => import(...))`，@ant-design/charts
 * 及其底层的 G2 落进这个异步 chunk，不进首屏 bundle。配色不写死，交给 G2 的
 * `classic` / `classicDark` 主题（与组件预览同一套约定，见 docs/USAGE.md §明暗主题）。
 */
export default function TrendChart({ points }: { points: TrendPoint[] }) {
  const mode = useResolvedTheme();
  const data = points.flatMap((p) => [
    { 日期: p.date.slice(5), 数值: p.new_users, 系列: "新增用户" },
    { 日期: p.date.slice(5), 数值: p.events, 系列: "审计事件" },
  ]);

  return (
    <Line
      height={240}
      autoFit
      data={data}
      xField="日期"
      yField="数值"
      colorField="系列"
      point={{ sizeField: 3 }}
      theme={mode === "dark" ? "classicDark" : "classic"}
    />
  );
}
