import {
  App,
  Button,
  Checkbox,
  DatePicker,
  Flex,
  Form,
  Input,
  InputNumber,
  Radio,
  Rate,
  Segmented,
  Select,
  Slider,
  Space,
  Switch,
  TimePicker,
  Upload,
} from "antd";
import { InboxOutlined, LockOutlined, SearchOutlined, UserOutlined } from "@ant-design/icons";
import dayjs from "dayjs";
import { Demo, Line, PreviewPage } from "./Kit";

const roles = [
  { value: "viewer", label: "访客 viewer" },
  { value: "auditor", label: "审计员 auditor" },
  { value: "admin", label: "管理员 admin" },
  { value: "super_admin", label: "超级管理员 super_admin" },
];

const grouped = [
  {
    label: "系统管理",
    options: [
      { value: "user:read", label: "查看用户" },
      { value: "user:write", label: "编辑用户" },
    ],
  },
  {
    label: "配置",
    options: [
      { value: "config:read", label: "查看配置" },
      { value: "config:write", label: "修改配置" },
    ],
  },
];

interface Values {
  name: string;
  role: string;
  note?: string;
}

/** 数据录入：表单与各种输入控件 */
export default function DataEntry() {
  const { message } = App.useApp();

  return (
    <PreviewPage
      title="数据录入"
      desc="表单校验、输入框、选择器、开关、日期、上传。表单一律用 antd Form 的受控校验，不自己写 state。"
    >
      <Demo
        title="Form 表单 + 校验"
        used="components/ChangePasswordModal.tsx、pages/Login.tsx"
        note="密码强度规则从后端拿（api/biz.ts 的 usePolicy / passwordRules），前端只做即时反馈，真正的门槛在服务端。"
      >
        <Form
          layout="vertical"
          style={{ maxWidth: 420 }}
          initialValues={{ role: "viewer" }}
          onFinish={(v: Values) => message.success(`提交：${v.name} / ${v.role}`)}
          onFinishFailed={() => message.warning("有必填项没填")}
        >
          <Form.Item
            label="用户名"
            name="name"
            rules={[
              { required: true, message: "必填" },
              { min: 3, message: "至少 3 个字符" },
            ]}
            extra="对应后端 username，创建后不可改"
          >
            <Input prefix={<UserOutlined />} placeholder="字母数字下划线" allowClear />
          </Form.Item>
          <Form.Item label="角色" name="role" rules={[{ required: true, message: "选一个角色" }]}>
            <Select options={roles} />
          </Form.Item>
          <Form.Item label="备注" name="note">
            <Input.TextArea rows={2} maxLength={60} showCount placeholder="可留空" />
          </Form.Item>
          <Form.Item style={{ marginBottom: 0 }}>
            <Space>
              <Button type="primary" htmlType="submit">
                提交
              </Button>
              <Button htmlType="reset">重置</Button>
            </Space>
          </Form.Item>
        </Form>
      </Demo>

      <Demo title="Input 输入框" used="pages/system/Users.tsx 搜索框">
        <Flex vertical gap={12} style={{ maxWidth: 420 }}>
          <Input placeholder="基本" />
          <Input prefix={<SearchOutlined />} placeholder="带前缀图标" allowClear />
          <Input.Search placeholder="搜索" enterButton loading={false} onSearch={(v) => message.info(v || "空")} />
          <Input.Password prefix={<LockOutlined />} placeholder="密码" defaultValue="123456" />
          <Space.Compact style={{ width: "100%" }}>
            <Input defaultValue="https://" disabled style={{ width: 92 }} />
            <Input defaultValue="rtemp" />
            <Input defaultValue=".dev" disabled style={{ width: 70 }} />
          </Space.Compact>
          <Input status="error" defaultValue="校验失败" />
          <Input.TextArea rows={2} maxLength={100} showCount placeholder="计数文本域" />
          <Input disabled placeholder="禁用" />
        </Flex>
      </Demo>

      <Demo
        title="InputNumber 数字框"
        used="pages/system/BizConfig.tsx 审计保留天数"
        note="带 min/max 的数值配置都用它，配合 Form 的 type: 'number' 规则。"
      >
        <Line>
          <InputNumber min={1} max={3650} defaultValue={90} style={{ width: 110 }} />
          <span>天</span>
          <InputNumber<number>
            min={0}
            max={100}
            defaultValue={12}
            formatter={(v) => `${v}%`}
            parser={(v) => Number(v?.replace("%", "") ?? 0)}
            style={{ width: 110 }}
          />
          <InputNumber disabled defaultValue={7} style={{ width: 90 }} />
        </Line>
      </Demo>

      <Demo title="Select 选择器" used="pages/system/Users.tsx 角色、pages/system/AuditLog.tsx 过滤">
        <Flex vertical gap={12} style={{ maxWidth: 420 }}>
          <Select defaultValue="viewer" options={roles} style={{ width: "100%" }} />
          <Select
            mode="multiple"
            placeholder="多选（分组 + 搜索）"
            options={grouped}
            showSearch
            maxTagCount="responsive"
            style={{ width: "100%" }}
          />
          <Select placeholder="加载中" loading style={{ width: "100%" }} />
          <Select placeholder="空状态" options={[]} style={{ width: "100%" }} />
        </Flex>
      </Demo>

      <Demo title="Radio / Checkbox / Switch">
        <Line>
          <Radio.Group defaultValue="a">
            <Radio value="a">甲</Radio>
            <Radio value="b">乙</Radio>
          </Radio.Group>
          <Radio.Group defaultValue="on" optionType="button" buttonStyle="solid" options={[{ label: "开", value: "on" }, { label: "关", value: "off" }]} />
          <Checkbox defaultChecked>复选框</Checkbox>
          <Checkbox.Group
            defaultValue={["user:read"]}
            options={[
              { label: "查看用户", value: "user:read" },
              { label: "编辑用户", value: "user:write", disabled: true },
            ]}
          />
          <Switch defaultChecked checkedChildren="启用" unCheckedChildren="停用" />
          <Switch loading />
        </Line>
      </Demo>

      <Demo title="Slider / Rate / Segmented">
        <Flex vertical gap={12} style={{ maxWidth: 420 }}>
          <Slider defaultValue={40} marks={{ 0: "0", 50: "50", 100: "100" }} />
          <Rate defaultValue={3} allowHalf />
          <Segmented options={[{ label: "列表", value: "list" }, { label: "卡片", value: "card" }]} />
        </Flex>
      </Demo>

      <Demo
        title="DatePicker / TimePicker"
        used="pages/system/AuditLog.tsx 时间范围过滤"
        note="全局 locale 已在 main.tsx 设成 zh_CN，面板是中文的。"
      >
        <Line>
          <DatePicker defaultValue={dayjs()} />
          <DatePicker.RangePicker defaultValue={[dayjs().subtract(7, "day"), dayjs()]} />
          <TimePicker defaultValue={dayjs("09:30", "HH:mm")} format="HH:mm" />
        </Line>
      </Demo>

      <Demo
        title="Upload 上传"
        used="pages/Profile.tsx 头像"
        note="这里 beforeUpload 直接返回 false，不发请求；真实流程是 POST /api/uploads 拿同源 url 再写进 avatar。"
      >
        <Upload
          listType="picture-card"
          maxCount={3}
          accept="image/*"
          beforeUpload={() => false}
          defaultFileList={[{ uid: "1", name: "a01.svg", status: "done", url: "/avatars/a01.svg" }]}
        >
          <div>
            <InboxOutlined />
            <div style={{ marginTop: 4 }}>选择</div>
          </div>
        </Upload>
      </Demo>

    </PreviewPage>
  );
}
