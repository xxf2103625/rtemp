import { useState } from "react";
import {
  App,
  Button,
  Descriptions,
  Empty,
  Image,
  List,
  Popover,
  Progress,
  Skeleton,
  Space,
  Flex,
  Statistic,
  Table,
  Tag,
  Timeline,
  Typography,
  type TableProps,
} from "antd";
import { ArrowUpOutlined, LikeOutlined, MessageOutlined, StarOutlined } from "@ant-design/icons";
import BatchTable from "../../src/components/BatchTable";
import Hint from "../../src/components/Hint";
import { Demo, Line, PreviewPage } from "./Kit";

interface Row {
  id: number;
  name: string;
  role: string;
  enabled: boolean;
}

const rows: Row[] = [
  { id: 1, name: "admin", role: "超级管理员", enabled: true },
  { id: 2, name: "auditor", role: "审计员", enabled: true },
  { id: 3, name: "ops", role: "管理员", enabled: false },
  { id: 4, name: "viewer", role: "访客", enabled: true },
];

const presets = ["red", "orange", "gold", "yellow", "lime", "green", "cyan", "blue", "purple", "magenta"];

/** 数据展示：表格、列表、描述、统计、标签、时间轴、进度、骨架屏 */
export default function DataDisplay() {
  const { message } = App.useApp();
  const [data, setData] = useState(rows);

  const columns: NonNullable<TableProps<Row>["columns"]> = [
    { title: "用户名", dataIndex: "name", render: (v: string) => <Typography.Text strong>{v}</Typography.Text> },
    {
      title: "角色",
      dataIndex: "role",
      render: (v: string) => <Tag color={v === "超级管理员" ? "red" : "default"}>{v}</Tag>,
    },
    {
      title: "状态",
      dataIndex: "enabled",
      render: (v: boolean) => (
        <Tag color={v ? "success" : "default"} variant={v ? "solid" : undefined}>
          {v ? "启用" : "停用"}
        </Tag>
      ),
    },
    {
      title: "操作",
      key: "op",
      render: () => (
        <Space size={4}>
          <Button type="link" size="small">
            编辑
          </Button>
          <Button type="link" size="small" danger>
            删除
          </Button>
        </Space>
      ),
    },
  ];

  const toggle = (sel: Row[], enabled: boolean) => {
    const ids = new Set(sel.map((r) => r.id));
    setData((rs) => rs.map((r) => (ids.has(r.id) ? { ...r, enabled } : r)));
    message.success(`已${enabled ? "启用" : "停用"} ${sel.length} 条`);
  };

  return (
    <PreviewPage
      title="数据展示"
      desc="表格（含项目自己的批量封装）、列表、描述列表、统计、标签、时间轴、进度、骨架屏。"
    >
      <Demo
        title="Table 表格"
        used="components/BatchTable.tsx（本项目所有列表页）"
        note="列表页一律用 BatchTable 而不是裸 Table：不传 batchActions 时它就是普通 Table。"
      >
        <Table rowKey="id" size="small" columns={columns} dataSource={data} pagination={{ pageSize: 3 }} />
      </Demo>

      <Demo
        title="BatchTable 批量选择 + 批量动作"
        used="pages/system/Users.tsx"
        note="勾上左边的复选框才会出现动作条；「批量停用」在选中行全都已停用时禁用（enabled 谓词），「批量删除」点击先弹确认（confirm 文案带条数）。动作自己决定提示与失败处理，组件不清空勾选，方便就地重试。"
      >
        <BatchTable
          rowKey="id"
          size="small"
          columns={columns}
          dataSource={data}
          pagination={false}
          batchActions={[
            { key: "on", label: "批量启用", run: async (sel) => toggle(sel, true) },
            {
              key: "off",
              label: "批量停用",
              enabled: (sel) => sel.some((r) => r.enabled),
              run: async (sel) => toggle(sel, false),
            },
            {
              key: "del",
              label: "批量删除",
              danger: true,
              confirm: (sel) => `确认删除选中的 ${sel.length} 条？`,
              run: async (sel) => {
                const ids = new Set(sel.map((r) => r.id));
                setData((rs) => rs.filter((r) => !ids.has(r.id)));
                message.success(`已删除 ${sel.length} 条`);
              },
            },
          ]}
        />
      </Demo>

      <Demo
        title="Tag 标签"
        used="pages/system/Users.tsx 角色列、pages/system/AuditLog.tsx 结果列"
        note="色阶不是 antd 默认值：styles/theme.ts 的 tagScale() 按 AdminLTE 种子现算 底/边/字，13 支预设色 + 4 档状态色共用，78 个组合的字压底都在 4.8:1 以上。切主题再看一遍，暗色是另一套底。"
      >
        <Line>
          {presets.map((c) => (
            <Tag key={c} color={c}>
              {c}
            </Tag>
          ))}
        </Line>
        <Line>
          {presets.slice(0, 5).map((c) => (
            <Tag key={c} color={c} variant="solid">
              {c} solid
            </Tag>
          ))}
          {presets.slice(5, 8).map((c) => (
            <Tag key={c} color={c} variant="outlined">
              {c} outlined
            </Tag>
          ))}
        </Line>
        <Line>
          <Tag color="success">成功</Tag>
          <Tag color="processing">进行中</Tag>
          <Tag color="error">失败</Tag>
          <Tag color="warning">告警</Tag>
          <Tag color="success" variant="solid">
            成功 solid
          </Tag>
          <Tag>默认标签</Tag>
          <Tag variant="filled">无边框</Tag>
          <Tag icon={<StarOutlined />} color="gold">
            带图标
          </Tag>
          <Tag closable onClose={() => message.info("标签已关闭")}>
            可关闭
          </Tag>
        </Line>
      </Demo>

      <Demo title="Descriptions 描述列表" note="详情页比 Table 更合适。">
        <Descriptions
          bordered
          size="small"
          column={{ xs: 1, md: 2 }}
          items={[
            { key: "1", label: "实例名", children: "rtemp-dev" },
            { key: "2", label: "版本", children: <Typography.Text code>0.1.0</Typography.Text> },
            { key: "3", label: "数据库", children: "SQLite（默认）/ PostgreSQL" },
            { key: "4", label: "状态", children: <Tag color="success">运行中</Tag> },
          ]}
        />
      </Demo>

      <Demo title="Statistic 统计" used="pages/Dashboard.tsx">
        <Space size={48} wrap>
          <Statistic
            title="在线用户"
            value={1128}
            prefix={<ArrowUpOutlined />}
            styles={{ content: { color: "var(--ant-color-success)" } }}
          />
          <Statistic title="今日请求" value={93120} suffix="/ 10 万" />
          <Statistic
            title="错误率"
            value={0.42}
            precision={2}
            suffix="%"
            styles={{ content: { color: "var(--ant-color-warning)" } }}
          />
        </Space>
      </Demo>

      <Demo title="List 列表" note="比 Table 轻，适合侧栏或卡片内的条目流。">
        <List
          size="small"
          dataSource={rows.slice(0, 3)}
          renderItem={(r) => (
            <List.Item
              actions={[
                <a key="e">编辑</a>,
                <a key="d" style={{ color: "var(--ant-color-error)" }}>
                  删除
                </a>,
              ]}
            >
              <List.Item.Meta
                avatar={<Image src="/avatars/a02.svg" width={32} height={32} preview={false} />}
                title={<Typography.Text>{r.name}</Typography.Text>}
                description={`${r.role} · ${r.enabled ? "启用" : "停用"}`}
              />
            </List.Item>
          )}
        />
      </Demo>

      <Demo title="Timeline 时间轴" note="审计详情、发布记录都可以用它。">
        <Timeline
          items={[
            { color: "green", content: "12-23 11:59 admin 登录成功" },
            { color: "blue", content: "12-23 12:01 admin 修改业务配置 site.name" },
            { color: "red", content: "12-23 12:04 viewer 尝试访问 /system/roles 被拒（403）" },
            { content: "12-23 12:10 定时任务清理审计日志" },
          ]}
        />
      </Demo>

      <Demo title="Progress 进度条" note="line / circle / 成功 / 异常四档。">
        <Flex vertical gap={10}>
          <Progress percent={30} />
          <Progress percent={70} status="active" />
          <Progress percent={100} />
          <Progress percent={50} status="exception" />
          <Space size={24}>
            <Progress type="circle" percent={75} size={72} />
            <Progress type="circle" percent={100} size={72} />
          </Space>
        </Flex>
      </Demo>

      <Demo title="Skeleton / Empty 兜底态" used="pages/system/BizConfig.tsx 加载骨架">
        <Skeleton active avatar paragraph={{ rows: 2 }} />
        <Empty description="还没有审计日志">
          <Button type="primary">去生成一条</Button>
        </Empty>
      </Demo>

      <Demo
        title="Image / Tooltip / Popover"
        used="components/Hint.tsx（Tooltip 只在 hover:hover 的设备上挂载）"
      >
        <Line align="start">
          <Image src="/avatars/a04.svg" width={72} height={72} />
          {/* 业务里不直接用裸 Tooltip：触屏点完没有 mouseleave，提示会永远挂着，走 Hint */}
          <Hint title="悬停提示">
            <Button>Tooltip</Button>
          </Hint>
          <Popover
            title="Popover 标题"
            content={
              <Space>
                <MessageOutlined />
                <LikeOutlined />
                <StarOutlined />
              </Space>
            }
          >
            <Button>Popover</Button>
          </Popover>
        </Line>
      </Demo>
    </PreviewPage>
  );
}
