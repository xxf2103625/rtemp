import { Button, Result, Space } from "antd";
import { useNavigate } from "react-router";

/**
 * 越权兜底页：角色不够时直敲 URL（或点了别人给的链接）落在这里。
 *
 * 判定口径与侧栏菜单同源（`router/meta.ts` 的 `requires`），所以不会出现"菜单里没有但
 * URL 进得去"。这只是 UX——真正的权限判定在服务端，绕过这里也只会拿到接口的 403，
 * 所以页面上不重复列"需要哪个角色"（角色字典是接口下发的，为一个标题去拉一次不值）。
 */
export default function Forbidden() {
  const navigate = useNavigate();
  return (
    <Result
      status="403"
      title="403"
      subTitle="你的角色不足以访问这一页。需要的话请联系管理员调整角色。"
      extra={
        <Space>
          <Button onClick={() => navigate(-1)}>返回上一页</Button>
          <Button type="primary" onClick={() => navigate("/dashboard")}>
            返回首页
          </Button>
        </Space>
      }
    />
  );
}
