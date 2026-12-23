import { useState, type KeyboardEvent } from "react";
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
  // 登录中：Enter 与点按钮走的是同一条提交路径（原生表单提交），不锁住就会连发多次请求
  const [submitting, setSubmitting] = useState(false);
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const redirect = params.get("redirect");
  const { data: site } = useSite();
  useSiteTitle(site?.name, "rtemp 后台管理");

  /**
   * 两个输入框自己把 Enter 变成提交，不指望浏览器的隐式提交：真实浏览器里那一套并不可靠
   * （密码管理插件、自动填充弹层会把 Enter 吃掉，Chrome 还可能把它当成"选择这条已存密码"），
   * 表现就是输完密码按 Enter 没反应。`preventDefault` 掉原生那条路径，同一次按键只提交一次。
   */
  const submitOnEnter = (e: KeyboardEvent<HTMLInputElement>) => {
    // 输入法还在候选状态时 Enter 是"上屏"，不是提交
    if (e.key !== "Enter" || e.nativeEvent.isComposing || submitting) return;
    e.preventDefault();
    form.submit();
  };

  const onFinish = async ({ username, password }: LoginForm) => {
    setSubmitting(true);
    try {
      await login(username, password);
      navigate(redirect && redirect.startsWith("/") ? redirect : "/dashboard", {
        replace: true,
      });
    } catch {
      // 错误提示已由 http 拦截器弹出
    } finally {
      setSubmitting(false);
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
            <Input
              placeholder="用户名"
              autoComplete="username"
              onKeyDown={submitOnEnter}
            />
          </Form.Item>
          <Form.Item
            name="password"
            label="密码"
            rules={[{ required: true, message: "请输入密码" }]}
          >
            <Input.Password
              placeholder="密码"
              autoComplete="current-password"
              onKeyDown={submitOnEnter}
            />
          </Form.Item>
          <Form.Item style={{ marginBottom: 12 }}>
            <Button type="primary" htmlType="submit" block loading={submitting}>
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
