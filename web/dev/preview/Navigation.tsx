import { useState } from "react";
import { Anchor, Breadcrumb, Button, Dropdown, Menu, Pagination, Space, Steps, Tabs } from "antd";
import type { MenuProps } from "antd";
import { DownOutlined, HomeOutlined, SettingOutlined, UserOutlined } from "@ant-design/icons";
import { Demo, Line, PreviewPage } from "./Kit";

const sideMenu: MenuProps["items"] = [
  { key: "d", icon: <HomeOutlined />, label: "仪表盘" },
  {
    key: "s",
    icon: <SettingOutlined />,
    label: "系统管理",
    children: [
      { key: "u", label: "用户管理" },
      { key: "c", label: "业务配置" },
      { key: "a", label: "审计日志" },
    ],
  },
  { key: "p", icon: <UserOutlined />, label: "个人中心" },
];

/** 导航：菜单、面包屑、标签页、分页、步骤条、下拉、锚点 */
export default function Navigation() {
  const [step, setStep] = useState(1);

  return (
    <PreviewPage
      title="导航"
      desc="Menu、Breadcrumb、Tabs、Pagination、Steps、Dropdown、Anchor。侧栏那份真菜单就在 router/BasicLayout.tsx 里。"
    >
      <Demo title="Menu 菜单" used="router/BasicLayout.tsx 侧栏（theme=dark, mode=inline）" id="dev-nav-menu">
        <Space align="start" size={24} wrap>
          <div style={{ width: 220, border: "1px solid rgba(128,128,128,.25)", borderRadius: 8 }}>
            <Menu mode="inline" defaultSelectedKeys={["u"]} defaultOpenKeys={["s"]} items={sideMenu} />
          </div>
          <Menu mode="horizontal" defaultSelectedKeys={["d"]} items={sideMenu} style={{ minWidth: 360 }} />
        </Space>
      </Demo>

      <Demo title="Breadcrumb 面包屑" note="模板目前靠侧栏定位，没开面包屑；要加就挂在 BasicLayout 的 Content 上方。">
        <Breadcrumb
          items={[
            { href: "#/dashboard", title: "首页" },
            { title: "系统管理" },
            { title: "用户管理" },
          ]}
        />
      </Demo>

      <Demo title="Tabs 标签页">
        <Tabs
          defaultActiveKey="1"
          items={[
            { key: "1", label: "基本信息", children: <p>第一屏内容</p> },
            { key: "2", label: "权限", children: <p>第二屏内容</p> },
            { key: "3", label: "禁用页", disabled: true },
          ]}
        />
        <Tabs
          type="card"
          defaultActiveKey="1"
          items={[
            { key: "1", label: "卡片式 A", children: <p>card 型适合并列的编辑器/面板</p> },
            { key: "2", label: "卡片式 B" },
          ]}
        />
      </Demo>

      <Demo title="Pagination 分页" used="Table 内置分页（pages/system/AuditLog.tsx）">
        <Line align="start">
          <Pagination defaultCurrent={2} total={120} showSizeChanger />
          <Pagination defaultCurrent={3} total={500} simple size="small" />
        </Line>
      </Demo>

      <Demo title="Steps 步骤条" id="dev-nav-steps">
        <Steps
          current={step}
          items={[{ title: "填表单" }, { title: "确认", content: "当前步" }, { title: "完成" }]}
          style={{ maxWidth: 520 }}
        />
        <Space style={{ marginTop: 12 }}>
          <Button disabled={step === 0} onClick={() => setStep((s) => Math.max(0, s - 1))}>
            上一步
          </Button>
          <Button
            type="primary"
            disabled={step === 2}
            onClick={() => setStep((s) => Math.min(2, s + 1))}
          >
            下一步
          </Button>
        </Space>
      </Demo>

      <Demo title="Dropdown 下拉菜单" used="router/BasicLayout.tsx 顶栏用户菜单">
        <Dropdown
          menu={{
            items: [
              { key: "p", icon: <UserOutlined />, label: "个人中心" },
              { type: "divider" },
              { key: "out", danger: true, label: "退出登录" },
            ],
          }}
        >
          <Button>
            悬停或点击 <DownOutlined />
          </Button>
        </Dropdown>
      </Demo>

      <Demo title="Anchor 锚点" note="指向本页两个卡片（Menu / Steps）。">
        <Anchor
          items={[
            { key: "m", href: "#dev-nav-menu", title: "Menu 菜单" },
            { key: "s", href: "#dev-nav-steps", title: "Steps 步骤条" },
          ]}
        />
      </Demo>
    </PreviewPage>
  );
}
