import { useState } from "react";
import {
  App,
  Alert,
  Button,
  Card,
  Drawer,
  Flex,
  Modal,
  Popconfirm,
  Result,
  Row,
  Col,
  Space,
  Spin,
  Watermark,
} from "antd";
import { ReloadOutlined } from "@ant-design/icons";
import { Demo, Line, PreviewPage } from "./Kit";

/** 反馈：提示、弹窗、抽屉、气泡确认、结果页、加载、水印 */
export default function Feedback() {
  const { message, notification, modal } = App.useApp();
  const [modalOpen, setModalOpen] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);

  return (
    <PreviewPage
      title="反馈"
      desc="Alert、Modal、Drawer、Popconfirm、message/notification、Result、Spin、Watermark。"
    >
      <Demo
        title="Alert 提示条"
        used="pages/system/BizConfig.tsx（出厂默认口令提醒）"
        note="底与描边也不用 antd 推导值，theme.ts 里按 Bootstrap 的 *-bg-subtle / *-border-subtle 现算：暗色的「加色」是提亮，不是往容器里挖黑洞。"
      >
        <Flex vertical gap={10}>
          <Alert type="info" showIcon title="信息：配置保存后立即生效" />
          <Alert type="success" showIcon title="成功" description="审计日志已清理 128 条" />
          <Alert
            type="warning"
            showIcon
            title="警告：这个账号还在用出厂默认口令"
            action={<Button size="small">去修改</Button>}
          />
          <Alert type="error" showIcon closable title="错误：请求 /api/system/users 返回 500" />
        </Flex>
      </Demo>

      <Demo
        title="Modal 弹窗"
        used="components/ChangePasswordModal.tsx、pages/system/Users.tsx"
        note="命令式 confirm 用 App.useApp() 拿到的 modal（不是静态 Modal.confirm），否则吃不到主题和国际化上下文。"
      >
        <Line>
          <Button type="primary" onClick={() => setModalOpen(true)}>
            打开受控 Modal
          </Button>
          <Button
            onClick={() =>
              modal.confirm({
                title: "确认停用该用户？",
                content: "停用后该用户的 token 会立即失效（服务端吊销表）。",
                okText: "停用",
                okButtonProps: { danger: true },
                onOk: () => message.success("已停用"),
              })
            }
          >
            modal.confirm
          </Button>
        </Line>
        <Modal
          title="编辑用户"
          open={modalOpen}
          onCancel={() => setModalOpen(false)}
          onOk={() => {
            setModalOpen(false);
            message.success("已保存");
          }}
          okText="保存"
        >
          <p style={{ marginBottom: 0 }}>弹窗内容。表单类弹窗请把 Form 放在这里，校验走 Form 自己的规则。</p>
        </Modal>
      </Demo>

      <Demo title="Drawer 抽屉" note="详情面板比二级路由轻，模板里目前用 Modal。">
        <Button onClick={() => setDrawerOpen(true)}>打开 Drawer</Button>
        <Drawer title="审计详情" open={drawerOpen} onClose={() => setDrawerOpen(false)} size={420}>
          <p>请求：POST /api/system/users/2/password</p>
          <p>操作人：admin · 结果：204 · 耗时：38ms</p>
        </Drawer>
      </Demo>

      <Demo
        title="Popconfirm 气泡确认"
        used="pages/system/Users.tsx 删除、components/BatchTable.tsx 批量动作"
        note="破坏性但可逆的小动作用它，大动作走 modal.confirm。"
      >
        <Popconfirm
          title="删除这条记录？"
          description="删除后审计日志仍会保留操作痕迹"
          okText="删除"
          okButtonProps={{ danger: true }}
          onConfirm={() => message.success("已删除")}
        >
          <Button danger>Popconfirm</Button>
        </Popconfirm>
      </Demo>

      <Demo
        title="message / notification"
        used="api/http.ts 拦截器 + MessageBridge.tsx"
        note="http 拦截器通过 MessageBridge 借用 <App> 上下文里的 message 实例，所以全局报错也带主题。"
      >
        <Line>
          <Button onClick={() => message.success("操作成功")}>message.success</Button>
          <Button onClick={() => message.error("请求失败：500")}>message.error</Button>
          <Button
            onClick={() =>
              notification.open({
                title: "配置已更新",
                description: "业务配置改动对所有用户立即生效。",
              })
            }
          >
            notification
          </Button>
        </Line>
      </Demo>

      <Demo title="Result 结果页" used="pages/NotFound.tsx、router/RouteError.tsx">
        <Row gutter={[12, 12]}>
          <Col xs={24} md={12}>
            <Result status="404" title="404" subTitle="这个路径没有注册路由（生产包里 /dev 就是这里）。" />
          </Col>
          <Col xs={24} md={12}>
            <Result
              status="error"
              title="页面出错了"
              subTitle="errorElement 只替换 <Outlet /> 的内容，侧栏和顶栏还活着。"
              extra={
                <Button type="primary" icon={<ReloadOutlined />}>
                  重新加载
                </Button>
              }
            />
          </Col>
        </Row>
      </Demo>

      <Demo title="Spin 加载" used="router/BasicLayout.tsx 的路由分包兜底、router/RequireAuth.tsx">
        <Space size={32}>
          <Spin />
          <Spin size="large" />
        </Space>
      </Demo>

      <Demo title="Watermark 水印" note="截图溯源用，模板里没开。">
        <Watermark content="rtemp 预览">
          <Card style={{ height: 120 }} />
        </Watermark>
      </Demo>
    </PreviewPage>
  );
}
