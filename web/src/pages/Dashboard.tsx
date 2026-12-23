import { Suspense, lazy, useState } from "react";
import { Button, Card, Col, Row, Skeleton, Space, Statistic, Tag, Alert, Typography } from "antd";
import { TeamOutlined, UserAddOutlined } from "@ant-design/icons";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import dayjs from "dayjs";
import { api } from "../api/http";
import type { DashboardSummary, DashboardTrend, RoleItem } from "../api/types";
import { allows } from "../auth/role";
import ChangePasswordModal from "../components/ChangePasswordModal";
import { QueryError } from "../components/QueryState";
import { useAuth } from "../store/auth";

// 图表单独成 chunk：@ant-design/charts + G2 不小，异步加载才不拖慢首屏
const TrendChart = lazy(() => import("../components/TrendChart"));

/** 趋势窗口（天）；后端上限 30 */
const TREND_DAYS = 14;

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

  const summaryQuery = useQuery({
    queryKey: ["dashboard", "summary"],
    queryFn: () => api.get<DashboardSummary>("/dashboard/summary"),
  });
  const { data, isPending, isError } = summaryQuery;

  const { data: roleDict } = useQuery({
    queryKey: ["roles"],
    queryFn: () => api.get<RoleItem[]>("/roles"),
  });

  const { data: trend, isPending: trendPending } = useQuery({
    queryKey: ["dashboard", "trend", TREND_DAYS],
    queryFn: () => api.get<DashboardTrend>(`/dashboard/trend?days=${TREND_DAYS}`),
  });

  // 概览是整页的主数据，挂了就整页换成错误态（口径见 components/QueryState）
  if (isError) return <QueryError query={summaryQuery} />;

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

      <Card
        title={`近 ${TREND_DAYS} 天`}
        extra={
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            按服务器时区分日
          </Typography.Text>
        }
        variant="borderless"
      >
        {trendPending || !trend ? (
          <Skeleton active paragraph={{ rows: 4 }} />
        ) : (
          <Suspense fallback={<Skeleton active paragraph={{ rows: 4 }} />}>
            <TrendChart points={trend.days} />
          </Suspense>
        )}
      </Card>

      <ChangePasswordModal open={pwdOpen} onClose={() => setPwdOpen(false)} />
    </Space>
  );
}
