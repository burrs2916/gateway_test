/**
 * editor/flow/FlowNodePropertyView.tsx — 节点属性/分组「只读展示」单一真源（2026-12-29）。
 *
 * 与编辑器属性面板 FlowNodeConfigPanel 同一套版式：家族标签 Chip + 名称 + 分隔线 +
 * 按 ConfigField.group 分区的字段（Chip 分区标题 + 字段行）。
 * 两种模式：
 *  - 只读（不传 onChange）：字段行 = 「标签 → 值」文本；
 *  - 运行态可调（传 onChange）：标了 runtimeTunable 的字段渲染成轻量编辑器（绿条），
 *    其余仍只读；有运行时覆盖的字段显示「运行时覆盖 / 恢复默认」（橙条）。
 * 网关运行时控制台（runtime/console）用第二种；编辑器不直接用（编辑器有自己的完整表单）。
 */
import { useEffect, useState } from "react";
import { Box, Typography, Divider, Chip, Button, TextField, Switch } from "@mui/material";
import { capabilityByType, FAMILY_LABELS } from "../model/catalog";
import type { FlowNodeDef } from "../../../shared/types";
import type { ConfigField } from "../../../shared/types";
import { STATUS_COLORS } from "./CapabilityNode";

/** 只读字段值的展示文本（按字段类型给出人话，不吐裸 JSON）。 */
export function formatConfigValue(field: ConfigField, value: unknown, config: Record<string, unknown>): string {
  const empty = value === undefined || value === null;
  switch (field.type) {
    case "toggle":
      return value === false ? "关闭" : "开启";
    case "typed-input": {
      const types = field.valueTypes ?? [{ value: "msg", label: "msg." }];
      const rawType = field.typeKey ? config[field.typeKey] : undefined;
      const t = types.find((x) => x.value === (rawType ?? types[0].value)) ?? types[0];
      if (t.hasValue === false) return t.label;
      if (empty || value === "") return `${t.label}（空）`;
      return `${t.label}${String(value)}`;
    }
    case "schedule": {
      const rk = field.scheduleKeys?.repeat ?? "repeat";
      const ck = field.scheduleKeys?.crontab ?? "crontab";
      const cron = String(config[ck] ?? "").trim();
      const repeat = Number(config[rk] ?? 0);
      if (cron) return `cron ${cron}`;
      if (Number.isFinite(repeat) && repeat > 0) return `每 ${repeat} 秒`;
      return "不触发";
    }
    case "select": {
      if (empty || value === "") return "—";
      const opts = Array.isArray(field.options) ? field.options : [];
      const hit = opts.find((o) => String((o as { value?: unknown }).value) === String(value));
      return hit ? String((hit as { label?: unknown }).label ?? value) : String(value);
    }
    case "list-editor": {
      if (!Array.isArray(value)) return empty ? "—" : String(value);
      const lk = field.itemLabelKey;
      return value.map((item) => {
        if (item && typeof item === "object") {
          const rec = item as Record<string, unknown>;
          if (lk) {
            const parts = (field.itemSummaryKeys ?? []).map((k) => {
              const f = (field.itemFields ?? []).find((x) => x.key === k);
              return f ? formatConfigValue(f, rec[k], rec) : String(rec[k] ?? "");
            });
            return `${String(rec[lk] ?? "")}${parts.length ? ` = ${parts.join(" ")}` : ""}`;
          }
          return JSON.stringify(rec);
        }
        return String(item);
      }).join("\n");
    }
    case "number":
      return empty ? "—" : String(value);
    default:
      if (empty || value === "") return "—";
      return typeof value === "object" ? JSON.stringify(value) : String(value);
  }
}

/** 字段行：左标签、右值（对齐编辑器 labelInline 的「标签在左、输入在右」版式）。 */
function ReadonlyFieldRow({ field, value, config }: { field: ConfigField; value: unknown; config: Record<string, unknown> }) {
  const text = formatConfigValue(field, value, config);
  const multi = text.includes("\n");
  return (
    <Box sx={{ display: "flex", alignItems: multi ? "flex-start" : "center", gap: 1, minWidth: 0 }}>
      <Typography sx={{ fontSize: 11, color: "text.secondary", whiteSpace: "nowrap", flexShrink: 0, lineHeight: "18px" }}>
        {field.label}
      </Typography>
      <Typography
        sx={{
          fontSize: 11, color: "text.primary", flex: 1, minWidth: 0, textAlign: "right",
          whiteSpace: multi ? "pre-wrap" : "nowrap", overflow: "hidden", textOverflow: "ellipsis",
          fontVariantNumeric: "tabular-nums", lineHeight: "18px",
        }}
      >
        {text}
      </Typography>
    </Box>
  );
}

/** 运行态可调字段的轻量控件（不拉编辑器整棵字段渲染树；版式与编辑器属性面板一致：标签左、控件右）。 */
const inputSx = { "& .MuiInputBase-input": { fontSize: 11, py: 0.5, px: 1 }, width: "100%" } as const;

function NumberInput({ value, min, max, disabled, onCommit }: { value: unknown; min?: number; max?: number; disabled?: boolean; onCommit: (n: number) => void }) {
  const [text, setText] = useState(String(value ?? ""));
  useEffect(() => { setText(String(value ?? "")); }, [value]);
  const commit = () => {
    const n = Number(text);
    if (text.trim() === "" || Number.isNaN(n)) { setText(String(value ?? "")); return; }
    if (n !== Number(value)) onCommit(n);
  };
  return (
    <TextField
      size="small" type="number" value={text} disabled={disabled}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
      slotProps={{ htmlInput: { min, max, style: { fontVariantNumeric: "tabular-nums" } } }}
      sx={inputSx}
    />
  );
}

function TextInput({ value, disabled, onCommit }: { value: unknown; disabled?: boolean; onCommit: (v: string) => void }) {
  const [text, setText] = useState(String(value ?? ""));
  useEffect(() => { setText(String(value ?? "")); }, [value]);
  const commit = () => { if (text !== String(value ?? "")) onCommit(text); };
  return (
    <TextField
      size="small" value={text} disabled={disabled}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
      sx={inputSx}
    />
  );
}

const VT_OPTIONS = [["str", "字符串"], ["num", "数值"], ["bool", "布尔值"], ["json", "JSON对象"], ["msg", "msg."], ["env", "环境变量"]];

/** inject props（list-editor）：逐行 属性名 / 类型 / 值 + 增删，整表提交。 */
function PropsEditor({ items, disabled, onCommit }: { items: Array<Record<string, unknown>>; disabled?: boolean; onCommit: (next: Array<Record<string, unknown>>) => void }) {
  const rows = Array.isArray(items) ? items : [];
  const patchRow = (i: number, patch: Record<string, unknown>) => {
    onCommit(rows.map((r, idx) => (idx === i ? { ...r, ...patch } : r)));
  };
  return (
    <Box sx={{ display: "flex", flexDirection: "column", gap: 0.75, width: "100%" }}>
      {rows.map((r, i) => (
        <Box key={i} sx={{ display: "flex", alignItems: "center", gap: 0.5 }}>
          <Box component="span" sx={{ fontSize: 10, color: "text.disabled", whiteSpace: "nowrap" }}>msg.</Box>
          <TextField size="small" value={String(r.p ?? "")} disabled={disabled} onChange={(e) => patchRow(i, { p: e.target.value })} sx={{ ...inputSx, width: 72, flexShrink: 0 }} />
          <Box
            component="select" value={String(r.vt ?? "str")} disabled={disabled}
            onChange={(e) => patchRow(i, { vt: e.target.value })}
            sx={{ fontSize: 10, py: 0.4, px: 0.5, borderRadius: 0.75, border: "1px solid", borderColor: "divider", bgcolor: "background.default", color: "text.primary", width: 76, flexShrink: 0 }}
          >
            {VT_OPTIONS.map(([v, label]) => <option key={v} value={v}>{label}</option>)}
          </Box>
          <TextField size="small" value={String(r.v ?? "")} disabled={disabled} onChange={(e) => patchRow(i, { v: e.target.value })} sx={{ ...inputSx, flex: 1, minWidth: 0 }} />
          <Button size="small" disabled={disabled} onClick={() => onCommit(rows.filter((_, idx) => idx !== i))} sx={{ minWidth: 0, px: 0.5, py: 0, fontSize: 10 }}>✕</Button>
        </Box>
      ))}
      <Box sx={{ display: "flex", gap: 0.75 }}>
        <Button size="small" variant="outlined" disabled={disabled} onClick={() => onCommit([...rows, { p: "payload", v: "", vt: "str" }])} sx={{ fontSize: 10, py: 0.15, px: 1 }}>+ 添加属性</Button>
      </Box>
    </Box>
  );
}

/** inject 触发方式（schedule）：间隔秒 + cron 表达式，两键一起提交。 */
function ScheduleEditor({ config, repeatKey, crontabKey, disabled, onCommit }: { config: Record<string, unknown>; repeatKey: string; crontabKey: string; disabled?: boolean; onCommit: (patch: Record<string, unknown>) => void }) {
  const [repeat, setRepeat] = useState(String(config[repeatKey] ?? ""));
  const [cron, setCron] = useState(String(config[crontabKey] ?? ""));
  useEffect(() => { setRepeat(String(config[repeatKey] ?? "")); }, [config, repeatKey]);
  useEffect(() => { setCron(String(config[crontabKey] ?? "")); }, [config, crontabKey]);
  const commit = () => {
    const patch: Record<string, unknown> = {};
    const r = Number(repeat);
    if (repeat.trim() !== "" && !Number.isNaN(r) && r !== Number(config[repeatKey] ?? NaN)) patch[repeatKey] = r;
    if (cron !== String(config[crontabKey] ?? "")) patch[crontabKey] = cron;
    if (Object.keys(patch).length) onCommit(patch);
  };
  return (
    <Box sx={{ display: "flex", flexDirection: "column", gap: 0.75, width: "100%" }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.75 }}>
        <Typography sx={{ fontSize: 10, color: "text.secondary", whiteSpace: "nowrap" }}>间隔(秒)</Typography>
        <TextField size="small" type="number" value={repeat} disabled={disabled} onChange={(e) => setRepeat(e.target.value)} onBlur={commit}
          onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }} sx={inputSx} />
      </Box>
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.75 }}>
        <Typography sx={{ fontSize: 10, color: "text.secondary", whiteSpace: "nowrap" }}>cron</Typography>
        <TextField size="small" value={cron} disabled={disabled} placeholder="留空 = 按间隔" onChange={(e) => setCron(e.target.value)} onBlur={commit}
          onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }} sx={inputSx} />
      </Box>
    </Box>
  );
}

interface FieldSectionsProps {
  schema: ConfigField[];
  config: Record<string, unknown>;
  /** 传入 = 运行态可调模式（runtimeTunable 字段渲染成可编辑控件）；不传 = 纯只读 */
  onChange?: (key: string, value: unknown) => void;
  onPatch?: (patch: Record<string, unknown>) => void;
  /** 运行态覆盖表（nodeId 级）：有值 = 该字段当前被运行时覆盖，可「恢复默认」 */
  overrides?: Record<string, unknown>;
  busy?: boolean;
}

/** 字段行：只读 → ReadonlyFieldRow；运行态可调 → 轻量编辑器 + 覆盖标记。 */
function FieldSections({ schema, config, onChange, onPatch, overrides, busy }: FieldSectionsProps) {
  const visible = schema.filter((f) => !f.hidden?.(config));
  const loose = visible.filter((f) => !f.group?.trim());
  const groups = Array.from(new Set(visible.map((f) => f.group?.trim()).filter(Boolean))) as string[];
  const isOverridden = (f: ConfigField): boolean => {
    if (!overrides) return false;
    if (f.type === "schedule") {
      const rk = f.scheduleKeys?.repeat ?? "repeat";
      const ck = f.scheduleKeys?.crontab ?? "crontab";
      return rk in overrides || ck in overrides;
    }
    return f.key in overrides;
  };
  const resetField = (f: ConfigField) => {
    if (!onChange) return;
    if (f.type === "schedule") {
      const rk = f.scheduleKeys?.repeat ?? "repeat";
      const ck = f.scheduleKeys?.crontab ?? "crontab";
      onPatch?.({ [rk]: null, [ck]: null });
      return;
    }
    onChange(f.key, null);
  };
  const control = (f: ConfigField) => {
    const v = config[f.key];
    if (f.type === "toggle") {
      return <Switch size="small" checked={v !== false && v !== undefined ? Boolean(v) : Boolean(f.defaultValue)} disabled={busy} onChange={(e) => onChange?.(f.key, e.target.checked)} sx={{ ml: "auto" }} />;
    }
    if (f.type === "number" || f.type === "slider") {
      return <NumberInput value={v ?? f.defaultValue} min={f.min} max={f.max} disabled={busy} onCommit={(n) => onChange?.(f.key, n)} />;
    }
    if (f.type === "list-editor") {
      return <PropsEditor items={(Array.isArray(v) ? v : (f.defaultValue as Array<Record<string, unknown>>) ?? []) as Array<Record<string, unknown>>} disabled={busy} onCommit={(next) => onChange?.(f.key, next)} />;
    }
    if (f.type === "schedule") {
      const rk = f.scheduleKeys?.repeat ?? "repeat";
      const ck = f.scheduleKeys?.crontab ?? "crontab";
      return <ScheduleEditor config={config} repeatKey={rk} crontabKey={ck} disabled={busy} onCommit={(patch) => onPatch?.(patch)} />;
    }
    return <TextInput value={v ?? f.defaultValue ?? ""} disabled={busy} onCommit={(text) => onChange?.(f.key, text)} />;
  };
  const row = (f: ConfigField) => {
    const editable = Boolean(onChange) && f.runtimeTunable === true;
    if (!editable) {
      return <ReadonlyFieldRow key={f.key} field={f} value={config[f.key]} config={config} />;
    }
    const overridden = isOverridden(f);
    const wide = f.type === "list-editor" || f.type === "schedule";
    return (
      <Box key={f.key} sx={{ borderLeft: "2px solid", borderColor: overridden ? "warning.main" : "success.main", pl: 0.75, ml: -0.25 }}>
        <Box sx={{ display: "flex", alignItems: "center", gap: 0.5, mb: 0.25 }}>
          <Typography sx={{ fontSize: 10, color: overridden ? "warning.main" : "text.secondary", fontWeight: 600 }}>
            {overridden ? "运行时覆盖" : "生产可调"}
          </Typography>
          {overridden && (
            <Button size="small" disabled={busy} onClick={() => resetField(f)} sx={{ minWidth: 0, px: 0.5, py: 0, fontSize: 10, lineHeight: 1.4, textTransform: "none" }}>
              恢复默认
            </Button>
          )}
        </Box>
        {wide ? (
          control(f)
        ) : (
          <Box sx={{ display: "flex", alignItems: "center", gap: 1 }}>
            <Typography sx={{ fontSize: 11, color: "text.secondary", whiteSpace: "nowrap", flexShrink: 0 }}>{f.label}</Typography>
            <Box sx={{ flex: 1, minWidth: 0, display: "flex", justifyContent: "flex-end" }}>{control(f)}</Box>
          </Box>
        )}
      </Box>
    );
  };
  return (
    <Box sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
      {loose.length > 0 && <Box sx={{ display: "flex", flexDirection: "column", gap: 1 }}>{loose.map(row)}</Box>}
      {groups.map((g) => (
        <Box key={g} sx={{ display: "flex", flexDirection: "column", gap: 1 }}>
          <Box sx={{ display: "flex", alignItems: "center", gap: 1, mb: 0.25 }}>
            <Chip size="small" label={g} sx={{ height: 20, fontSize: 10, fontWeight: 700 }} />
            <Divider sx={{ flex: 1 }} />
          </Box>
          {visible.filter((f) => f.group?.trim() === g).map(row)}
        </Box>
      ))}
    </Box>
  );
}

export interface FlowNodePropertyViewProps {
  node: FlowNodeDef;
  /** 同流程全部节点（解析引用配置名等；缺省只按本节点字段展示） */
  flows?: FlowNodeDef[];
  /** 运行态（仅运行时控制台传；编辑器属性面板不传） */
  status?: { state: string; text: string };
  /** 传入 = 运行态可调模式：runtimeTunable 字段渲染成可编辑控件；不传 = 纯只读 */
  onChange?: (key: string, value: unknown) => void;
  onPatch?: (patch: Record<string, unknown>) => void;
  /** 该节点当前的运行时覆盖表（key → value）：有覆盖的字段显示「运行时覆盖 / 恢复默认」 */
  overrides?: Record<string, unknown>;
  busy?: boolean;
}

/** 只读属性/分组视图：版式与 FlowNodeConfigPanel 同源（Chip 家族标签 + 名称 + 分区字段）。 */
export function FlowNodePropertyView({ node, status, onChange, onPatch, overrides, busy }: FlowNodePropertyViewProps) {
  const cfg = node as unknown as Record<string, unknown>;
  if (node.type === "group") {
    const members = Array.isArray(node.nodes) ? (node.nodes as string[]) : [];
    return (
      <Box sx={{ display: "flex", flexDirection: "column", gap: 1.25 }}>
        <Box>
          <Chip size="small" label="组实体" sx={{ height: 18, fontSize: 9, fontWeight: 700 }} />
          <Typography variant="subtitle2" sx={{ fontSize: 13, fontWeight: 700, mt: 0.75 }}>{String(node.name ?? "分组")}</Typography>
          <Typography variant="caption" color="text.disabled" sx={{ display: "block", fontSize: 9, mt: 0.5 }}>group · {node.id}</Typography>
        </Box>
        <Divider />
        <Typography variant="caption" color="text.secondary" sx={{ fontSize: 10 }}>
          成员 {members.length} 个；锁定状态：{node.locked === true ? "已锁定（防误删/误解散/成员变更）" : "未锁定"}
        </Typography>
      </Box>
    );
  }
  const def = capabilityByType(node.type);
  const schema: ConfigField[] = def?.configSchema ?? [];
  // 值缺省回退 defaultConfig（与编辑器属性面板同口径：面板显示的就是运行时实际生效的值）
  const effective: Record<string, unknown> = { ...(def?.defaultConfig ?? {}), ...cfg };
  return (
    <Box sx={{ display: "flex", flexDirection: "column", gap: 1.25 }}>
      <Box>
        <Chip size="small" label={def ? FAMILY_LABELS[def.family] : "未注册类型"} sx={{ height: 18, fontSize: 9, fontWeight: 700 }} />
        <Typography variant="subtitle2" sx={{ fontSize: 13, fontWeight: 700, mt: 0.75 }}>
          {def?.name ?? node.type}{node.d === true ? "（已停用）" : ""}
        </Typography>
        {status && (
          <Typography component="span" sx={{ display: "flex", alignItems: "center", gap: 0.6, fontSize: 10, mt: 0.5, color: "text.secondary" }}>
            <Box component="span" sx={{ width: 7, height: 7, borderRadius: "50%", bgcolor: STATUS_COLORS[status.state] ?? STATUS_COLORS.grey }} />
            {status.text || status.state}
          </Typography>
        )}
      </Box>
      <Divider />
      {schema.length === 0 ? (
        <Typography variant="caption" color="text.secondary" sx={{ fontSize: 10 }}>该类型尚无 configSchema（能力组件未注册）。</Typography>
      ) : (
        <FieldSections schema={schema} config={effective} onChange={onChange} onPatch={onPatch} overrides={overrides} busy={busy} />
      )}
    </Box>
  );
}
