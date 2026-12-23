import { Card, Flex, Space, theme, Typography } from "antd";
import type { CSSProperties, ReactNode } from "react";

/**
 * 预览页的公共骨架。整棵预览树都在 `web/dev/` 下，业务代码只引用 index.tsx 的两个导出，
 * 所以这里的工具不会漏进 `src/`。
 */

/** 一页的骨架：标题 + 一句话说明 + 纵向堆叠的示例卡 */
export function PreviewPage({
  title,
  desc,
  children,
}: {
  title: string;
  desc: string;
  children: ReactNode;
}) {
  return (
    <Flex vertical gap={16}>
      <div>
        <Typography.Title level={3} style={{ marginTop: 0, marginBottom: 4 }}>
          {title}
        </Typography.Title>
        <Typography.Text type="secondary">{desc}</Typography.Text>
      </div>
      {children}
    </Flex>
  );
}

/**
 * 一个组件的示例卡。`used` 写它在业务里的出处（照着就知道模板在哪用了它），
 * `note` 放约定和坑；两者都可选。
 */
export function Demo({
  title,
  used,
  note,
  id,
  children,
}: {
  title: string;
  used?: string;
  note?: string;
  id?: string;
  children: ReactNode;
}) {
  return (
    <Card
      id={id}
      size="small"
      title={
        <Typography.Text strong>
          {title}
        </Typography.Text>
      }
      extra={
        used ? (
          <Typography.Text type="secondary">
            项目里用在 <Typography.Text code>{used}</Typography.Text>
          </Typography.Text>
        ) : undefined
      }
    >
      {note ? (
        <Typography.Paragraph type="secondary" style={{ marginBottom: 12 }}>
          {note}
        </Typography.Paragraph>
      ) : null}
      {children}
    </Card>
  );
}

/** 变体横排，宽度不够自动换行 */
export function Line({
  children,
  align = "center",
}: {
  children: ReactNode;
  align?: "center" | "start" | "end";
}) {
  return (
    <Space wrap size={12} align={align}>
      {children}
    </Space>
  );
}

/** 栅格 / 弹性布局示例里的占位色块，颜色跟主题走（暗色下不会糊成一片） */
export function Cell({
  children,
  style,
}: {
  children?: ReactNode;
  style?: CSSProperties;
}) {
  const { token } = theme.useToken();
  return (
    <div
      style={{
        background: token.colorPrimaryBg,
        border: `1px dashed ${token.colorPrimaryBorder}`,
        borderRadius: token.borderRadius,
        padding: "6px 10px",
        textAlign: "center",
        color: token.colorText,
        ...style,
      }}
    >
      {children ?? ""}
    </div>
  );
}
