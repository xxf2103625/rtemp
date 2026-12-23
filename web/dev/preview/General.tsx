import { Avatar, Badge, Button, Card, Divider, FloatButton, Typography } from "antd";
import {
  CheckCircleFilled,
  DeleteOutlined,
  DownloadOutlined,
  EditOutlined,
  LockOutlined,
  PlusOutlined,
  RocketOutlined,
  SearchOutlined,
  SettingOutlined,
  StarFilled,
  UserOutlined,
} from "@ant-design/icons";
import { Demo, Line, PreviewPage } from "./Kit";

/** 通用组件：按钮 / 文字 / 图标 / 头像 / 徽标 / 分割线 / 悬浮按钮 */
export default function General() {
  return (
    <PreviewPage
      title="通用"
      desc="按钮、文字、图标、头像、徽标。这一页只放无副作用的静态示例，点了不会改数据。"
    >
      <Demo title="Button 按钮" used="全站">
        <Line>
          <Button type="primary" icon={<PlusOutlined />}>
            主要
          </Button>
          <Button>默认</Button>
          <Button type="dashed">虚线</Button>
          <Button type="text">文本</Button>
          <Button type="link">链接</Button>
        </Line>
        <Divider style={{ margin: "12px 0" }} />
        <Line>
          <Button type="primary" danger>
            主要 + danger
          </Button>
          <Button danger>默认 + danger</Button>
          <Button type="link" danger>
            链接 + danger
          </Button>
          <Button type="primary" loading>
            加载中
          </Button>
          <Button disabled>禁用</Button>
        </Line>
        <Divider style={{ margin: "12px 0" }} />
        <Line>
          <Button size="small">small</Button>
          <Button>middle</Button>
          <Button size="large">large</Button>
          <Button type="text" icon={<SettingOutlined />} aria-label="纯图标按钮" />
          <Button shape="circle" icon={<EditOutlined />} />
          <Button type="primary" icon={<DownloadOutlined />} iconPlacement="end">
            图标在后
          </Button>
        </Line>
      </Demo>

      <Demo title="Typography 文字" used="pages/Dashboard.tsx、各页说明">
        <Typography.Title level={5} style={{ marginTop: 0 }}>
          level 5 标题
        </Typography.Title>
        <Typography.Paragraph>
          正文段落。次要文字 <Typography.Text type="secondary">secondary</Typography.Text>、
          <Typography.Text type="success">success</Typography.Text>、
          <Typography.Text type="warning">warning</Typography.Text>、
          <Typography.Text type="danger">danger</Typography.Text>、
          <Typography.Text disabled>disabled</Typography.Text>。
        </Typography.Paragraph>
        <Line>
          <Typography.Link href="#/dev/general">站内链接</Typography.Link>
          <Typography.Text copyable={{ text: "rtemp" }}>点我复制</Typography.Text>
          <Typography.Text editable={{ tooltip: "双击编辑" }}>可编辑文字</Typography.Text>
          <Typography.Text code>colorError</Typography.Text>
          <Typography.Text keyboard>Ctrl</Typography.Text>
          <Typography.Text mark>高亮</Typography.Text>
          <Typography.Text delete>删除线</Typography.Text>
          <Typography.Text strong>加粗</Typography.Text>
        </Line>
        <Typography.Paragraph
          type="secondary"
          ellipsis={{ rows: 2, expandable: true, symbol: "展开" }}
          style={{ marginBottom: 0 }}
        >
          折叠段落：暗色模式下这一档文字用的是 75% 不透明度（Bootstrap 的 --bs-secondary-color），
          压在卡片上 7.6:1；antd 默认的 45% 只有 3.8:1，整页会像蒙了层灰，所以 styles/theme.ts 里换了档。
        </Typography.Paragraph>
      </Demo>

      <Demo
        title="Icon 图标"
        used="router/BasicLayout.tsx 侧栏、components/ThemeToggle.tsx"
        note="@ant-design/icons 按需引入，未用到的图标不会进包。"
      >
        <Line>
          <SearchOutlined />
          <SettingOutlined />
          <LockOutlined />
          <DeleteOutlined style={{ color: "var(--ant-color-error)" }} />
          <CheckCircleFilled style={{ color: "var(--ant-color-success)" }} />
          <StarFilled style={{ color: "var(--ant-color-warning)" }} />
          <RocketOutlined style={{ fontSize: 20 }} />
        </Line>
      </Demo>

      <Demo
        title="Avatar 头像"
        used="pages/Profile.tsx、pages/system/Users.tsx 用户列"
        note="内置头像是卡通动物/风景（web/public/avatars，非真人），由后端 repo::AVATARS 随机分配。"
      >
        <Line>
          <Avatar src="/avatars/a01.svg" />
          <Avatar src="/avatars/a05.svg" shape="square" />
          <Avatar size={48} src="/avatars/a09.svg" />
          <Avatar icon={<UserOutlined />} />
          <Avatar style={{ background: "var(--ant-color-primary)" }}>R</Avatar>
          <Avatar src="/avatars/不存在.svg">兜</Avatar>
        </Line>
      </Demo>

      <Demo title="Badge 徽标" note="模板里还没用；适合挂在侧栏菜单项或统计卡上。">
        <Line>
          <Badge count={5}>
            <Card size="small" style={{ width: 72 }} styles={{ body: { padding: 12 } }}>
              收件箱
            </Card>
          </Badge>
          <Badge count={120} overflowCount={99}>
            <Card size="small" style={{ width: 72 }} styles={{ body: { padding: 12 } }}>
              未读
            </Card>
          </Badge>
          <Badge dot>
            <SettingOutlined style={{ fontSize: 22 }} />
          </Badge>
          <Badge status="success" text="运行中" />
          <Badge status="processing" text="同步中" />
          <Badge status="error" text="已停用" />
        </Line>
      </Demo>

      <Demo title="Divider 分割线" used="pages/Profile.tsx">
        <div>上半句</div>
        <Divider />
        <div>
          行内分割：<a>编辑</a>
          <Divider vertical />
          <a>删除</a>
        </div>
        <Divider dashed />
        <div>虚线之上</div>
      </Demo>

      <Demo
        title="FloatButton 悬浮按钮"
        note="它固定在视口右下角（不在卡片里），这一页离开就消失。"
      >
        <Typography.Text type="secondary">看屏幕右下角。</Typography.Text>
        <FloatButton icon={<RocketOutlined />} tooltip="FloatButton" />
      </Demo>
    </PreviewPage>
  );
}
