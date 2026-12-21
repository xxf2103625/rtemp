import { Button, Card, Form, Input } from "antd";
import { useNavigate, useSearchParams } from "react-router";
import { login } from "../store/auth";

interface LoginForm {
  username: string;
  password: string;
}

export default function Login() {
  const [form] = Form.useForm<LoginForm>();
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const redirect = params.get("redirect");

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
    <div
      style={{
        minHeight: "100vh",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        background: "#f0f2f5",
      }}
    >
      <Card title="rtemp 后台管理" style={{ width: 360 }}>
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
          <Form.Item>
            <Button type="primary" htmlType="submit" block>
              登录
            </Button>
          </Form.Item>
        </Form>
      </Card>
    </div>
  );
}
