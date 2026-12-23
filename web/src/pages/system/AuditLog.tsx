import { useState } from "react";
import {
  App,
  Button,
  DatePicker,
  Input,
  Select,
  Space,
  Tag,
  type TableProps,
} from "antd";
import { DownloadOutlined, ReloadOutlined, SearchOutlined } from "@ant-design/icons";
import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import dayjs, { type Dayjs } from "dayjs";
import { api } from "../../api/http";
import type { AuditEntry, PageData } from "../../api/types";
import { usePolicy } from "../../api/biz";
import { downloadCsv, toCsv } from "../../components/csv";
// 审计流水不挂 batchActions：只读流水没有可批量执行的动作，
// 用同一张表组件但不启用批量（组件退化成普通 Table）
import BatchTable from "../../components/BatchTable";
import { QueryError } from "../../components/QueryState";

// 方法/状态用颜色区分，扫读审计流水更快
const METHOD_COLOR: Record<string, string> = {
  GET: "default",
  POST: "green",
  PUT: "blue",
  DELETE: "red",
  PATCH: "purple",
};

const METHOD_OPTIONS = Object.keys(METHOD_COLOR).map((m) => ({ value: m, label: m }));

/**
 * CSV 导出条数上限（倒序取最近的）。审计是流水，全量导出的正确姿势是按时间窗导，
 * 不是把一年的量塞进 Excel——超了就提示用时间筛选缩小范围。
 */
const EXPORT_MAX = 5000;

const FILTER_KEYS = ["actor", "method", "path", "from", "to"] as const;

function statusColor(status: number): string {
  if (status >= 500) return "red";
  if (status >= 400) return "orange";
  if (status >= 300) return "blue";
  return "green";
}

/**
 * 审计流水：倒序分页 + 过滤（操作人 / 方法 / 路径 / 时间范围）。
 *
 * 筛选条件与页码全部放在 URL query 里（`?method=DELETE&from=…`）：排障时经常要把
 * "某个人的某段时间"这个视图发给同事，能直接复制链接就不必让对方再点一遍。
 * 时间用 RFC3339（带 Z）下发，日期选择器选的是本地日界，转换后语义不歧义。
 */
export default function AuditLog() {
  const { data: policy } = usePolicy();
  const { message } = App.useApp();
  const [params, setParams] = useSearchParams();
  const [exporting, setExporting] = useState(false);

  // URL 里的分页参数是用户可编辑的（分享链接、手改）：不收敛的话 `?size=500` 会让
  // 前端按 500/页算页数，而后端按 max_size 截断返回，多出来的条目根本翻不到
  const maxPageSize = policy?.pagination.max_size ?? 100;
  const page = Math.max(1, Math.floor(Number(params.get("page") ?? 1)) || 1);
  const size = Math.min(
    maxPageSize,
    Math.max(1, Number(params.get("size") ?? policy?.pagination.default_size ?? 20) || 20),
  );
  const actor = params.get("actor") ?? "";
  const method = params.get("method") ?? undefined;
  const path = params.get("path") ?? "";
  const from = params.get("from") ?? "";
  const to = params.get("to") ?? "";

  // 输入框里的草稿值：文本条件按回车/放大镜才生效，避免每敲一个字打一次接口
  const [draft, setDraft] = useState({
    actor,
    path,
    // 只有一端时不填选择器（dayjs("") 是 Invalid Date，会把控件搞成红框）
    range: from && to ? ([dayjs(from), dayjs(to)] as [Dayjs, Dayjs]) : null,
  });

  /** 改条件就回第一页，否则会停在"过滤后根本不存在的第 N 页" */
  const patch = (changes: Record<string, string>, keepPage = false) => {
    const next = new URLSearchParams(params);
    for (const [k, v] of Object.entries(changes)) {
      if (v) next.set(k, v);
      else next.delete(k);
    }
    if (!keepPage) next.delete("page");
    setParams(next, { replace: true });
  };

  const reset = () => {
    const next = new URLSearchParams(params);
    for (const k of FILTER_KEYS) next.delete(k);
    next.delete("page");
    setParams(next, { replace: true });
    setDraft({ actor: "", path: "", range: null });
  };

  // 列表查询与 CSV 导出共用同一份筛选参数：导出的必须就是屏幕上筛出来的
  const filterParams = {
    actor: actor || undefined,
    method: method || undefined,
    path: path || undefined,
    from: from || undefined,
    to: to || undefined,
  };

  const listQuery = useQuery({
    queryKey: ["audit-logs", page, size, actor, method, path, from, to],
    queryFn: () =>
      api.get<PageData<AuditEntry>>("/audit-logs", {
        params: { ...filterParams, page, size },
      }),
  });

  /**
   * 按当前筛选条件翻页拉全量（每页 size 用后端允许的上限），前端拼 CSV。
   * 不给后端加"只有导出用"的接口：列表接口已经支持全部筛选，多拉几页而已。
   */
  async function exportCsv() {
    setExporting(true);
    try {
      const rows: AuditEntry[] = [];
      let total = 0;
      for (let p = 1; ; p += 1) {
        const res = await api.get<PageData<AuditEntry>>("/audit-logs", {
          params: { ...filterParams, page: p, size: maxPageSize },
        });
        total = res.total;
        rows.push(...res.list);
        if (!res.list.length || rows.length >= total || rows.length >= EXPORT_MAX) break;
      }
      downloadCsv(
        `audit-logs-${dayjs().format("YYYYMMDD-HHmmss")}.csv`,
        toCsv(
          ["时间", "操作人", "方法", "路径", "状态", "耗时(ms)", "IP"],
          rows.map((e) => [
            // 带上 UTC 偏移：Excel 里也能看出这是哪个时区的时间，与"哪天"的口径对得上
            dayjs(e.created_at).format("YYYY-MM-DD HH:mm:ss Z"),
            e.actor_username ?? "（已删除）",
            e.method,
            e.path,
            e.status,
            e.latency_ms,
            e.ip ?? "",
          ]),
        ),
      );
      message.success(
        rows.length < total
          ? `已导出最近 ${rows.length} 条（共 ${total} 条，可用时间筛选缩小范围再导）`
          : `已导出 ${rows.length} 条`,
      );
    } catch (e) {
      message.error((e as Error).message || "导出失败");
    } finally {
      setExporting(false);
    }
  }

  const filtered = FILTER_KEYS.some((k) => params.get(k));
  const columns: TableProps<AuditEntry>["columns"] = [
    {
      title: "时间",
      dataIndex: "created_at",
      key: "created_at",
      width: 170,
      render: (v: string) => dayjs(v).format("YYYY-MM-DD HH:mm:ss"),
    },
    {
      title: "操作人",
      dataIndex: "actor_username",
      key: "actor_username",
      width: 120,
      render: (v: string | null) => v ?? <span style={{ opacity: 0.5 }}>（已删除）</span>,
    },
    {
      title: "方法",
      dataIndex: "method",
      key: "method",
      width: 80,
      render: (m: string) => <Tag color={METHOD_COLOR[m] ?? "default"}>{m}</Tag>,
    },
    { title: "路径", dataIndex: "path", key: "path", ellipsis: true },
    {
      title: "状态",
      dataIndex: "status",
      key: "status",
      width: 80,
      render: (s: number) => <Tag color={statusColor(s)}>{s}</Tag>,
    },
    {
      title: "耗时",
      dataIndex: "latency_ms",
      key: "latency_ms",
      width: 90,
      render: (ms: number) => `${ms} ms`,
    },
    {
      title: "IP",
      dataIndex: "ip",
      key: "ip",
      width: 130,
      render: (v: string | null) => v ?? "-",
    },
  ];

  return (
    <div>
      <Space style={{ marginBottom: 12 }} wrap>
        <Input
          placeholder="操作人（子串）"
          allowClear
          style={{ width: 170 }}
          value={draft.actor}
          onChange={(e) => {
            const v = e.target.value;
            setDraft((d) => ({ ...d, actor: v }));
            // allowClear 的「×」只触发 onChange，不触发回车：空值必须顺手把已生效的
            // URL 条件也清掉，否则输入框空了、列表却还在按旧值过滤
            if (v === "") patch({ actor: "" });
          }}
          onPressEnter={() => patch({ actor: draft.actor.trim() })}
          suffix={
            <SearchOutlined
              style={{ cursor: "pointer" }}
              onClick={() => patch({ actor: draft.actor.trim() })}
            />
          }
        />
        <Select
          placeholder="方法"
          allowClear
          style={{ width: 110 }}
          options={METHOD_OPTIONS}
          value={method}
          onChange={(v?: string) => patch({ method: v ?? "" })}
        />
        <Input
          placeholder="路径（子串，如 /users）"
          allowClear
          style={{ width: 220 }}
          value={draft.path}
          onChange={(e) => {
            const v = e.target.value;
            setDraft((d) => ({ ...d, path: v }));
            if (v === "") patch({ path: "" }); // 同上：清空即清条件
          }}
          onPressEnter={() => patch({ path: draft.path.trim() })}
          suffix={
            <SearchOutlined
              style={{ cursor: "pointer" }}
              onClick={() => patch({ path: draft.path.trim() })}
            />
          }
        />
        <DatePicker.RangePicker
          allowClear
          showTime
          value={draft.range}
          onChange={(v) => {
            const [s, e] = v ?? [null, null];
            setDraft((d) => ({ ...d, range: (v as [Dayjs, Dayjs] | null) ?? null }));
            // 下发绝对时刻（UTC），后端按同一时刻比较，不受时区/日界解释影响
            patch({
              from: s ? s.toISOString() : "",
              to: e ? e.toISOString() : "",
            });
          }}
        />
        <Button icon={<ReloadOutlined />} onClick={() => listQuery.refetch()}>
          刷新
        </Button>
        <Button
          icon={<DownloadOutlined />}
          loading={exporting}
          disabled={!listQuery.data?.total}
          onClick={exportCsv}
        >
          导出 CSV
        </Button>
        {filtered && (
          <Button type="link" onClick={reset}>
            清空筛选
          </Button>
        )}
      </Space>
      <div style={{ marginBottom: 12, opacity: 0.6, fontSize: 13 }}>
        仅记录显式开启审计的接口（业务配置变更 / 删除用户 / 改密）；筛选条件写在地址栏，可直接分享；「导出
        CSV」按当前筛选导出（最多 {EXPORT_MAX} 条）
      </div>
      {/* 上方那个「刷新」按钮不带失败信息：接口挂了这里只会安静地显示空表 */}
      {listQuery.isError && <QueryError query={listQuery} style={{ marginBottom: 12 }} />}
      <BatchTable<AuditEntry>
        rowKey="id"
        loading={listQuery.isPending}
        columns={columns}
        dataSource={listQuery.data?.list ?? []}
        locale={{ emptyText: filtered ? "没有符合筛选条件的审计记录" : undefined }}
        pagination={{
          current: page,
          pageSize: size,
          total: listQuery.data?.total ?? 0,
          showSizeChanger: true,
          showTotal: (total) => `共 ${total} 条`,
          onChange: (p, s) => patch({ page: String(p), size: String(s) }, true),
        }}
      />
    </div>
  );
}
