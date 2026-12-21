import { useState } from "react";
import { App, Form, Input, Modal } from "antd";
import { useNavigate } from "react-router";
import { api } from "../api/http";
import { logout } from "../store/auth";

interface PwdForm {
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

  const onFinish = async ({ password }: PwdForm) => {
    setSubmitting(true);
    try {
      await api.put<null>("/auth/password", { password });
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
          name="password"
          label="新密码"
          rules={[
            { required: true, message: "请输入新密码" },
            { min: 6, max: 64, message: "6–64 位" },
          ]}
        >
          <Input.Password placeholder="6–64 位" autoComplete="new-password" />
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
