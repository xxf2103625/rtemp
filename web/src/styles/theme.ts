import { theme as antdTheme, type ThemeConfig } from "antd";
import type { ThemeMode } from "../store/theme";

/**
 * 配色取自 AdminLTE 4 的扩展色板（https://adminlte.io/themes/v4/docs/colors.html）：
 * 九个彩色 + 五个中性色在 OKLCH 里生成，每个彩色配白字都 ≥ 4.5:1，语义色沿用
 * Bootstrap 5.3 的 theme colors。圆角是 Bootstrap 的 .375/.5/.25/.125rem 刻度，
 * 也就是 antd 的 6/8/4/2。
 *
 * 两个模式的分工（照 AdminLTE 自己的规则 + antd 暗色算法的实际行为，实测值见
 * styles/theme.test.ts）：
 * - **实心面**（按钮、选中项、进度条、Tag）用同一批种子色。antd 的暗色算法会再
 *   压暗一档（sky→`#126c98`、danger→`#be303e`），压完配白字仍是 5.0 / 4.6:1。
 * - **当文字/链接用**时暗色下换成同色相的提亮档（Bootstrap 的 `*-text-emphasis`
 *   思路）：`colorLink` 给 `#6cbcee` 渲染成 `#5fa3cd`，压在 `#16191d` 上 6.4:1；
 *   `color*Text` 四档实测 4.6 ~ 5.7:1。不这么做的话 `#127caf` 当文字只有 3.3:1。
 * - 一处没救：`type="link"` 的 danger 走的是实心 `colorError`（暗色 3.1:1），
 *   Bootstrap 暗色的 `.text-danger` 同样如此；要稳就用实心 Tag/按钮配白字。
 */
export const lte = {
  // 彩色（白字均 ≥ 4.5:1）
  sky: "#127caf", // 经典 AdminLTE 蓝，本版重做到白字可读
  indigo: "#6f60ea",
  violet: "#9553db",
  fuchsia: "#b347be",
  pink: "#cd388d",
  orange: "#c84e10",
  amber: "#a56710",
  olive: "#5f7f0f",
  teal: "#12827d",
  // 中性色（侧栏那一族，冷调）
  navy: "#1d2d4c",
  steel: "#3a4860",
  slate: "#566577",
  graphite: "#32363c",
  midnight: "#1e1d2d",
  // Bootstrap 5.3 theme colors
  success: "#198754",
  warning: "#ffc107",
  danger: "#dc3545",
  info: "#0dcaf0",
  // 暗色下的文字档：同色相提亮到压在 #212529 上仍 ≥ 4.5:1。
  // 注意 antd 的暗色算法还会把 colorLink/colorPrimaryText 再压暗一档
  // （给 #4ba3d4 实际渲染出 #438eb7，只剩 4.25:1），所以这里的值是照着
  // **渲染结果**定的：#6cbcee 渲染后仍稳过 4.5:1。
  skyText: "#6cbcee",
  tealText: "#3fa79f",
  amberText: "#d0913a",
  successText: "#3fa877",
  dangerText: "#e4606d",
  // Bootstrap 5.3 的表面与描边
  lightLayout: "#f8f9fa", // gray-100 / body-tertiary
  lightBorder: "#dee2e6", // gray-200~300
  lightBorderSoft: "#e9ecef",
  lightInk: "#212529", // gray-900，Bootstrap 亮色正文色
  darkBase: "#1b1f24", // 比 body-bg 再深一档，容器才能被算法抬到 #212529
  darkInk: "#f8f9fa",
  darkBorder: "rgba(255, 255, 255, 0.15)",
  darkTableHead: "#2c3034", // body-secondary
  siderLight: "#1d2d4c", // navy：AdminLTE 的 semi-dark 侧栏
  siderDark: "#16233c", // navy 压暗一档，暗色下仍与容器分得开
} as const;

/** 侧栏在两个模式下都是深色（AdminLTE 的 semi-dark skin），菜单色只算一份 */
const menuOnNavy = {
  darkItemBg: "transparent",
  darkSubMenuItemBg: "rgba(0, 0, 0, 0.18)",
  darkItemColor: "rgba(255, 255, 255, 0.75)", // Bootstrap 深色面上的 nav-link
  darkItemHoverBg: "rgba(255, 255, 255, 0.08)",
  darkItemHoverColor: "#ffffff",
  darkItemSelectedBg: lte.sky,
  darkItemSelectedColor: "#ffffff",
  itemBorderRadius: 6,
  itemMarginInline: 8,
  itemHeight: 40,
  itemPaddingInline: 12,
};

/**
 * Alert 的底色与描边自己给，不用 antd 从种子色推导的那套（实测值都在下面）。
 *
 * 推导值两个模式都跑偏：
 * - 亮色 info 底 `#b6c2bf`（OKLab L 0.80）、warning 底 `#e6e0cf`（L 0.91）。种子色本身
 *   只有 L 0.55，跟白做 alpha 混合只能得到**中明度、彩度被冲光**的灰调：压在白卡片
 *   （L 1.0）上像两块脏印子，而暖米与冷灰同页摆放还会互相染色（同时对比把米色推黄、
 *   把灰色推青），于是"看着不舒服"。
 * - 暗色 info 底 `#111919`（L 0.21）比页面底 `#16191d`（L 0.21）还暗，边框 `#133534`
 *   对容器只有 1.03:1：边界看不见、色相全丢，只剩一个洞。
 *
 * 换成 Bootstrap `*-bg-subtle / *-border-subtle` 那两层。配方（数值由 styles/theme.test.ts
 * 逐条钉住）：
 *
 * | 档 | OKLab 明度 L | 彩度 C |
 * | --- | --- | --- |
 * | 亮色底 | 0.955（白卡 1.0 与页面底 0.98 之上偏浅） | 种子的 ~0.34 倍 |
 * | 亮色边 | 0.87 | 种子的 ~0.54 倍 |
 * | 暗色底 | 0.37（页面底 0.21、容器 0.32 之上） | 种子的 ~0.43 倍 |
 * | 暗色边 | 0.50 | 种子的 ~0.63 倍 |
 *
 * 三条讲究：
 *
 * 1. **色相跟的是 sRGB 色相角，不是 OKLCH 色相角**。种子红 `#dc3545` 的 OKLCH 角是 80°
 *    （偏橙），沿等色相角提亮会淡成砖茶色--那正是"脏"的另一半成因；保持 sRGB 角等价于
 *    "往白里兑"，也就是人给这支颜色起的名字（红/琥珀/青/绿），淡下来仍是同一档语义。
 * 2. **彩度三档递增**：色块最低（只够读出是哪档语义）、边框居中（负责边界可读）、图标
 *    最高（暗色下把 Alert 作用域里的 `colorX` 换成提亮档，实心种子压在自己的色块上只有
 *    2.2~2.4:1，换完 3.2~3.9:1）。正文沿用 antd 的 `colorText`：亮 13.5:1、暗 7.5:1。
 * 3. **暗色的"加色"是提亮不是压暗**，所以 Alert 底恒比它所在的容器亮一档（对页面底
 *    1.65~1.74:1），不再往容器里挖洞。
 */
const alertTint = {
  light: {
    warning: { bg: "#feeddd", border: "#eeceae" },
    info: { bg: "#dcf7f4", border: "#abe0dc" },
    success: { bg: "#e2f6e9", border: "#b7e0c6" },
    error: { bg: "#ffe9e8", border: "#f7c7c5" },
  },
  dark: {
    warning: { bg: "#523a22", border: "#805a32" },
    info: { bg: "#1a4846", border: "#21716d" },
    success: { bg: "#284835", border: "#3c7052" },
    error: { bg: "#573534", border: "#895151" },
  },
} as const;

export function adminlteTheme(mode: ThemeMode): ThemeConfig {
  const dark = mode === "dark";
  const tint = alertTint[mode];
  return {
    algorithm: dark ? antdTheme.darkAlgorithm : antdTheme.defaultAlgorithm,
    cssVar: {},
    token: {
      // 语义色：实心面两个模式同一批值（白字均过 4.5:1）
      colorPrimary: lte.sky,
      colorSuccess: lte.success,
      colorWarning: lte.amber, // 不用 Bootstrap 的 #ffc107：它在 antd 里既当背景也当文字，
      colorError: lte.danger, //  黄底压白字只有 1.6:1；amber 是 AdminLTE 给 pending 用的那支
      colorInfo: lte.teal,
      // 文字档：暗色下必须提亮，否则链接/文字型按钮压在 #212529 上只有 3.3:1
      colorLink: dark ? lte.skyText : lte.sky,
      colorLinkHover: dark ? "#7cc0e6" : lte.sky,
      ...(dark
        ? {
            colorPrimaryText: lte.skyText,
            colorPrimaryTextHover: "#7cc0e6",
            colorPrimaryTextActive: lte.sky,
            colorSuccessText: lte.successText,
            colorWarningText: lte.amberText,
            colorErrorText: lte.dangerText,
            colorInfoText: lte.tealText,
          }
        : {}),
      // 表面与描边取 Bootstrap 的值
      colorTextBase: dark ? lte.darkInk : lte.lightInk,
      colorBgBase: dark ? lte.darkBase : "#ffffff",
      colorBgLayout: dark ? "#16191d" : lte.lightLayout,
      colorBorder: dark ? lte.darkBorder : lte.lightBorder,
      colorBorderSecondary: dark ? "rgba(255, 255, 255, 0.1)" : lte.lightBorderSoft,
      // 圆角：Bootstrap 的 .375rem / .5rem / .25rem / .125rem
      borderRadius: 6,
      borderRadiusLG: 8,
      borderRadiusSM: 4,
      borderRadiusXS: 2,
    },
    components: {
      Layout: {
        siderBg: dark ? lte.siderDark : lte.siderLight,
        headerBg: dark ? "#212529" : "#ffffff",
        bodyBg: dark ? "#16191d" : lte.lightLayout,
        triggerBg: dark ? "#111b2e" : "#16233c",
        triggerColor: "rgba(255, 255, 255, 0.65)",
      },
      Menu: menuOnNavy,
      Table: {
        headerBg: dark ? lte.darkTableHead : lte.lightLayout,
        rowHoverBg: dark ? "rgba(255, 255, 255, 0.05)" : "rgba(18, 124, 175, 0.06)",
        borderColor: dark ? "rgba(255, 255, 255, 0.1)" : lte.lightBorderSoft,
        headerSplitColor: dark ? "rgba(255, 255, 255, 0.1)" : lte.lightBorderSoft,
      },
      // 这几条只作用于 Alert 自己的样式作用域（Alert 的底色读 colorXBg、描边读 colorXBorder、
      // 图标读 colorX；Alert 正文读全局 colorText，所以不在这里动）
      Alert: {
        colorWarningBg: tint.warning.bg,
        colorWarningBorder: tint.warning.border,
        colorInfoBg: tint.info.bg,
        colorInfoBorder: tint.info.border,
        colorSuccessBg: tint.success.bg,
        colorSuccessBorder: tint.success.border,
        colorErrorBg: tint.error.bg,
        colorErrorBorder: tint.error.border,
        // 暗色下图标换成同色相提亮档：实心种子色压在自己的色块上只有 2.2~2.4:1，
        // 提亮档 3.2~3.9:1（非文字元素按 3:1 要求）
        ...(dark
          ? {
              colorWarning: lte.amberText,
              colorInfo: lte.tealText,
              colorSuccess: lte.successText,
              colorError: lte.dangerText,
            }
          : {}),
      },
    },
  };
}
