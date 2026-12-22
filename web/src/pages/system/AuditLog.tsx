import { useState } from "react";
import { Button, Space, Tag, type TableProps } from "antd";
import { ReloadOutlined } from "@ant-design/icons";
import { useQuery } from "@tanstack/react-query";
import dayjs from "dayjs";
import { api } from "../../api/http";
import type { AuditEntry, PageData } from "../../api/types";
import { usePolicy } from "../../api/biz";
// 审计流水不挂 batchActions：只读流水没有可批量执行的动作，
// 用同一张表组件但不启用批量（组件退化成普通 Table）
import BatchTable from "../../components/BatchTable";

// 方法/状态用颜色区分，扫读审计流水更快
const METHOD_COLOR: Record<string, string> = {
  GET: "default",
  POST: "green",
  PUT: "blue",
  DELETE: "red",
  PATCH: "purple",
};

function statusColor(status: number): string {
  if (status >= 500) return "red";
  if (status >= 400) return "orange";
  if (status >= 300) return "blue";
  return "green";
}

export default function AuditLog() {
  const { data: policy } = usePolicy();

  const [page, setPage] = useState(1);
  const [size, setSize] = useState(policy?.pagination.default_size ?? 20);

  const listQuery = useQuery({
    queryKey: ["audit-logs", page, size],
    queryFn: () => api.get<PageData<AuditEntry>>("/audit-logs", { params: { page, size } }),
  });

  const columns: TableProps<AuditEntry>["columns"] = [
    {
      title: "时间",
      dataIndex: "created_at",
      key: "created_at",
      width: 170,
      render: (v: string) => dayjs(v).format("YYYY-MM-DD HH:mm:ss"),
    },
    {
      title: "操作人",
      dataIndex: "actor_username",
      key: "actor_username",
      width: 120,
      render: (v: string | null) => v ?? <span style={{ opacity: 0.5 }}>（已删除）</span>,
    },
    {
      title: "方法",
      dataIndex: "method",
      key: "method",
      width: 80,
      render: (m: string) => <Tag color={METHOD_COLOR[m] ?? "default"}>{m}</Tag>,
    },
    { title: "路径", dataIndex: "path", key: "path", ellipsis: true },
    {
      title: "状态",
      dataIndex: "status",
      key: "status",
      width: 80,
      render: (s: number) => <Tag color={statusColor(s)}>{s}</Tag>,
    },
    {
      title: "耗时",
      dataIndex: "latency_ms",
      key: "latency_ms",
      width: 90,
      render: (ms: number) => `${ms} ms`,
    },
    {
      title: "IP",
      dataIndex: "ip",
      key: "ip",
      width: 130,
      render: (v: string | null) => v ?? "-",
    },
  ];

  return (
    <div>
      <Space style={{ marginBottom: 16 }}>
        <Button icon={<ReloadOutlined />} onClick={() => listQuery.refetch()}>
          刷新
        </Button>
        <span style={{ opacity: 0.6, fontSize: 13 }}>
          仅记录显式开启审计的接口（业务配置变更 / 删除用户 / 改密）
        </span>
      </Space>
      <BatchTable<AuditEntry>
        rowKey="id"
        loading={listQuery.isPending}
        columns={columns}
        dataSource={listQuery.data?.list ?? []}
        pagination={{
          current: page,
          pageSize: size,
          total: listQuery.data?.total ?? 0,
          showSizeChanger: true,
          showTotal: (total) => `共 ${total} 条`,
          onChange: (p, s) => {
            setPage(p);
            setSize(s);
          },
        }}
      />
    </div>
  );
}
