import { Area, Column, Line, Pie } from "@ant-design/charts";
import { useResolvedTheme } from "../../src/store/theme";
import { Demo, PreviewPage } from "./Kit";

const visits = [
  { 日期: "12-17", 数值: 820 },
  { 日期: "12-18", 数值: 932 },
  { 日期: "12-19", 数值: 901 },
  { 日期: "12-20", 数值: 1290 },
  { 日期: "12-21", 数值: 1130 },
  { 日期: "12-22", 数值: 1520 },
  { 日期: "12-23", 数值: 1680 },
];

const series = visits.flatMap((v) => [
  { 日期: v.日期, 数值: v.数值, 系列: "请求" },
  { 日期: v.日期, 数值: Math.round(v.数值 * 0.12), 系列: "错误" },
]);

const pie = [
  { 类型: "GET", 数值: 620 },
  { 类型: "POST", 数值: 232 },
  { 类型: "PUT", 数值: 101 },
  { 类型: "DELETE", 数值: 47 },
];

/** 图表：@ant-design/charts（G2 v5）的基础几类 */
export default function Charts() {
  const mode = useResolvedTheme();
  // G2 v5 的暗色主题名。不传的话暗色下坐标轴/图例仍是深色文字，等于看不见
  const theme = mode === "dark" ? "classicDark" : "classic";

  return (
    <PreviewPage
      title="图表"
      desc="@ant-design/charts 2.x（底层 G2 v5）。业务侧的用法见仪表盘的趋势图（src/components/TrendChart.tsx，懒加载成独立 chunk，gzip 427 KB）；这一页是配置项的对照表，预览树本身在生产包里照样摇掉。"
    >
      <Demo
        title="Line 基础折线图"
        note="配置就是 G2 的 mark 语法：xField / yField / colorField。theme 跟着明暗切换。"
      >
        <Line height={240} data={visits} xField="日期" yField="数值" theme={theme} />
      </Demo>

      <Demo title="Line 多序列（colorField 分组）">
        <Line height={260} data={series} xField="日期" yField="数值" colorField="系列" theme={theme} />
      </Demo>

      <Demo title="Area 面积图">
        <Area height={240} data={visits} xField="日期" yField="数值" theme={theme} />
      </Demo>

      <Demo title="Column 柱状图">
        <Column height={240} data={visits} xField="日期" yField="数值" theme={theme} />
      </Demo>

      <Demo title="Pie 环图（innerRadius）">
        <Pie height={260} data={pie} angleField="数值" colorField="类型" innerRadius={0.6} theme={theme} />
      </Demo>
    </PreviewPage>
  );
}
