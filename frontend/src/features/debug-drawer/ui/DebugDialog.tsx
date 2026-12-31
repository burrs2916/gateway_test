/**
 * features/debug-drawer/ui/DebugDialog.tsx — 调试输出弹窗（点 debug 节点右侧按钮弹出）。
 *
 * 对齐 Node-RED debug 侧栏的能力，但以弹窗呈现（不挤占画布、不抢属性面板）：
 *  - 实时：每 500ms 增量拉取，最新消息在上，最多 200 条；
 *  - 暂停 / 继续（游标原地保留）、清空显示、文本搜索；
 *  - 范围：仅此节点 / 本流程全部 debug 节点；
 *  - 每条：时间 HH:MM:SS.mmm、节点名、取值来源（property）、值（标量直出 / 对象摘要 + 展开 JSON）、msg_id、复制；
 *  - 显式状态：流程未运行 / 网关不可达给出原因与「重试」；节点 active=false 给出提示与「启用调试」。
 */
import { useEffect, useMemo, useState, type MouseEvent } from "react";
import {
  Alert, Box, Button, Chip, Dialog, DialogContent, DialogTitle, IconButton, TextField, Tooltip, Typography,
} from "@mui/material";
import BugReportIcon from "@mui/icons-material/BugReport";
import CloseIcon from "@mui/icons-material/Close";
import ContentCopyIcon from "@mui/icons-material/ContentCopy";
import DeleteSweepIcon from "@mui/icons-material/DeleteSweep";
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import PauseIcon from "@mui/icons-material/Pause";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import type { FlowNodeDef } from "../../../shared/types";
import { useDebugCapture, type DebugEntry, type DebugScope } from "../model/useDebugCapture";
import { entryMatches, formatClock, isScalarValue, nodeColor, prettyValue, summarizeValue } from "../model/debugFormat";

export interface DebugDialogProps {
  open: boolean;
  tabId: string;
  tabName: string;
  /** 被点开的 debug 节点（画布右侧按钮）；null = 无目标，弹窗不渲染 */
  node: FlowNodeDef | null;
  /** 该节点在运行态是否启用（active）；false → 不捕获消息，弹窗提示并可一键启用 */
  active: boolean;
  /** 一键启用进行中（PATCH + 重载流程） */
  enabling?: boolean;
  onEnable: () => void;
  /** 变化即立刻拉一次（inject 注入后） */
  refreshToken: number;
  onClose: () => void;
}

async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch { /* 降级到 execCommand */ }
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

function DebugEntryRow({ entry, showNode }: { entry: DebugEntry; showNode: boolean }) {
  const [expanded, setExpanded] = useState(false);
  const [copied, setCopied] = useState(false);
  const scalar = isScalarValue(entry.value);
  const color = nodeColor(entry.node_id);
  const name = entry.name || entry.node_id;
  const clock = formatClock(entry.ts);

  const onCopy = (e: MouseEvent) => {
    e.stopPropagation();
    void copyText(prettyValue(entry.value)).then((ok) => {
      if (!ok) return;
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    });
  };

  return (
    <Box
      onClick={() => setExpanded((v) => !v)}
      sx={{
        cursor: "pointer",
        px: 1,
        py: 0.75,
        mb: 0.5,
        borderRadius: 1.5,
        border: "1px solid",
        borderColor: expanded ? color : "divider",
        bgcolor: expanded ? "action.hover" : "background.paper",
        transition: "background-color .12s, border-color .12s",
        "&:hover": { bgcolor: "action.hover", borderColor: color },
      }}
    >
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.75, minWidth: 0 }}>
        <Box sx={{ width: 8, height: 8, borderRadius: "50%", bgcolor: color, flexShrink: 0 }} />
        {showNode && (
          <Typography component="span" sx={{ fontSize: 12.5, fontWeight: 700, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", maxWidth: 200 }}>
            {name}
          </Typography>
        )}
        {entry.property && (
          <Chip
            label={entry.property}
            size="small"
            sx={{ fontSize: 10, height: 18, bgcolor: "action.hover", color: "text.secondary", fontFamily: "monospace" }}
          />
        )}
        <Box sx={{ flex: 1 }} />
        <Typography component="span" sx={{ fontSize: 10.5, color: "text.disabled", fontVariantNumeric: "tabular-nums", whiteSpace: "nowrap" }}>
          {clock}
        </Typography>
        <Tooltip title={copied ? "已复制" : "复制值"}>
          <IconButton size="small" onClick={onCopy} sx={{ p: 0.25 }}>
            <ContentCopyIcon sx={{ fontSize: 13 }} />
          </IconButton>
        </Tooltip>
      </Box>

      <Box
        sx={{
          mt: 0.4,
          fontFamily: scalar ? "inherit" : "monospace",
          fontSize: 13,
          lineHeight: 1.5,
          color: scalar ? "text.primary" : "primary.main",
          fontWeight: scalar ? 500 : 400,
          whiteSpace: "pre-wrap",
          wordBreak: "break-all",
        }}
      >
        {expanded ? null : summarizeValue(entry.value)}
      </Box>

      {expanded && (
        <Box
          component="pre"
          sx={{
            mt: 0.5,
            mb: 0,
            p: 1,
            borderRadius: 1,
            bgcolor: "action.selected",
            fontFamily: "monospace",
            fontSize: 11.5,
            lineHeight: 1.5,
            whiteSpace: "pre-wrap",
            wordBreak: "break-all",
            maxHeight: 260,
            overflow: "auto",
          }}
        >
          {prettyValue(entry.value)}
        </Box>
      )}

      <Box sx={{ mt: 0.25, display: "flex", alignItems: "center", gap: 0.5 }}>
        {entry.msg_id && (
          <Typography component="span" sx={{ fontSize: 9.5, color: "text.disabled", fontFamily: "monospace" }}>
            #{entry.msg_id}
          </Typography>
        )}
        <Box sx={{ flex: 1 }} />
        <Typography component="span" sx={{ fontSize: 10, color: "text.disabled" }}>
          {expanded ? "收起" : "展开"}
        </Typography>
        <ExpandMoreIcon sx={{ fontSize: 14, color: "text.disabled", transform: expanded ? "rotate(180deg)" : "none", transition: "transform .15s" }} />
      </Box>
    </Box>
  );
}

export function DebugDialog(props: DebugDialogProps) {
  const { open, tabId, tabName, node, active, enabling = false, onEnable, refreshToken, onClose } = props;
  const [scope, setScope] = useState<DebugScope>("node");
  const [paused, setPaused] = useState(false);
  const [query, setQuery] = useState("");

  // 换节点 / 重新打开：筛选与暂停复位（每次从「仅此节点、实时」开始）
  useEffect(() => {
    setScope("node");
    setPaused(false);
    setQuery("");
  }, [node?.id, open]);

  const capture = useDebugCapture({
    tabId,
    nodeId: open && node ? node.id : null,
    scope,
    paused,
    refreshToken,
  });
  const shown = useMemo(() => capture.entries.filter((e) => entryMatches(e, query)), [capture.entries, query]);
  const nodeName = node ? String(node.name || node.id) : "";

  return (
    <Dialog
      open={open && Boolean(node)}
      onClose={onClose}
      maxWidth={false}
      slotProps={{ paper: { sx: { width: 760, maxWidth: "94vw", height: "min(660px, 86vh)", display: "flex", flexDirection: "column" } } }}
    >
      <DialogTitle sx={{ display: "flex", alignItems: "center", gap: 1, py: 1.25, pr: 1, borderBottom: "1px solid", borderColor: "divider" }}>
        <BugReportIcon fontSize="small" color="primary" />
        <Typography component="span" sx={{ fontSize: 15, fontWeight: 700 }}>调试输出</Typography>
        <Chip label={nodeName} size="small" color="primary" variant="outlined" sx={{ fontSize: 11, height: 22, maxWidth: 220 }} />
        <Typography component="span" sx={{ fontSize: 11.5, color: "text.secondary", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
          流程 · {tabName}
        </Typography>
        <Box sx={{ flex: 1 }} />
        <Chip
          size="small"
          label={paused ? "已暂停" : capture.error ? "未连接" : "实时"}
          color={paused ? "default" : capture.error ? "warning" : "success"}
          sx={{ fontSize: 10, height: 20 }}
        />
        <Tooltip title="关闭（节点继续捕获，再点按钮可看）">
          <IconButton size="small" onClick={onClose} aria-label="关闭调试输出">
            <CloseIcon fontSize="small" />
          </IconButton>
        </Tooltip>
      </DialogTitle>

      <DialogContent sx={{ p: 0, display: "flex", flexDirection: "column", minHeight: 0, flex: 1 }}>
        <Box sx={{ display: "flex", alignItems: "center", gap: 0.75, px: 1.5, py: 1, flexWrap: "wrap", borderBottom: "1px solid", borderColor: "divider" }}>
          <Typography variant="caption" sx={{ color: "text.secondary", fontSize: 11.5 }}>
            已捕获 <b>{capture.total}</b> 条{query ? ` · 匹配 ${shown.length} 条` : ""}
          </Typography>
          <Box sx={{ flex: 1 }} />
          <Chip size="small" label="仅此节点" clickable color={scope === "node" ? "primary" : undefined} onClick={() => setScope("node")} sx={{ fontSize: 10.5, height: 22 }} />
          <Chip size="small" label="本流程全部" clickable color={scope === "flow" ? "primary" : undefined} onClick={() => setScope("flow")} sx={{ fontSize: 10.5, height: 22 }} />
          <TextField
            size="small"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索消息…"
            sx={{ width: 150, "& .MuiInputBase-input": { fontSize: 11.5, py: 0.4 } }}
          />
          <Tooltip title={paused ? "继续（从暂停处续读）" : "暂停捕获"}>
            <IconButton size="small" onClick={() => setPaused((p) => !p)} aria-label={paused ? "继续" : "暂停"}>
              {paused ? <PlayArrowIcon fontSize="small" /> : <PauseIcon fontSize="small" />}
            </IconButton>
          </Tooltip>
          <Tooltip title="清空显示（游标不动，新消息照常进来）">
            <IconButton size="small" onClick={capture.clear} aria-label="清空消息">
              <DeleteSweepIcon fontSize="small" />
            </IconButton>
          </Tooltip>
        </Box>

        <Box sx={{ px: 1.5, pt: 1, display: "flex", flexDirection: "column", gap: 1 }}>
          {!active && (
            <Alert
              severity="warning"
              sx={{ py: 0.25, fontSize: 12 }}
              action={(
                <Button size="small" color="inherit" onClick={onEnable} disabled={enabling}>
                  {enabling ? "启用中…" : "启用调试"}
                </Button>
              )}
            >
              该调试节点在运行态已停用（active=false），不会捕获任何消息。
            </Alert>
          )}
          {capture.error && (
            <Alert
              severity="error"
              sx={{ py: 0.25, fontSize: 12 }}
              action={<Button size="small" color="inherit" onClick={capture.retry}>重试</Button>}
            >
              读取调试输出失败：{capture.error}
            </Alert>
          )}
        </Box>

        <Box sx={{ flex: 1, minHeight: 0, overflow: "auto", px: 1.5, py: 1 }}>
          {capture.entries.length === 0 ? (
            <Box sx={{ height: "100%", display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", gap: 0.5 }}>
              <Typography sx={{ fontSize: 13, color: "text.secondary" }}>暂无消息</Typography>
              <Typography sx={{ fontSize: 11.5, color: "text.disabled", textAlign: "center" }}>
                点击画布上 inject 节点的左侧按钮注入一次，或等待定时 / 启动触发。
              </Typography>
            </Box>
          ) : shown.length === 0 ? (
            <Box sx={{ height: "100%", display: "flex", alignItems: "center", justifyContent: "center" }}>
              <Typography sx={{ fontSize: 12.5, color: "text.disabled" }}>没有匹配“{query}”的消息 —— 换个关键字或清空搜索。</Typography>
            </Box>
          ) : (
            shown.map((entry, i) => (
              <DebugEntryRow
                key={entry.msg_id ? `${entry.msg_id}-${entry.node_id}` : `${entry.ts ?? 0}-${entry.node_id}-${i}`}
                entry={entry}
                showNode={scope === "flow"}
              />
            ))
          )}
        </Box>

        <Box sx={{ px: 1.5, py: 0.75, borderTop: "1px solid", borderColor: "divider", display: "flex", alignItems: "center", gap: 1 }}>
          <Typography sx={{ fontSize: 10.5, color: "text.disabled" }}>
            每 0.5 秒自动刷新 · 最多保留 200 条 · 关闭弹窗不影响节点继续捕获
          </Typography>
        </Box>
      </DialogContent>
    </Dialog>
  );
}
