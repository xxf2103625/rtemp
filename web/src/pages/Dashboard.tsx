import { Card, Statistic, Alert } from "antd";
import { useQuery } from "@tanstack/react-query";
import { api } from "../api/http";
import type { DashboardSummary } from "../api/types";

export default function Dashboard() {
  const { data, isPending, isError, error } = useQuery({
    queryKey: ["dashboard", "summary"],
    queryFn: () => api.get<DashboardSummary>("/dashboard/summary"),
  });

  if (isError) {
    return <Alert type="error" showIcon title="加载失败" description={(error as Error).message} />;
  }

  return (
    <Card loading={isPending} title="数据概览">
      <Statistic title="用户总数" value={data?.user_total ?? 0} />
    </Card>
  );
}
