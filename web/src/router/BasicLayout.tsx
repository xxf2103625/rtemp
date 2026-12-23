import { Suspense, useEffect, useState } from "react";
import {
  Avatar,
  Button,
  Drawer,
  Dropdown,
  Layout,
  Menu,
  Space,
  Spin,
  type MenuProps,
} from "antd";
import {
  DashboardOutlined,
  LockOutlined,
  LogoutOutlined,
  MenuOutlined,
  SettingOutlined,
  UserOutlined,
} from "@ant-design/icons";
import { Outlet, useLocation, useNavigate } from "react-router";
import { useSite, useSiteTitle } from "../api/biz";
import { canVisit, titleOf } from "./meta";
import RequireRole from "./RequireRole";
import ChangePasswordModal from "../components/ChangePasswordModal";
import HeaderBreadcrumb from "../components/HeaderBreadcrumb";
import Hint from "../components/Hint";
import PageHeader from "../components/PageHeader";
import ThemeToggle from "../components/ThemeToggle";
import { useAtLeast } from "../hooks/useAtLeast";
import { headerBg, siderBg } from "../styles/theme";
import { logout, useAuth } from "../store/auth";
import { useResolvedTheme } from "../store/theme";
import { previewMenu } from "../../dev/preview";

const { Header, Sider, Content } = Layout;

/**
 * 系统管理分组下的页面。谁能看哪一页由 `meta.ts` 的 `requires` 决定，这里只列清单——
 * 角色再在这里判一遍就会出现"菜单藏了但 URL 进得去"那种两头不一致。
 */
const SYSTEM_PAGES = ["/system/users", "/system/biz-config", "/system/audit-logs"] as const;

/**
 * 断点照 AdminLTE 4 的出厂设置：官方 demo 是 `<body class="layout-fixed sidebar-expand-lg">`——
 * ≥992px（Bootstrap 的 lg）侧栏常驻；以下侧栏整体离屏（`margin-left: -250px`），由顶栏那个
 * 汉堡按钮拉成离屏抽屉，遮罩 `rgba(0,0,0,.2)` 一点即关。顶栏自己始终展开（`navbar-expand`），
 * 只是次要内容按断点逐档隐藏（`d-none d-md-block`），这里对应"窄屏只留图标、不显示昵称"
 * 与"窄屏不放面包屑"。断点判定见 hooks/useAtLeast.ts。
 */
/** 侧栏宽度：AdminLTE 的 --lte-sidebar-width；折叠档是它的 4.6rem */
const SIDEBAR_W = 250;

const SIDEBAR_MINI_W = 74;

/** 抽屉的可访问名来源：品牌块（侧栏与抽屉互斥渲染，这个 id 不会重复） */
const NAV_BRAND_ID = "app-nav-brand";

export default function BasicLayout() {
  const user = useAuth((s) => s.user);
  const navigate = useNavigate();
  const location = useLocation();
  const mode = useResolvedTheme();
  // 侧栏两个模式下都是深色（AdminLTE 的 semi-dark skin：深色侧栏 + 浅色头部），
  // 配色在 styles/theme.ts 的 Layout.siderBg / Menu.dark* 里
  const [pwdOpen, setPwdOpen] = useState(false);
  const [collapsed, setCollapsed] = useState(false); // 宽屏：收成图标条
  const [drawer, setDrawerOpen] = useState(false); // 窄屏：离屏抽屉
  const { data: site } = useSite();
  useSiteTitle(site?.name, "rtemp 后台管理");

  const wide = useAtLeast("lg");
  const medium = useAtLeast("md");

  // 换页、或窗口拉回宽屏，都把抽屉收掉，否则会留一层挡住内容的遮罩
  useEffect(() => {
    setDrawerOpen(false);
  }, [location.pathname, wide]);

  const roles = user?.roles ?? [];
  const systemPages = SYSTEM_PAGES.filter((p) => canVisit(p, roles));

  const items: MenuProps["items"] = [
    // 文案与页面标题区同源，见 router/meta.ts
    { key: "/dashboard", icon: <DashboardOutlined />, label: titleOf("/dashboard") },
    // 一页都看不到就不留空分组
    ...(systemPages.length
      ? [
          {
            key: "/system",
            icon: <SettingOutlined />,
            label: titleOf("/system"),
            children: systemPages.map((p) => ({ key: p, label: titleOf(p) })),
          },
        ]
      : []),
    // 组件预览只在开发模式出现，和生产包里的路由一起被摇掉
    ...(import.meta.env.DEV ? previewMenu() : []),
  ];

  const userMenu: MenuProps["items"] = [
    { key: "profile", icon: <UserOutlined />, label: "个人中心" },
    { key: "password", icon: <LockOutlined />, label: "修改密码" },
    { type: "divider" },
    { key: "logout", icon: <LogoutOutlined />, label: "退出登录" },
  ];

  const handleLogout = async () => {
    await logout();
    navigate("/login", { replace: true });
  };

  const short = site?.short_name ?? "rtemp 后台";
  // compact（宽屏折叠态）只留字母块：AdminLTE 折叠时也是藏 .brand-text 的
  const brand = (compact: boolean, id?: string) => (
    <div
      id={id}
      style={{
        height: 56,
        margin: "4px 8px",
        display: "flex",
        alignItems: "center",
        justifyContent: compact ? "center" : "flex-start",
        gap: 10,
        padding: compact ? 0 : "0 12px",
        fontWeight: 600,
        fontSize: 16,
        whiteSpace: "nowrap",
        overflow: "hidden",
        // 侧栏两个模式下都是 navy，标题色必须自己给：亮色模式下继承来的是深色正文色
        color: "rgba(255, 255, 255, 0.92)",
      }}
    >
      <span className="app-logo-mark">{short.slice(0, 1).toUpperCase()}</span>
      {compact ? null : short}
    </div>
  );

  const menu = (
    <Menu
      theme="dark"
      mode="inline"
      items={items}
      selectedKeys={[location.pathname]}
      defaultOpenKeys={[
        ...(systemPages.length ? ["/system"] : []),
        ...(import.meta.env.DEV ? ["/dev"] : []),
      ]}
      style={{ borderInlineEnd: "none" }}
      // 抽屉里点完就地关掉：点的是"当前已经在这"的那一项时 pathname 没变，
      // 光靠下面那个 effect 不会重跑，遮罩会一直盖在内容上
      onClick={({ key }) => {
        navigate(key);
        setDrawerOpen(false);
      }}
    />
  );

  return (
    <Layout style={{ minHeight: "100vh" }}>
      {wide ? (
        <Sider
          theme="dark"
          width={SIDEBAR_W}
          collapsedWidth={SIDEBAR_MINI_W}
          breakpoint={undefined}
          collapsible
          collapsed={collapsed}
          onCollapse={setCollapsed}
          // 折叠开关挪到顶栏了（AdminLTE 的汉堡就是 sidebar toggle），底部那条不要
          trigger={null}
        >
          {brand(collapsed)}
          {menu}
        </Sider>
      ) : (
        <Drawer
          placement="left"
          open={drawer}
          onClose={() => setDrawerOpen(false)}
          size={SIDEBAR_W}
          closable={false}
          destroyOnHidden
          // 面板是 role=dialog + aria-modal，但 antd 只在有 title 时才生成命名源
          // （Drawer.js:65 ariaId = 有 title 才给），没 title 就是"无名对话框"，读屏只报
          // "对话框"。这里不想要 header 那条分隔线，所以直接把品牌块的 id 当命名源传过去：
          // antd 会原样转给 rc-drawer，最后落在 role=dialog 那层上。
          aria-labelledby={NAV_BRAND_ID}
          styles={{
            // 菜单的 darkItemBg 是 transparent，底色由这层给，和常驻侧栏同一份
            body: { padding: 0, background: siderBg(mode) },
            mask: { background: "rgba(0, 0, 0, 0.2)" },
          }}
        >
          {brand(false, NAV_BRAND_ID)}
          {menu}
        </Drawer>
      )}
      <Layout>
        <Header
          style={{
            // AdminLTE 的 .app-header：不透明底 + 一条 border-bottom（sticky 时内容不从底下透上来）
            background: headerBg(mode),
            borderBottom: "1px solid var(--ant-color-border-secondary)",
            padding: wide ? "0 24px" : "0 8px",
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            position: "sticky",
            top: 0,
            zIndex: 10,
          }}
        >
          <Space align="center" size={wide ? 12 : 4}>
            {/* 触屏不挂 Tooltip（Hint），否则点完没有 mouseleave，提示会一直挂在屏幕上 */}
            <Hint title={wide ? (collapsed ? "展开导航" : "收起导航") : "打开导航"}>
              <Button
                type="text"
                size="large"
                aria-label="切换导航"
                aria-expanded={wide ? !collapsed : drawer}
                icon={<MenuOutlined />}
                onClick={() => (wide ? setCollapsed((c) => !c) : setDrawerOpen(true))}
              />
            </Hint>
            {/* 面包屑紧跟导航按钮（AdminLTE 顶栏那几项 d-none d-md-block 就占这个位） */}
            <HeaderBreadcrumb />
          </Space>
          <Space size={4}>
            <ThemeToggle />
            <Dropdown
              menu={{
                items: userMenu,
                onClick: ({ key }) => {
                  if (key === "logout") void handleLogout();
                  if (key === "password") setPwdOpen(true);
                  if (key === "profile") navigate("/profile");
                },
              }}
            >
              <Space size={8} style={{ cursor: "pointer" }}>
                <Avatar size="small" src={user?.avatar} icon={<UserOutlined />} />
                {/* 窄屏只留头像，等价于 AdminLTE 的 d-none d-md-block */}
                {medium ? user?.nickname || user?.username : null}
              </Space>
            </Dropdown>
          </Space>
        </Header>
        <Content style={{ margin: wide ? 24 : 12 }}>
          <PageHeader />
          {/* 路由级分包（router/index.tsx）的兜底：切页时短暂 loading */}
          <Suspense fallback={<Spin style={{ marginTop: 96 }} />}>
            {/* 越权直敲 URL 落 403 页，侧栏与顶栏还在，用户能直接跳去别的页面 */}
            <RequireRole>
              <Outlet />
            </RequireRole>
          </Suspense>
        </Content>
        <ChangePasswordModal open={pwdOpen} onClose={() => setPwdOpen(false)} />
      </Layout>
    </Layout>
  );
}
