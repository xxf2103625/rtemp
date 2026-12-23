import { useEffect, useState } from "react";
import { App, Avatar, Button, Space, Tag, Upload, Typography } from "antd";
import { BulbOutlined, KeyOutlined, ScissorOutlined } from "@ant-design/icons";
import { AvatarCropModal } from "../../src/components/AvatarCrop";
import Auth from "../../src/components/Auth";
import BatchTable, { type BatchAction } from "../../src/components/BatchTable";
import ChangePasswordModal from "../../src/components/ChangePasswordModal";
import Hint from "../../src/components/Hint";
import ThemeToggle from "../../src/components/ThemeToggle";
import { ROLE_RANK, allows, type RoleCode } from "../../src/auth/role";
import { useAuth } from "../../src/store/auth";
import { useAtLeast } from "../../src/hooks/useAtLeast";
import { Demo, Line, PreviewPage } from "./Kit";

/**
 * 业务组件：模板自带的几个封装，用的就是业务页那份代码（`web/src/components`），
 * 不是预览专用复刻——这里改坏了业务页一起坏。
 */

interface Row {
  id: number;
  name: string;
  status: 0 | 1;
}

const rows: Row[] = [
  { id: 1, name: "启用中的行", status: 1 },
  { id: 2, name: "停用中的行", status: 0 },
  { id: 3, name: "这条会失败", status: 1 },
];

const wait = (ms: number) => {
  const { promise, resolve } = Promise.withResolvers<void>();
  setTimeout(resolve, ms);
  return promise;
};

/** 业务组件预览 */
export default function Business() {
  const { message } = App.useApp();
  const [pwdOpen, setPwdOpen] = useState(false);
  const roles = useAuth((s) => s.user)?.roles ?? [];
  const wide = useAtLeast("lg");
  const medium = useAtLeast("md");
  const [vw, setVw] = useState(window.innerWidth);
  // 头像裁剪演示：cropFile 是刚选的原图，result 是裁完压缩出来的那张
  const [cropFile, setCropFile] = useState<File | null>(null);
  const [cropResult, setCropResult] = useState<{ url: string; from: number; to: number; type: string } | null>(
    null,
  );
  // Hint 内部那份判定没导出，这里同条件再问一次，好把当前设备的结论写在旁边
  const canHover = window.matchMedia("(hover: hover)").matches;

  useEffect(() => {
    const onResize = () => setVw(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const batchActions: BatchAction<Row>[] = [
    {
      key: "enable",
      label: "批量启用",
      // 选中的全是启用中的行时，这个动作没意义 → 按钮禁用
      enabled: (rs) => rs.some((r) => r.status !== 1),
      run: async () => {
        await wait(400);
        message.success("已启用（演示，不落库）");
      },
    },
    {
      key: "disable",
      label: "批量停用",
      confirm: (rs) => `确认停用选中的 ${rs.length} 条？`,
      run: async () => {
        await wait(400);
        message.success("已停用（演示，不落库）");
      },
    },
    {
      key: "boom",
      label: "故意失败",
      danger: true,
      run: async () => {
        await wait(300);
        message.error("演示：这批失败了，勾选保持不动");
        throw new Error("demo");
      },
    },
  ];

  return (
    <PreviewPage
      title="业务组件"
      desc="模板自带的封装：Auth 按钮级权限、BatchTable 批量能力、ChangePasswordModal 自助改密码、Hint / ThemeToggle，以及标题区与断点的约定。都是业务页在用的同一份代码，不是预览复刻。"
    >
      <Demo
        title="Auth 按钮级权限"
        used="pages/system/Users.tsx（状态开关、操作列、新建按钮）"
        note="满足 roles 里任一角色的层级就渲染整块，否则整块不渲染（不是置灰）。层级 super_admin > admin > viewer，判定在 auth/role.ts 的 allows()，与 Rust 侧 Role 手工同步。"
        id="dev-biz-auth"
      >
        <Space align="start" size={24} wrap>
          <Space direction="vertical">
            <Auth roles={["viewer"]}>
              <Button>viewer 及以上能看到我</Button>
            </Auth>
            <Auth roles={["admin"]}>
              <Button>admin 及以上能看到我</Button>
            </Auth>
            <Auth roles={["super_admin"]}>
              <Button danger>只有 super_admin 能看到我</Button>
            </Auth>
          </Space>
          <Space direction="vertical" size={6}>
            <Typography.Text type="secondary">
              当前账号（<code>useAuth().user.roles</code>）：
            </Typography.Text>
            <Space wrap>
              <Typography.Text code>{roles.join(" / ") || "(未登录)"}</Typography.Text>
              {(Object.keys(ROLE_RANK) as RoleCode[]).map((r) => (
                <Tag key={r} color={allows(roles, r) ? "success" : "default"}>
                  {r} → {allows(roles, r) ? "放行" : "拦截"}
                </Tag>
              ))}
            </Space>
            <Typography.Text type="secondary">
              换 viewer 账号登录，上面那颗「admin 及以上」就整块消失了——这就是按钮级权限的做法。
            </Typography.Text>
          </Space>
        </Space>
      </Demo>

      <Demo
        title="ChangePasswordModal 自助改密码"
        used="pages/Dashboard.tsx（默认口令提醒）、router/BasicLayout.tsx（顶栏菜单）"
        note="三个 Input.Password，规则不写死：从业务配置拿（usePolicy() → passwordRules()），后端改 min_len 前端不用动。提交走 PUT /auth/password，成功后强制重新登录——在预览里点会真的改当前账号的密码，别当场提交。"
        id="dev-biz-pwd"
      >
        <Button type="primary" icon={<KeyOutlined />} onClick={() => setPwdOpen(true)}>
          打开改密码弹窗
        </Button>
        <ChangePasswordModal open={pwdOpen} onClose={() => setPwdOpen(false)} />
      </Demo>

      <Demo
        title="BatchTable 批量能力（可选，不是全局默认）"
        used="pages/system/Users.tsx、pages/system/AuditLog.tsx"
        note="不传 batchActions 就是普通 Table，行为与不包这层完全一致。传了才多一列勾选和顶部动作条：enabled 决定按钮能否点，confirm 给了就先弹确认，run reject 视为失败且不清勾选（就地重试），数据一换（翻页、换搜索词）勾选清空。"
        id="dev-biz-batch"
      >
        <BatchTable<Row>
          size="small"
          rowKey="id"
          dataSource={rows}
          batchActions={batchActions}
          pagination={false}
          columns={[
            { title: "名称", dataIndex: "name" },
            {
              title: "状态",
              dataIndex: "status",
              width: 120,
              render: (v: Row["status"]) =>
                v === 1 ? <Tag color="success">启用</Tag> : <Tag>停用</Tag>,
            },
          ]}
        />
      </Demo>

      <Demo
        title="Hint 悬停提示 / ThemeToggle 主题开关"
        used="router/BasicLayout.tsx 顶栏、pages/Login.tsx"
        note="Hint 用 matchMedia(&quot;(hover: hover)&quot;) 判定设备：触屏上点完按钮没有 mouseleave，抽屉/弹窗一开焦点又被抢走连 blur 都收不到，Tooltip 会永远挂在屏幕上（窄屏「打开导航」那层提示就是这么挂住的），所以触屏直接渲染子元素，无障碍名靠 aria-label。"
        id="dev-biz-hint"
      >
        <Line>
          <Hint title="只有真鼠标设备才看得到我">
            <Button icon={<BulbOutlined />} aria-label="演示悬停提示" />
          </Hint>
          <ThemeToggle />
          <Typography.Text type="secondary">
            本机 hover 能力：{canHover ? "有鼠标，Tooltip 生效" : "触屏，Tooltip 不挂"}
          </Typography.Text>
        </Line>
      </Demo>

      <Demo
        title="AvatarCropModal（头像裁剪 + 压缩）"
        used="pages/Profile.tsx「选图上传」"
        note="react-easy-crop 只负责选区，输出是自己那 40 行 canvas：256×256、优先 WebP（不支持时 toBlob 会静默回 PNG，所以按 blob 的真实 type 再压一次 JPEG）。放在浏览器做是因为服务端只嗅探字节 + 落盘，没有图像解码器，而头像在界面上最大 64px——原图（手机随手就是 4000×3000）根本不上传。"
        id="dev-biz-avatar"
      >
        <Line>
          <Upload
            beforeUpload={(f) => {
              setCropResult(null);
              setCropFile(f);
              return false;
            }}
            showUploadList={false}
            accept="image/png,image/jpeg,image/webp,image/gif"
          >
            <Button icon={<ScissorOutlined />}>选图并裁剪</Button>
          </Upload>
          {cropResult && (
            <>
              <Avatar src={cropResult.url} size={64} shape="square" />
              <Typography.Text type="secondary">
                原图 {cropResult.from} KB → 上传这张 {cropResult.to} KB（{cropResult.type}）
              </Typography.Text>
            </>
          )}
          {!cropResult && (
            <Typography.Text type="secondary">选一张大图试试，能看到压缩前后的体积差。</Typography.Text>
          )}
        </Line>
      </Demo>

      <Demo
        title="PageHeader / HeaderBreadcrumb / useAtLeast 的约定"
        used="router/BasicLayout.tsx（全站）、router/meta.ts（唯一登记处）"
        note="大标题在内容区上方、面包屑在顶栏导航按钮右侧，两处都只查 router/meta.ts 的一行登记。本页没登记，所以你现在看到的顶栏没有面包屑、内容区没有大标题——那就是 crumbsFor() 返回 null 的样子。"
        id="dev-biz-layout"
      >
        <Space direction="vertical" size={10} style={{ width: "100%" }}>
          <Line>
            <Typography.Text type="secondary">
              实时读数：视口 {vw}px · <code>useAtLeast("lg")</code> = {String(wide)} ·{" "}
              <code>useAtLeast("md")</code> = {String(medium)}
            </Typography.Text>
            <Typography.Text type="secondary">
              把窗口拖过 992 / 768 两档：侧栏换成抽屉、顶栏昵称收起、面包屑消失。
            </Typography.Text>
          </Line>
          <Typography.Paragraph code style={{ whiteSpace: "pre", marginBottom: 0 }}>
            {`// 加一页业务页只要这一行，标题区 + 面包屑 + 侧栏文案同时生效
"/system/roles": { title: "角色管理", parent: "/system" },`}
          </Typography.Paragraph>
        </Space>
      </Demo>
        <AvatarCropModal
          file={cropFile}
          onCancel={() => setCropFile(null)}
          onCropped={(blob) => {
            setCropFile(null);
            if (cropResult) URL.revokeObjectURL(cropResult.url);
            setCropResult({
              url: URL.createObjectURL(blob),
              from: Math.max(1, Math.round((cropFile?.size ?? 0) / 1024)),
              to: Math.max(1, Math.round(blob.size / 1024)),
              type: blob.type,
            });
          }}
      />
    </PreviewPage>
  );
}
