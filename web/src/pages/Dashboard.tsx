import { useState } from "react";
import { Button, Card, Col, Row, Space, Statistic, Tag, Alert, Typography } from "antd";
import { TeamOutlined, UserAddOutlined } from "@ant-design/icons";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import dayjs from "dayjs";
import { api } from "../api/http";
import type { DashboardSummary, RoleItem } from "../api/types";
import { allows } from "../auth/role";
import ChangePasswordModal from "../components/ChangePasswordModal";
import { useAuth } from "../store/auth";

function greeting(): string {
  const h = dayjs().hour();
  if (h < 6) return "夜深了";
  if (h < 12) return "早上好";
  if (h < 18) return "下午好";
  return "晚上好";
}

export default function Dashboard() {
  const navigate = useNavigate();
  const user = useAuth((s) => s.user);
  const canAdmin = allows(user?.roles ?? [], "admin");
  const [pwdOpen, setPwdOpen] = useState(false);

  const { data, isPending, isError, error } = useQuery({
    queryKey: ["dashboard", "summary"],
    queryFn: () => api.get<DashboardSummary>("/dashboard/summary"),
  });

  const { data: roleDict } = useQuery({
    queryKey: ["roles"],
    queryFn: () => api.get<RoleItem[]>("/roles"),
  });

  if (isError) {
    return <Alert type="error" showIcon title="加载失败" description={(error as Error).message} />;
  }

  return (
    <Space direction="vertical" size={16} style={{ width: "100%" }}>
      {data?.default_password_in_use && (
        <Alert
          type="warning"
          showIcon
          title="这个账号还在用出厂默认口令"
          description="部署检查单要求上线前改掉种子账号密码；只要没改，任何知道模版默认口令的人都能登进来。"
          action={
            <Button type="primary" size="small" danger onClick={() => setPwdOpen(true)}>
              立即修改
            </Button>
          }
        />
      )}
      <Card variant="borderless">
        <Typography.Title level={4} style={{ margin: 0 }}>
          {greeting()}，{user?.nickname || user?.username}
        </Typography.Title>
        <Space style={{ marginTop: 8 }} size={8}>
          <Typography.Text type="secondary">
            {dayjs().format("YYYY年M月D日 dddd")}
          </Typography.Text>
          {(user?.roles ?? []).map((r) => (
            <Tag key={r} color={r === "super_admin" ? "red" : r === "admin" ? "blue" : "default"}>
              {roleDict?.find((d) => d.code === r)?.name ?? r}
            </Tag>
          ))}
        </Space>
      </Card>

      <Row gutter={16}>
        <Col xs={24} md={8}>
          <Card variant="borderless" loading={isPending}>
            <Statistic
              title="用户总数"
              value={data?.user_total ?? 0}
              prefix={
                <span
                  className="stat-icon stat-icon-primary"
                  style={{ marginRight: 12, verticalAlign: "middle" }}
                >
                  <TeamOutlined />
                </span>
              }
            />
          </Card>
        </Col>
        <Col xs={24} md={16}>
          <Card title="快速入口" variant="borderless">
            {canAdmin ? (
              <Button icon={<UserAddOutlined />} onClick={() => navigate("/system/users")}>
                用户管理
              </Button>
            ) : (
              <Typography.Text type="secondary">当前角色为只读访客</Typography.Text>
            )}
          </Card>
        </Col>
      </Row>
      <ChangePasswordModal open={pwdOpen} onClose={() => setPwdOpen(false)} />
    </Space>
  );
}
