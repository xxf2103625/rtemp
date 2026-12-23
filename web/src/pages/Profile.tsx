import { useEffect, useState } from "react";
import { App, Avatar, Button, Card, Form, Input, Space, Tag, Upload } from "antd";
import { UploadOutlined, UserOutlined } from "@ant-design/icons";
import { useQuery } from "@tanstack/react-query";
import { usePolicy } from "../api/biz";
import { api } from "../api/http";
import type { RoleItem, UploadResult, UserMe } from "../api/types";
import { AvatarCropModal } from "../components/AvatarCrop";
import { QueryError } from "../components/QueryState";
import { useAuth } from "../store/auth";

interface ProfileForm {
  nickname: string;
}

/** 个人中心：本人自助改昵称与头像（不碰角色/状态，见 docs/API.md PUT /auth/profile） */
export default function Profile() {
  const { message } = App.useApp();
  const user = useAuth((s) => s.user);
  const setUser = useAuth((s) => s.setUser);
  const policyQuery = usePolicy();
  const policy = policyQuery.data;
  const avatars = policy?.avatars ?? [];
  const rolesQuery = useQuery({
    queryKey: ["roles"],
    queryFn: () => api.get<RoleItem[]>("/roles"),
    staleTime: Infinity,
  });

  const [form] = Form.useForm<ProfileForm>();
  const [avatar, setAvatar] = useState<string | null>(user?.avatar ?? null);
  const [saving, setSaving] = useState(false);
  const [uploading, setUploading] = useState(false);
  // 刚选中、还没裁的原图。裁完就丢，服务端从来见不到它
  const [cropFile, setCropFile] = useState<File | null>(null);

  /** 上传只改本地待保存的 avatar；点保存才写库（失败原因由 http 拦截器弹过） */
  const doUpload = async (blob: Blob) => {
    setUploading(true);
    try {
      // 文件名按真实编码给：服务端只认字节、扩展名自己生成，但给对了排查时不迷惑
      const ext = blob.type === "image/jpeg" ? "jpg" : "webp";
      const r = await api.upload<UploadResult>(
        "/uploads",
        new File([blob], `avatar.${ext}`, { type: blob.type }),
      );
      setAvatar(r.url);
      message.success("已上传，点保存后生效");
    } catch {
      /* 已提示 */
    } finally {
      setUploading(false);
    }
  };

  // 会话用户变化（如首次进入）时回填
  useEffect(() => {
    if (user) {
      form.setFieldsValue({ nickname: user.nickname });
      setAvatar(user.avatar);
    }
  }, [user, form]);

  const onFinish = async ({ nickname }: ProfileForm) => {
    setSaving(true);
    try {
      // 后端返回最新 UserMe，直接刷新会话，header 即时更新
      const updated = await api.put<UserMe>("/auth/profile", { nickname, avatar });
      setUser(updated);
      message.success("已保存");
    } finally {
      setSaving(false);
    }
  };

  return (
    <Card title="个人中心" style={{ maxWidth: 680 }}>
      <Form form={form} layout="vertical" onFinish={onFinish}>
        <Form.Item label="当前头像">
          <Avatar size={64} src={avatar} icon={<UserOutlined />} />
        </Form.Item>
        <Form.Item
          label="选择头像"
          extra={`从内置头像集选，或上传自己的图片（PNG / JPEG / WebP / GIF，单张 ≤ ${policy?.upload.max_mb ?? 2} MB）。选完会先让你裁成正方形，传上去的是 256×256 压缩图，原图不上传`}
        >
          <Space wrap size={12} align="start">
            <Upload
              beforeUpload={(f) => {
                setCropFile(f);
                return false; // 阻止 antd 自己发请求：先裁剪，再走统一的 api 封装
              }}
              showUploadList={false}
              accept="image/png,image/jpeg,image/webp,image/gif"
            >
              <Button icon={<UploadOutlined />} loading={uploading}>
                选图上传
              </Button>
            </Upload>
            <Button type="link" onClick={() => setAvatar(null)} disabled={!avatar}>
              清除
            </Button>
            {avatars.map((a) => {
              const selected = avatar === a;
              return (
                <div
                  key={a}
                  role="button"
                  tabIndex={0}
                  onClick={() => setAvatar(a)}
                  onKeyDown={(e) => e.key === "Enter" && setAvatar(a)}
                  style={{
                    cursor: "pointer",
                    borderRadius: "50%",
                    padding: 2,
                    // 走 antd 的 CSS 变量，暗色下描边才不会是看不见的黑色
                    boxShadow: selected
                      ? "0 0 0 2px var(--ant-color-primary)"
                      : "0 0 0 1px var(--ant-color-border-secondary)",
                  }}
                >
                  <Avatar src={a} size={48} />
                </div>
              );
            })}
          </Space>
          {/* 策略挂了头像集是空的、大小上限退回默认值：不说就是"这里怎么什么都没有" */}
          {policyQuery.isError && (
            <QueryError
              query={policyQuery}
              type="warning"
              title="站点策略加载失败"
              impact="内置头像集为空，上传大小上限按默认值显示。"
              style={{ marginTop: 8 }}
            />
          )}
        </Form.Item>
        <Form.Item label="用户名" extra="创建后不可修改">
          <Input value={user?.username} disabled style={{ maxWidth: 240 }} />
        </Form.Item>
        <Form.Item label="角色">
          <Space size={4} wrap>
            {user?.roles.map((r) => (
              <Tag key={r}>{rolesQuery.data?.find((x) => x.code === r)?.name ?? r}</Tag>
            ))}
          </Space>
          {rolesQuery.isError && (
            <QueryError
              query={rolesQuery}
              type="warning"
              title="角色字典加载失败"
              impact="上面的角色名暂时按内部代码显示。"
              style={{ marginTop: 8 }}
            />
          )}
        </Form.Item>
        <Form.Item
          name="nickname"
          label="昵称"
          rules={[
            { required: true, message: "请输入昵称" },
            { max: 32, message: "至多 32 位" },
          ]}
        >
          <Input placeholder="1-32 位" style={{ maxWidth: 240 }} />
        </Form.Item>
        <Form.Item>
          <Button type="primary" htmlType="submit" loading={saving}>
            保存
          </Button>
        </Form.Item>
      </Form>
      <AvatarCropModal
        file={cropFile}
        onCancel={() => setCropFile(null)}
        onCropped={(blob) => {
          setCropFile(null);
          void doUpload(blob);
        }}
      />
    </Card>
  );
}
