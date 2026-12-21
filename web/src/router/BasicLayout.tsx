import { Dropdown, Layout, Menu, type MenuProps } from "antd";
import {
  DashboardOutlined,
  LogoutOutlined,
  SettingOutlined,
  UserOutlined,
} from "@ant-design/icons";
import { Outlet, useLocation, useNavigate } from "react-router";
import { allows } from "../auth/role";
import { logout, useAuth } from "../store/auth";

const { Header, Sider, Content } = Layout;

export default function BasicLayout() {
  const user = useAuth((s) => s.user);
  const navigate = useNavigate();
  const location = useLocation();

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
            children: [{ key: "/system/users", label: "用户管理" }],
          },
        ]
      : []),
  ];

  const userMenu: MenuProps["items"] = [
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
            height: 48,
            margin: 8,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            color: "#fff",
            fontWeight: 600,
          }}
        >
          rtemp 后台
        </div>
        <Menu
          theme="dark"
          mode="inline"
          items={items}
          selectedKeys={[location.pathname]}
          defaultOpenKeys={canAdmin ? ["/system"] : []}
          onClick={({ key }) => navigate(key)}
        />
      </Sider>
      <Layout>
        <Header
          style={{
            background: "#fff",
            padding: "0 24px",
            display: "flex",
            justifyContent: "flex-end",
            alignItems: "center",
          }}
        >
          <Dropdown menu={{ items: userMenu, onClick: ({ key }) => { if (key === "logout") void handleLogout(); } }}>
            <span style={{ cursor: "pointer" }}>
              <UserOutlined style={{ marginRight: 8 }} />
              {user?.nickname || user?.username}
            </span>
          </Dropdown>
        </Header>
        <Content style={{ margin: 16 }}>
          <Outlet />
        </Content>
      </Layout>
    </Layout>
  );
}
