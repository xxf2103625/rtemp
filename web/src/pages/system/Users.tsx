import { useEffect, useState } from "react";
import {
  App,
  Avatar,
  Button,
  Form,
  Input,
  Modal,
  Popconfirm,
  Select,
  Space,
  Switch,
  Tag,
  Typography,
  type TableProps,
} from "antd";
import { PlusOutlined, SearchOutlined, UserOutlined } from "@ant-design/icons";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import dayjs from "dayjs";
import { passwordRules, usePolicy } from "../../api/biz";
import { api } from "../../api/http";
import type { PageData, RoleCode, RoleItem, UserRow } from "../../api/types";
import { allows } from "../../auth/role";
import Auth from "../../components/Auth";
import BatchTable, { type BatchAction } from "../../components/BatchTable";
import { QueryError } from "../../components/QueryState";
import { useAuth } from "../../store/auth";

interface UserFormValues {
  username: string;
  nickname: string;
  password?: string;
  /**
   * 表单层是**单选**：一个用户当前只给一种角色。接口与存储仍是 `RoleCode[]`
   * （框架支持一人多角色，见 docs/AUTH.md），提交时在这里包成单元素数组。
   */
  role: RoleCode;
  status: 0 | 1;
}

const ROLE_COLOR: Record<RoleCode, string> = {
  super_admin: "red",
  admin: "blue",
  viewer: "default",
};

export default function Users() {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const me = useAuth((s) => s.user);
  const isSuper = allows(me?.roles ?? [], "super_admin");

  const { data: policy } = usePolicy();
  const pwdRules = passwordRules(policy);
  const pwdHint = `${policy?.password.min_len ?? 6}–${policy?.password.max_len ?? 64} 位`;

  const [page, setPage] = useState(1);
  const [size, setSize] = useState(policy?.pagination.default_size ?? 20);
  const [sizeTouched, setSizeTouched] = useState(false);
  const [keywordInput, setKeywordInput] = useState("");
  const [keyword, setKeyword] = useState("");

  // 业务配置的分页默认值到位后同步一次；用户手动改过 pageSize 则不再覆盖
  useEffect(() => {
    if (policy && !sizeTouched) setSize(policy.pagination.default_size);
  }, [policy, sizeTouched]);

  // 编辑弹窗：editing 为 null 表示新建
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<UserRow | null>(null);
  const [form] = Form.useForm<UserFormValues>();

  // 重置密码弹窗
  const [resetTarget, setResetTarget] = useState<UserRow | null>(null);
  const [resetForm] = Form.useForm<{ password: string }>();

  const listQuery = useQuery({
    queryKey: ["users", page, size, keyword],
    queryFn: () =>
      api.get<PageData<UserRow>>("/users", {
        params: { page, size, ...(keyword ? { keyword } : {}) },
      }),
  });

  const rolesQuery = useQuery({
    queryKey: ["roles"],
    queryFn: () => api.get<RoleItem[]>("/roles"),
  });

  // 非 super_admin 隐藏 super_admin 选项（与后端约束镜像）
  const roleOptions = (rolesQuery.data ?? [])
    .filter((r) => isSuper || r.code !== "super_admin")
    .map((r) => ({ value: r.code, label: r.name }));
  const roleName = (code: RoleCode) =>
    (rolesQuery.data ?? []).find((r) => r.code === code)?.name ?? code;

  const refresh = () => queryClient.invalidateQueries({ queryKey: ["users"] });

  const saveMutation = useMutation({
    mutationFn: (values: UserFormValues) =>
      editing
        ? api.put<null>(`/users/${editing.id}`, {
            nickname: values.nickname,
            roles: [values.role],
            status: values.status,
          })
        : api.post<null>("/users", {
            username: values.username,
            nickname: values.nickname,
            password: values.password,
            roles: [values.role],
            status: values.status,
          }),
    onSuccess: () => {
      message.success(editing ? "更新成功" : "创建成功");
      setModalOpen(false);
      refresh();
    },
  });

  const resetMutation = useMutation({
    mutationFn: ({ id, password }: { id: string; password: string }) =>
      api.put<null>(`/users/${id}/password`, { password }),
    onSuccess: () => {
      message.success("密码已重置");
      setResetTarget(null);
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => api.delete<null>(`/users/${id}`),
    onSuccess: () => {
      message.success("已删除");
      refresh();
    },
  });

  /**
   * 批量执行：逐条走既有单条接口（权限判定、审计、"不能删除当前账号"这些规则
   * 全部原样生效，不必再加一套批量端点），汇总失败数。
   */
  const bulk = async (rows: UserRow[], one: (row: UserRow) => Promise<unknown>, what: string) => {
    // 空集不可能是"成功 0 个"：确认弹层停留期间勾选被清空（数据刷新）就会走到这里，
    // 直接报出来，别让一次 no-op 冒充成功
    if (!rows.length) {
      message.info("勾选已清空，请重新选择");
      return;
    }
    // silent：逐条失败不各弹一条提示（最多 100 条会铺满屏），失败只汇总一次
    const results = await Promise.allSettled(rows.map(one));
    const failed = results.filter((r) => r.status === "rejected").length;
    if (failed) {
      message.warning(`${what}成功 ${rows.length - failed} 个，失败 ${failed} 个`);
    } else {
      message.success(`已${what} ${rows.length} 个用户`);
    }
    refresh();
    if (failed) throw new Error("partial failure"); // 让 BatchTable 保留勾选
  };

  // 批量能力是显式挂上来的：不传 batchActions 就没有勾选列（见 components/BatchTable）
  const batchActions: BatchAction<UserRow>[] = [
    {
      key: "enable",
      label: "批量启用",
      enabled: (rows) => rows.some((r) => r.status !== 1),
      run: (rows) =>
        bulk(
          rows,
          (r) =>
            api.put<null>(
              `/users/${r.id}`,
              { nickname: r.nickname, roles: r.roles, status: 1 },
              { silent: true },
            ),
          "启用",
        ),
    },
    {
      key: "disable",
      label: "批量停用",
      enabled: (rows) => rows.some((r) => r.status === 1),
      run: (rows) =>
        bulk(
          rows,
          (r) =>
            api.put<null>(
              `/users/${r.id}`,
              { nickname: r.nickname, roles: r.roles, status: 0 },
              { silent: true },
            ),
          "停用",
        ),
    },
    {
      key: "delete",
      label: "批量删除",
      danger: true,
      confirm: (rows) => `删除选中的 ${rows.length} 个用户？不可恢复`,
      // 后端拒绝删除当前账号，这里就地禁用而不是让它失败一条
      enabled: (rows) => !rows.some((r) => r.id === me?.id),
      run: (rows) => bulk(rows, (r) => api.delete<null>(`/users/${r.id}`, { silent: true }), "删除"),
    },
  ];

  const statusMutation = useMutation({
    mutationFn: (row: UserRow) =>
      api.put<null>(`/users/${row.id}`, {
        nickname: row.nickname,
        roles: row.roles,
        status: row.status === 1 ? 0 : 1,
      }),
    onSuccess: () => {
      message.success("状态已更新");
      refresh();
    },
  });

  useEffect(() => {
    if (modalOpen) {
      form.resetFields();
      if (editing) {
        form.setFieldsValue({
          username: editing.username,
          nickname: editing.nickname,
          // 多角色用户（只能从 API 来）取第一个回填，弹层里会提示保存后收敛成一个
          role: editing.roles[0],
          status: editing.status,
        });
      } else {
        form.setFieldsValue({ status: 1, role: "viewer" });
      }
    }
  }, [modalOpen, editing, form]);

  const openCreate = () => {
    setEditing(null);
    setModalOpen(true);
  };
  const openEdit = (row: UserRow) => {
    setEditing(row);
    setModalOpen(true);
  };

  const columns: TableProps<UserRow>["columns"] = [
    {
      title: "",
      dataIndex: "avatar",
      key: "avatar",
      width: 48,
      render: (a: string | null) => <Avatar src={a} icon={<UserOutlined />} />,
    },
    { title: "用户名", dataIndex: "username", key: "username" },
    { title: "昵称", dataIndex: "nickname", key: "nickname" },
    {
      title: "角色",
      dataIndex: "roles",
      key: "roles",
      render: (roles: RoleCode[]) => (
        <Space size={4} wrap>
          {roles.map((r) => (
            <Tag key={r} color={ROLE_COLOR[r]}>
              {roleName(r)}
            </Tag>
          ))}
        </Space>
      ),
    },
    {
      title: "状态",
      dataIndex: "status",
      key: "status",
      render: (_, row) => (
        <Auth roles={["admin"]}>
          <Switch
            checked={row.status === 1}
            checkedChildren="启用"
            unCheckedChildren="停用"
            loading={statusMutation.isPending && statusMutation.variables?.id === row.id}
            onChange={() => statusMutation.mutate(row)}
          />
        </Auth>
      ),
    },
    {
      title: "创建时间",
      dataIndex: "created_at",
      key: "created_at",
      render: (v: string) => dayjs(v).format("YYYY-MM-DD HH:mm:ss"),
    },
    {
      title: "操作",
      key: "actions",
      render: (_, row) => (
        <Auth roles={["admin"]}>
          <Space size="small">
            <Button type="link" size="small" onClick={() => openEdit(row)}>
              编辑
            </Button>
            <Button type="link" size="small" onClick={() => setResetTarget(row)}>
              重置密码
            </Button>
            <Popconfirm
              title="删除用户"
              description={`确定删除用户「${row.username}」吗？`}
              okText="删除"
              cancelText="取消"
              onConfirm={() => deleteMutation.mutate(row.id)}
            >
              <Button type="link" size="small" danger>
                删除
              </Button>
            </Popconfirm>
          </Space>
        </Auth>
      ),
    },
  ];

  return (
    <div>
      <Space style={{ marginBottom: 16 }} wrap>
        <Input
          placeholder="搜索用户名/昵称"
          allowClear
          style={{ width: 240 }}
          value={keywordInput}
          onChange={(e) => setKeywordInput(e.target.value)}
          onPressEnter={() => {
            setPage(1);
            setKeyword(keywordInput.trim());
          }}
          suffix={
            <SearchOutlined
              style={{ cursor: "pointer" }}
              onClick={() => {
                setPage(1);
                setKeyword(keywordInput.trim());
              }}
            />
          }
        />
        <Auth roles={["admin"]}>
          <Button type="primary" icon={<PlusOutlined />} onClick={openCreate}>
            新建用户
          </Button>
        </Auth>
      </Space>
      {/* 列表挂了时表格只剩"暂无数据"，看不出是筛空了还是接口没通，得说清楚并给重试 */}
      {listQuery.isError && <QueryError query={listQuery} style={{ marginBottom: 16 }} />}
      <BatchTable<UserRow>
        rowKey="id"
        batchActions={batchActions}
        loading={listQuery.isPending}
        columns={columns}
        dataSource={listQuery.data?.list ?? []}
        pagination={{
          current: page,
          pageSize: size,
          total: listQuery.data?.total ?? 0,
          showSizeChanger: true,
          showTotal: (total) => `共 ${total} 条`,
          onChange: (p, s) => {
            setPage(p);
            setSize(s);
            setSizeTouched(true);
          },
        }}
      />

      <Modal
        title={editing ? `编辑用户：${editing.username}` : "新建用户"}
        open={modalOpen}
        onCancel={() => setModalOpen(false)}
        onOk={() => form.submit()}
        confirmLoading={saveMutation.isPending}
        destroyOnHidden
      >
        <Form<UserFormValues> form={form} layout="vertical" onFinish={(v) => saveMutation.mutate(v)}>
          <Form.Item
            name="username"
            label="用户名"
            rules={
              editing
                ? []
                : [
                    { required: true, message: "请输入用户名" },
                    {
                      pattern: /^[a-zA-Z0-9_]{3,32}$/,
                      message: "3–32 位，仅字母、数字、下划线",
                    },
                  ]
            }
            extra={editing ? "用户名创建后不可修改" : undefined}
          >
            <Input disabled={!!editing} placeholder="3–32 位字母/数字/下划线" />
          </Form.Item>
          {!editing && (
            <Form.Item
              name="password"
              label="密码"
              rules={[{ required: true, message: "请输入密码" }, pwdRules[1]]}
            >
              <Input.Password placeholder={pwdHint} autoComplete="new-password" />
            </Form.Item>
          )}
          <Form.Item
            name="nickname"
            label="昵称"
            rules={[
              { required: true, message: "请输入昵称" },
              { min: 1, max: 32, message: "1–32 位" },
            ]}
          >
            <Input placeholder="1–32 位" />
          </Form.Item>
          <Form.Item
            name="role"
            label="角色"
            rules={[{ required: true, message: "请选择角色" }]}
            extra={
              // 字典挂了下拉就是空的，不说明会被当成"这系统没有角色"
              rolesQuery.isError ? (
                <QueryError
                  query={rolesQuery}
                  type="warning"
                  title="角色字典加载失败"
                  impact="下面的选项可能是空的。"
                />
              ) : (
                editing &&
                editing.roles.length > 1 && (
                  // 单选是表单层的约定，不是数据层的：库里这个人确实有多个角色，
                  // 不说清楚就等于悄悄把其它角色摘了
                  <Typography.Text type="warning">
                    该用户当前有 {editing.roles.length} 个角色（
                    {editing.roles.map(roleName).join("、")}），这里只能选一个，保存后收敛为所选的那个。
                  </Typography.Text>
                )
              )
            }
          >
            <Select placeholder="选择角色" options={roleOptions} loading={rolesQuery.isPending} />
          </Form.Item>
          <Form.Item name="status" label="状态" rules={[{ required: true }]}>
            <Select
              options={[
                { value: 1, label: "启用" },
                { value: 0, label: "停用" },
              ]}
            />
          </Form.Item>
        </Form>
      </Modal>

      <Modal
        title={resetTarget ? `重置密码：${resetTarget.username}` : "重置密码"}
        open={!!resetTarget}
        onCancel={() => setResetTarget(null)}
        onOk={() => resetForm.submit()}
        confirmLoading={resetMutation.isPending}
        destroyOnHidden
      >
        <Form
          form={resetForm}
          layout="vertical"
          onFinish={({ password }) =>
            resetTarget && resetMutation.mutate({ id: resetTarget.id, password })
          }
        >
          <Form.Item
            name="password"
            label="新密码"
            rules={[{ required: true, message: "请输入新密码" }, pwdRules[1]]}
          >
            <Input.Password placeholder={pwdHint} autoComplete="new-password" />
          </Form.Item>
        </Form>
      </Modal>
    </div>
  );
}
