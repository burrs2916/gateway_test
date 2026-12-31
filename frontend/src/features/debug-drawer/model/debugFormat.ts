/**
 * features/debug-drawer/model/debugFormat.ts — 调试消息的纯展示口径（无 React、无请求，可单测）。
 *
 * 一条 DebugMessage 的字段：node_id / flow_id / name / property / msg_id / value / ts。
 * 这里只回答「怎么摆」：时间怎么显示、值怎么摘要、什么算标量、文本检索命中不命中。
 */
import type { DebugEntry } from "./useDebugCapture";

/** 捕获时刻（unix 毫秒）→ 本地时间 HH:MM:SS.mmm；缺失或非法返回空串。 */
export function formatClock(ts: number | undefined): string {
  if (typeof ts !== "number" || !Number.isFinite(ts) || ts <= 0) return "";
  const d = new Date(ts);
  const p = (n: number, w = 2) => String(n).padStart(w, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
}

/** 值的种类：标量（字符串/数字/布尔/null）直接出文本，对象/数组给摘要 + 可展开。 */
export type ValueKind = "string" | "number" | "boolean" | "null" | "array" | "object" | "other";

export function valueKind(value: unknown): ValueKind {
  if (value === null || value === undefined) return "null";
  if (Array.isArray(value)) return "array";
  switch (typeof value) {
    case "string": return "string";
    case "number": return "number";
    case "boolean": return "boolean";
    case "object": return "object";
    default: return "other";
  }
}

export const isScalarValue = (value: unknown): boolean => {
  const k = valueKind(value);
  return k === "string" || k === "number" || k === "boolean" || k === "null";
};

/**
 * 引擎截断标记（对齐 Node-RED encodeObject）：{__enc__:true,type:"array",data,length}。
 * 数组超过捕获上限时引擎只留前 N 项，这里还原成「原长度 + 前几项」的展示口径。
 */
export function decodeTruncatedArray(value: unknown): { data: unknown[]; length: number } | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const o = value as Record<string, unknown>;
  if (o.__enc__ === true && o.type === "array" && Array.isArray(o.data)) {
    return { data: o.data, length: typeof o.length === "number" ? o.length : o.data.length };
  }
  return null;
}

/** 对象/数组的一行摘要：对象列前 3 个键，数组给长度 + 前 3 项。 */
export function summarizeValue(value: unknown, maxLen = 96): string {
  const kind = valueKind(value);
  let text: string;
  if (kind === "null") text = "null";
  else if (kind === "string") text = value as string;
  else if (kind === "number" || kind === "boolean") text = String(value);
  else if (kind === "array") {
    const arr = value as unknown[];
    text = arr.length === 0 ? "[]" : `[${arr.length} 项] ${safeJson(arr.slice(0, 3))}`;
  } else {
    const truncated = decodeTruncatedArray(value);
    if (truncated) {
      text = `[${truncated.length} 项·已截断] ${safeJson(truncated.data.slice(0, 3))}`;
      return text.length > maxLen ? `${text.slice(0, maxLen)}…` : text;
    }
    try {
      const obj = value as Record<string, unknown>;
      const keys = Object.keys(obj ?? {});
      if (keys.length === 0) text = "{}";
      else {
        const preview = keys.slice(0, 3).map((k) => `${k}: ${safeJson(obj[k])}`).join(", ");
        text = `{ ${preview}${keys.length > 3 ? `, … +${keys.length - 3}` : ""} }`;
      }
    } catch {
      text = String(value);
    }
  }
  return text.length > maxLen ? `${text.slice(0, maxLen)}…` : text;
}

function safeJson(value: unknown): string {
  try {
    return JSON.stringify(value) ?? String(value);
  } catch {
    return String(value);
  }
}

/** 展开视图：缩进 2 的 JSON（字符串原样、不做二次转义）。 */
export function prettyValue(value: unknown): string {
  if (typeof value === "string") return value;
  const truncated = decodeTruncatedArray(value);
  if (truncated) {
    return `[共 ${truncated.length} 项，已按捕获上限截断，仅显示前 ${truncated.data.length} 项]\n${JSON.stringify(truncated.data, null, 2)}`;
  }
  try {
    return JSON.stringify(value, null, 2) ?? String(value);
  } catch {
    return String(value);
  }
}

/** 文本检索：在节点名 / 节点 id / 取值来源 / msg_id / 值的序列化文本上子串匹配（大小写不敏感）。 */
export function entryMatches(entry: DebugEntry, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) return true;
  const hay = [
    entry.name,
    entry.node_id,
    entry.property,
    entry.msg_id,
    typeof entry.value === "string" ? entry.value : safeJson(entry.value),
  ]
    .filter((s): s is string => typeof s === "string")
    .join(" ")
    .toLowerCase();
  return hay.includes(needle);
}

/** 按 node_id 稳定取色：同一节点每次同色，多节点混合列表里一眼分辨来源。 */
const NODE_COLORS = ["#42a5f5", "#66bb6a", "#ffa726", "#ab47bc", "#26c6da", "#ef5350", "#8d6e63", "#5c6bc0"];
export function nodeColor(nodeId: string): string {
  let h = 0;
  for (let i = 0; i < nodeId.length; i++) h = (h * 31 + nodeId.charCodeAt(i)) >>> 0;
  return NODE_COLORS[h % NODE_COLORS.length];
}
