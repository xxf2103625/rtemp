import { useState } from "react";
import { App, Form, Input, Modal } from "antd";
import { useNavigate } from "react-router";
import { api } from "../api/http";
import { passwordRules, usePolicy } from "../api/biz";
import { logout } from "../store/auth";

interface PwdForm {
  old_password: string;
  password: string;
  confirm: string;
}

/** 本人修改密码：走 PUT /auth/password（id 取自 token），成功后强制重新登录 */
export default function ChangePasswordModal({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const { message } = App.useApp();
  const navigate = useNavigate();
  const [form] = Form.useForm<PwdForm>();
  const [submitting, setSubmitting] = useState(false);
  const { data: policy } = usePolicy();
  const rules = passwordRules(policy);
  const hint = `${policy?.password.min_len ?? 6}–${policy?.password.max_len ?? 64} 位`;

  const onFinish = async ({ old_password, password }: PwdForm) => {
    setSubmitting(true);
    try {
      await api.put<null>("/auth/password", { old_password, password });
      message.success("密码已修改，请使用新密码重新登录");
      onClose();
      await logout();
      navigate("/login", { replace: true });
    } catch {
      // 错误提示已由 http 拦截器弹出
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Modal
      title="修改密码"
      open={open}
      onCancel={() => {
        form.resetFields();
        onClose();
      }}
      onOk={() => form.submit()}
      confirmLoading={submitting}
      destroyOnHidden
    >
      <Form<PwdForm>
        form={form}
        layout="vertical"
        onFinish={(v) => {
          void onFinish(v);
        }}
      >
        <Form.Item
          name="old_password"
          label="旧密码"
          rules={[{ required: true, message: "请输入旧密码" }]}
        >
          <Input.Password placeholder="当前密码" autoComplete="current-password" />
        </Form.Item>
        <Form.Item
          name="password"
          label="新密码"
          rules={[{ required: true, message: "请输入新密码" }, rules[1]]}
        >
          <Input.Password placeholder={hint} autoComplete="new-password" />
        </Form.Item>
        <Form.Item
          name="confirm"
          label="确认新密码"
          dependencies={["password"]}
          rules={[
            { required: true, message: "请再次输入新密码" },
            ({ getFieldValue }) => ({
              validator: (_, value) =>
                !value || getFieldValue("password") === value
                  ? Promise.resolve()
                  : Promise.reject(new Error("两次输入不一致")),
            }),
          ]}
        >
          <Input.Password placeholder="再次输入" autoComplete="new-password" />
        </Form.Item>
      </Form>
    </Modal>
  );
}
