import { useEffect } from "react";
import {
  Alert,
  App,
  Button,
  Card,
  Form,
  Input,
  InputNumber,
  Skeleton,
  Typography,
} from "antd";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../../api/http";
import QueryState from "../../components/QueryState";
import type { BizConfig } from "../../api/types";

/**
 * 业务配置（admin+）：唯一事实源是后端 biz_config 表（docs/DB.md §4）。
 * 保存 = 全量替换 → 服务端校验 → 落库 → 即时生效，重启不丢。
 */
export default function BizConfigPage() {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const [form] = Form.useForm<BizConfig>();

  const configQuery = useQuery({
    queryKey: ["biz-config"],
    queryFn: () => api.get<BizConfig>("/biz-config"),
  });

  useEffect(() => {
    if (configQuery.data) {
      form.setFieldsValue(configQuery.data);
    }
  }, [configQuery.data, form]);

  const saveMutation = useMutation({
    mutationFn: (values: BizConfig) => api.put<BizConfig>("/biz-config", values),
    onSuccess: (cfg) => {
      queryClient.setQueryData(["biz-config"], cfg);
      form.setFieldsValue(cfg);
      message.success("已保存，即时生效");
    },
  });

  // 之前是 `isError || !loaded → return null`：接口一挂这里就永久空白，连重试的入口都没有
  return (
    <QueryState query={configQuery} loading={<Skeleton active paragraph={{ rows: 6 }} />}>
      <Card title="业务配置" style={{ maxWidth: 640 }}>
        <Alert
          type="info"
          showIcon
          style={{ marginBottom: 24 }}
          title="保存后立即生效且重启不丢；所有用户与页面共用这份配置。"
        />
        <Form
          form={form}
          layout="vertical"
          onFinish={(values) => saveMutation.mutate(values)}
        >
          <Typography.Title level={5}>站点</Typography.Title>
          <Form.Item
            name={["site", "name"]}
            label="站点名称"
            rules={[
              { required: true, whitespace: true, message: "请输入站点名称" },
              { max: 64, message: "站点名称至多 64 位" },
            ]}
          >
            <Input placeholder="显示在页面标题与登录页" />
          </Form.Item>
          <Form.Item
            name={["site", "short_name"]}
            label="站点简称"
            rules={[
              { required: true, whitespace: true, message: "请输入站点简称" },
              { max: 32, message: "站点简称至多 32 位" },
            ]}
          >
            <Input placeholder="侧边栏等窄空间使用" />
          </Form.Item>

          <Typography.Title level={5}>分页</Typography.Title>
          <Form.Item
            name={["pagination", "default_size"]}
            label="默认每页条数"
            rules={[{ required: true, message: "必填" }]}
          >
            <InputNumber min={1} max={10000} style={{ width: 200 }} />
          </Form.Item>
          <Form.Item
            name={["pagination", "max_size"]}
            label="每页条数上限"
            dependencies={[["pagination", "default_size"]]}
            rules={[
              { required: true, message: "必填" },
              ({ getFieldValue }) => ({
                validator(_, value) {
                  const def = getFieldValue(["pagination", "default_size"]);
                  return value != null && def != null && value < def
                    ? Promise.reject(new Error("上限不能小于默认值"))
                    : Promise.resolve();
                },
              }),
            ]}
          >
            <InputNumber min={1} max={10000} style={{ width: 200 }} />
          </Form.Item>

          <Typography.Title level={5}>密码策略</Typography.Title>
          <Form.Item
            name={["password", "min_len"]}
            label="最短长度（按字符计，中文=1）"
            dependencies={[["password", "max_len"]]}
            rules={[
              { required: true, message: "必填" },
              ({ getFieldValue }) => ({
                validator(_, value) {
                  const max = getFieldValue(["password", "max_len"]);
                  return value != null && max != null && value > max
                    ? Promise.reject(new Error("最短不能大于最长"))
                    : Promise.resolve();
                },
              }),
            ]}
          >
            <InputNumber min={1} max={128} style={{ width: 200 }} />
          </Form.Item>
          <Form.Item
            name={["password", "max_len"]}
            label="最长长度"
            rules={[{ required: true, message: "必填" }]}
          >
            <InputNumber min={1} max={128} style={{ width: 200 }} />
          </Form.Item>

          <Typography.Title level={5}>审计日志</Typography.Title>
          <Form.Item
            name={["audit", "retention_days"]}
            label="保留天数"
            extra="超过天数的审计记录由后台任务自动删除（每小时一批）。0 = 永久保留，不自动删。"
            rules={[{ required: true, message: "必填" }]}
          >
            <InputNumber min={0} max={3650} style={{ width: 200 }} addonAfter="天" />
          </Form.Item>

          <Button type="primary" htmlType="submit" loading={saveMutation.isPending}>
            保存
          </Button>
        </Form>
      </Card>
    </QueryState>
  );
}
