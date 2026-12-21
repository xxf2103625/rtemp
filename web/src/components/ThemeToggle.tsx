import { Button, Tooltip } from "antd";
import { BulbFilled, BulbOutlined } from "@ant-design/icons";
import { useTheme } from "../store/theme";

export default function ThemeToggle() {
  const mode = useTheme((s) => s.mode);
  const toggle = useTheme((s) => s.toggle);
  const dark = mode === "dark";
  return (
    <Tooltip title={dark ? "切换到亮色" : "切换到暗色"}>
      <Button
        type="text"
        size="large"
        aria-label="主题切换"
        icon={dark ? <BulbFilled /> : <BulbOutlined />}
        onClick={toggle}
      />
    </Tooltip>
  );
}
