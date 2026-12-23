import { Card, Col, Collapse, Divider, Flex, Layout, Row, Space, Splitter, theme } from "antd";
import { EditOutlined, SettingOutlined, ShareAltOutlined } from "@ant-design/icons";
import { Cell, Demo, PreviewPage } from "./Kit";

/** 布局组件：栅格、弹性盒、间距、卡片、折叠、分隔面板、页面骨架 */
export default function Blocks() {
  const { token } = theme.useToken();

  return (
    <PreviewPage
      title="布局"
      desc="栅格、Flex、Space、Card、Collapse、Splitter 和页面骨架。色块颜色取自当前主题 token，切主题会跟着变。"
    >
      <Demo
        title="Row / Col 栅格"
        used="pages/Dashboard.tsx 统计卡"
        note="24 列制。xs/sm/md/lg 是响应式断点，窄屏（<768px）统计卡会自动堆成一列。"
      >
        <Row gutter={[12, 12]}>
          <Col span={12}>
            <Cell>span 12</Cell>
          </Col>
          <Col span={12}>
            <Cell>span 12</Cell>
          </Col>
          <Col xs={24} md={8}>
            <Cell>xs 24 / md 8</Cell>
          </Col>
          <Col xs={24} md={16}>
            <Cell>xs 24 / md 16</Cell>
          </Col>
        </Row>
      </Demo>

      <Demo title="Flex 弹性盒" used="dev/preview/Kit.tsx 自身">
        <Flex gap={12} justify="space-between" align="center">
          <Cell>左</Cell>
          <Cell>中</Cell>
          <Cell>右</Cell>
        </Flex>
        <Divider style={{ margin: "12px 0" }} />
        <Flex vertical gap={8}>
          <Cell>vertical + gap 8</Cell>
          <Cell>第二行</Cell>
        </Flex>
      </Demo>

      <Demo title="Space 间距" used="各页工具条、操作列">
        <Space wrap size={4}>
          <Cell>size 4</Cell>
          <Cell>紧凑</Cell>
        </Space>
        <Divider vertical style={{ height: 28 }} />
        <Space wrap size={16}>
          <Cell>size 16</Cell>
          <Cell>宽松</Cell>
        </Space>
      </Demo>

      <Demo
        title="Card 卡片"
        used="pages/system/BizConfig.tsx、pages/Profile.tsx"
        note="左：普通卡；右：loading 态（骨架屏占位）与底部 actions。圆角走 styles/theme.ts 的 6px（Bootstrap 的 .375rem）。"
      >
        <Row gutter={[12, 12]}>
          <Col xs={24} md={8}>
            <Card size="small" title="普通卡">
              内容区。标题右侧可挂 <a>操作</a>。
            </Card>
          </Col>
          <Col xs={24} md={8}>
            <Card size="small" title="loading" loading>
              这行字看不见，被骨架屏盖住了
            </Card>
          </Col>
          <Col xs={24} md={8}>
            <Card
              size="small"
              title="actions"
              actions={[<EditOutlined key="e" />, <SettingOutlined key="s" />, <ShareAltOutlined key="sh" />]}
            >
              底部三个动作
            </Card>
          </Col>
        </Row>
      </Demo>

      <Demo title="Collapse 折叠面板" note="适合放次要配置项，模板里暂时没用。">
        <Collapse
          defaultActiveKey={["1"]}
          items={[
            { key: "1", label: "面板一（默认展开）", children: "面板内容" },
            { key: "2", label: "面板二", children: "折叠起来的内容" },
          ]}
        />
      </Demo>

      <Demo title="Splitter 可拖拽分隔" note="拖动中间那条缝试试。">
        <Splitter style={{ height: 120, boxShadow: `0 0 0 1px ${token.colorBorderSecondary}` }}>
          <Splitter.Panel defaultSize="60%">
            <div style={{ padding: 12 }}>左栏 60%</div>
          </Splitter.Panel>
          <Splitter.Panel>
            <div style={{ padding: 12 }}>右栏自适应</div>
          </Splitter.Panel>
        </Splitter>
      </Demo>

      <Demo
        title="Layout 页面骨架"
        used="router/BasicLayout.tsx"
        note="真实布局是「深色侧栏 + 浅色头部」（AdminLTE 的 semi-dark skin），配色在 styles/theme.ts 的 Layout.siderBg / Menu.dark* 里。这里只是缩略示意。"
      >
        <Layout style={{ border: `1px solid ${token.colorBorderSecondary}` }}>
          <Layout.Header
            style={{ height: 40, lineHeight: "40px", padding: "0 12px", background: token.colorFillTertiary }}
          >
            Header
          </Layout.Header>
          <Layout>
            <Layout.Sider width={110} style={{ background: "#1f2d3d" }}>
              <span style={{ color: "rgba(255,255,255,.75)", paddingLeft: 12 }}>Sider</span>
            </Layout.Sider>
            <Layout.Content style={{ padding: 12 }}>Content（页面都挂在它的 Outlet 上）</Layout.Content>
          </Layout>
        </Layout>
      </Demo>
    </PreviewPage>
  );
}
