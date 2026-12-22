import { Button, Card, Form, Input, Typography } from "antd";
import { useNavigate, useSearchParams } from "react-router";
import { useSite, useSiteTitle } from "../api/biz";
import { login } from "../store/auth";
import ThemeToggle from "../components/ThemeToggle";

interface LoginForm {
  username: string;
  password: string;
}

export default function Login() {
  const [form] = Form.useForm<LoginForm>();
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const redirect = params.get("redirect");
  const { data: site } = useSite();
  useSiteTitle(site?.name, "rtemp 后台管理");

  const onFinish = async ({ username, password }: LoginForm) => {
    try {
      await login(username, password);
      navigate(redirect && redirect.startsWith("/") ? redirect : "/dashboard", {
        replace: true,
      });
    } catch {
      // 错误提示已由 http 拦截器弹出
    }
  };

  return (
    <div className="login-bg">
      <div style={{ position: "absolute", top: 20, right: 24 }}>
        <ThemeToggle />
      </div>

      <Card className="login-card" style={{ width: 380 }} variant="borderless">
        <div style={{ textAlign: "center", marginBottom: 28 }}>
          <span className="app-logo-mark" style={{ width: 44, height: 44, fontSize: 22, borderRadius: 12 }}>
            {(site?.short_name ?? "R").slice(0, 1).toUpperCase()}
          </span>
          <Typography.Title level={3} style={{ margin: "12px 0 4px" }}>
            {site?.name ?? "rtemp 后台管理"}
          </Typography.Title>
          <Typography.Text type="secondary">Rust + React 后台管理模版</Typography.Text>
        </div>

        <Form<LoginForm> form={form} onFinish={onFinish} layout="vertical" size="large">
          <Form.Item
            name="username"
            label="用户名"
            rules={[{ required: true, message: "请输入用户名" }]}
          >
            <Input placeholder="用户名" autoComplete="username" />
          </Form.Item>
          <Form.Item
            name="password"
            label="密码"
            rules={[{ required: true, message: "请输入密码" }]}
          >
            <Input.Password placeholder="密码" autoComplete="current-password" />
          </Form.Item>
          <Form.Item style={{ marginBottom: 12 }}>
            <Button type="primary" htmlType="submit" block>
              登录
            </Button>
          </Form.Item>
        </Form>

        {/* 演示口令是公开的，生产构建不展示（USAGE.md §6 部署检查单） */}
        {import.meta.env.DEV && (
          <Typography.Paragraph
            type="secondary"
            style={{ textAlign: "center", fontSize: 12, marginBottom: 0 }}
          >
            演示账号：admin / admin123 · viewer / viewer123
          </Typography.Paragraph>
        )}
      </Card>

      <Typography.Text
        type="secondary"
        style={{ position: "absolute", bottom: 20, fontSize: 12 }}
      >
        © 2026 rtemp · axum + antd
      </Typography.Text>
    </div>
  );
}
