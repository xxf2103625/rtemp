import { Suspense, useEffect, useState } from "react";
import {
  Avatar,
  Button,
  Drawer,
  Dropdown,
  Grid,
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
import { allows } from "../auth/role";
import { titleOf } from "./meta";
import ChangePasswordModal from "../components/ChangePasswordModal";
import Hint from "../components/Hint";
import PageHeader from "../components/PageHeader";
import ThemeToggle from "../components/ThemeToggle";
import { siderBg } from "../styles/theme";
import { logout, useAuth } from "../store/auth";
import { useTheme } from "../store/theme";
import { previewMenu } from "../../dev/preview";

const { Header, Sider, Content } = Layout;

/**
 * 断点照 AdminLTE 4 的出厂设置：官方 demo 是 `<body class="layout-fixed sidebar-expand-lg">`——
 * ≥992px（Bootstrap 的 lg）侧栏常驻；以下侧栏整体离屏（`margin-left: -250px`），由顶栏那个
 * 汉堡按钮拉成离屏抽屉，遮罩 `rgba(0,0,0,.2)` 一点即关。顶栏自己始终展开（`navbar-expand`），
 * 只是次要内容按断点逐档隐藏（`d-none d-md-block`），这里对应"窄屏只留图标、不显示昵称"。
 */
const LG = "(min-width: 992px)";
const MD = "(min-width: 768px)";
/** 侧栏宽度：AdminLTE 的 --lte-sidebar-width；折叠档是它的 4.6rem */
const SIDEBAR_W = 250;
const SIDEBAR_MINI_W = 74;

export default function BasicLayout() {
  const user = useAuth((s) => s.user);
  const navigate = useNavigate();
  const location = useLocation();
  const mode = useTheme((s) => s.mode);
  // 侧栏两个模式下都是深色（AdminLTE 的 semi-dark skin：深色侧栏 + 浅色头部），
  // 配色在 styles/theme.ts 的 Layout.siderBg / Menu.dark* 里
  const [pwdOpen, setPwdOpen] = useState(false);
  const [collapsed, setCollapsed] = useState(false); // 宽屏：收成图标条
  const [drawer, setDrawerOpen] = useState(false); // 窄屏：离屏抽屉
  const { data: site } = useSite();
  useSiteTitle(site?.name, "rtemp 后台管理");

  const screens = Grid.useBreakpoint();
  // 首帧 useBreakpoint 还是空对象：直接问 matchMedia，免得窄屏首帧闪出常驻侧栏
  const wide = screens.lg ?? window.matchMedia(LG).matches;
  const medium = screens.md ?? window.matchMedia(MD).matches;

  // 换页、或窗口拉回宽屏，都把抽屉收掉，否则会留一层挡住内容的遮罩
  useEffect(() => {
    setDrawerOpen(false);
  }, [location.pathname, wide]);

  const roles = user?.roles ?? [];
  const canAdmin = allows(roles, "admin");

  const items: MenuProps["items"] = [
    // 文案与页面标题区同源，见 router/meta.ts
    { key: "/dashboard", icon: <DashboardOutlined />, label: titleOf("/dashboard") },
    ...(canAdmin
      ? [
          {
            key: "/system",
            icon: <SettingOutlined />,
            label: titleOf("/system"),
            children: [
              { key: "/system/users", label: titleOf("/system/users") },
              { key: "/system/biz-config", label: titleOf("/system/biz-config") },
              { key: "/system/audit-logs", label: titleOf("/system/audit-logs") },
            ],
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
  const brand = (compact: boolean) => (
    <div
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
        ...(canAdmin ? ["/system"] : []),
        ...(import.meta.env.DEV ? ["/dev"] : []),
      ]}
      style={{ borderInlineEnd: "none" }}
      onClick={({ key }) => navigate(key)}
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
          styles={{
            // 菜单的 darkItemBg 是 transparent，底色由这层给，和常驻侧栏同一份
            body: { padding: 0, background: siderBg(mode) },
            mask: { background: "rgba(0, 0, 0, 0.2)" },
          }}
        >
          {brand(false)}
          {menu}
        </Drawer>
      )}
      <Layout>
        <Header
          style={{
            background: "transparent",
            padding: wide ? "0 24px" : "0 8px",
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            position: "sticky",
            top: 0,
            zIndex: 10,
          }}
        >
          {/* 触屏不挂 Tooltip（Hint），否则点完没有 mouseleave，提示会一直挂在屏幕上 */}
          <Hint title={wide ? (collapsed ? "展开导航" : "收起导航") : "打开导航"}>
            <Button
              type="text"
              size="large"
              aria-label="切换导航"
              icon={<MenuOutlined />}
              onClick={() => (wide ? setCollapsed((c) => !c) : setDrawerOpen(true))}
            />
          </Hint>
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
            <Outlet />
          </Suspense>
        </Content>
        <ChangePasswordModal open={pwdOpen} onClose={() => setPwdOpen(false)} />
      </Layout>
    </Layout>
  );
}
