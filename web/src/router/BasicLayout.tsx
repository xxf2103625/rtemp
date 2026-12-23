import { Suspense } from "react";
import { Avatar, Dropdown, Layout, Menu, Space, Spin, type MenuProps } from "antd";
import { useState } from "react";
import {
  DashboardOutlined,
  LockOutlined,
  LogoutOutlined,
  SettingOutlined,
  UserOutlined,
} from "@ant-design/icons";
import { Outlet, useLocation, useNavigate } from "react-router";
import { useSite, useSiteTitle } from "../api/biz";
import { allows } from "../auth/role";
import ChangePasswordModal from "../components/ChangePasswordModal";
import ThemeToggle from "../components/ThemeToggle";
import { logout, useAuth } from "../store/auth";
import { previewMenu } from "../../dev/preview";

const { Header, Sider, Content } = Layout;

export default function BasicLayout() {
  const user = useAuth((s) => s.user);
  const navigate = useNavigate();
  const location = useLocation();
  // 侧栏两个模式下都是深色（AdminLTE 的 semi-dark skin：深色侧栏 + 浅色头部），
  // 配色在 styles/theme.ts 的 Layout.siderBg / Menu.dark* 里定
  const [pwdOpen, setPwdOpen] = useState(false);
  const { data: site } = useSite();
  useSiteTitle(site?.name, "rtemp 后台管理");

  const roles = user?.roles ?? [];
  const canAdmin = allows(roles, "admin");

  const items: MenuProps["items"] = [
    { key: "/dashboard", icon: <DashboardOutlined />, label: "仪表盘" },
    ...(canAdmin
      ? [
          {
            key: "/system",
            icon: <SettingOutlined />,
            label: "系统管理",
            children: [
              { key: "/system/users", label: "用户管理" },
              { key: "/system/biz-config", label: "业务配置" },
              { key: "/system/audit-logs", label: "审计日志" },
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

  return (
    <Layout style={{ minHeight: "100vh" }}>
      <Sider theme="dark" breakpoint={undefined} collapsible>
        <div
          style={{
            height: 56,
            margin: "4px 8px",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            gap: 10,
            fontWeight: 600,
            fontSize: 16,
            // 侧栏两个模式下都是 navy，标题色必须自己给：亮色模式下继承来的是深色正文色
            color: "rgba(255, 255, 255, 0.92)",
          }}
        >
          <span className="app-logo-mark">
            {(site?.short_name ?? "R").slice(0, 1).toUpperCase()}
          </span>
          {site?.short_name ?? "rtemp 后台"}
        </div>
        <Menu
          theme="dark"
          mode="inline"
          items={items}
          selectedKeys={[location.pathname]}
          defaultOpenKeys={[
            ...(canAdmin ? ["/system"] : []),
            ...(import.meta.env.DEV ? ["/dev"] : []),
          ]}
          onClick={({ key }) => navigate(key)}
        />
      </Sider>
      <Layout>
        <Header
          style={{
            background: "transparent",
            padding: "0 24px",
            display: "flex",
            justifyContent: "flex-end",
            alignItems: "center",
            position: "sticky",
            top: 0,
            zIndex: 10,
          }}
        >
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
                {user?.nickname || user?.username}
              </Space>
            </Dropdown>
          </Space>
        </Header>
        <Content style={{ margin: 24 }}>
          {/* 路由级分包（router/index.tsx）的兜底：切页时短暂 loading */}
          <Suspense fallback={<Spin style={{ marginTop: 96 }} />}>
            <Outlet />
          </Suspense>
        </Content>
      </Layout>
      <ChangePasswordModal open={pwdOpen} onClose={() => setPwdOpen(false)} />
    </Layout>
  );
}
