/**
 * widgets/console-header/ui/ConsoleHeader.tsx — 控制台顶栏（与编辑器同一套视觉语言）：
 *
 * 左：品牌块（冷蓝主色图标 + 工程名 / 副标题）；中：流程 tab（照编辑器 SceneTabBar 几何——
 * 高 30、上圆角 5、激活 = 1px 描边 + 2px primary 底边、未激活透明 + hover 提亮）；
 * 右：连接状态点 + 文案。不再用 Node-RED 暖橙渐变块与粉色 tab（与品牌冷蓝主题打架）。
 */
import { Box, Typography, Divider } from "@mui/material";
import AccountTreeOutlinedIcon from "@mui/icons-material/AccountTreeOutlined";
import type { ConsoleTab } from "../../../features/console-tabs";
import type { ConnState } from "../../../features/node-status";

const CONN_TEXT: Record<ConnState, string> = { init: "连接中…", live: "已连接", off: "离线" };

export function ConsoleHeader(props: {
  name: string;
  tabs: ConsoleTab[];
  tabId: string;
  conn: ConnState;
  onSelectTab: (id: string) => void;
}) {
  const { name, tabs, tabId, conn, onSelectTab } = props;
  return (
    <Box
      component="header"
      sx={{
        height: 46, flexShrink: 0, display: "flex", alignItems: "stretch",
        pl: 1.75, pr: 2, borderBottom: "1px solid", borderColor: "divider",
        bgcolor: "background.paper", userSelect: "none",
      }}
    >
      {/* 品牌块：冷蓝主色图标 + 工程名 / 副标题 */}
      <Box sx={{ display: "flex", alignItems: "center", gap: 1.1, pr: 2, minWidth: 0, maxWidth: 300, flexShrink: 0 }}>
        <Box
          sx={{
            width: 28, height: 28, borderRadius: 1.25, flexShrink: 0, display: "grid", placeItems: "center",
            color: "primary.main",
            bgcolor: (t) => (t.palette.mode === "dark" ? "rgba(91,141,239,0.14)" : "rgba(44,85,171,0.09)"),
            border: "1px solid",
            borderColor: (t) => (t.palette.mode === "dark" ? "rgba(91,141,239,0.30)" : "rgba(44,85,171,0.22)"),
          }}
        >
          <AccountTreeOutlinedIcon sx={{ fontSize: 16 }} />
        </Box>
        <Box sx={{ minWidth: 0 }}>
          <Typography noWrap title={name} sx={{ fontSize: 13.5, fontWeight: 700, lineHeight: 1.25, letterSpacing: 0.2 }}>
            {name}
          </Typography>
          <Typography noWrap sx={{ fontSize: 10.5, lineHeight: 1.3, color: "text.secondary" }}>
            运行时控制台
          </Typography>
        </Box>
      </Box>
      <Divider orientation="vertical" flexItem sx={{ my: 1.25 }} />

      {/* 流程 tab：底部对齐、与编辑器 SceneTabBar 同款几何 */}
      <Box
        sx={{
          display: "flex", alignItems: "flex-end", flex: 1, minWidth: 0, pl: 1,
          overflowX: "auto", overflowY: "hidden", scrollbarWidth: "none",
          "&::-webkit-scrollbar": { display: "none" },
        }}
      >
        {tabs.map((t) => {
          const active = t.id === tabId;
          return (
            <Box
              key={t.id}
              component="button"
              type="button"
              title={t.name}
              onClick={() => onSelectTab(t.id)}
              sx={{
                display: "flex", alignItems: "center", justifyContent: "center",
                height: 30, minWidth: 64, maxWidth: 240, flexShrink: 0, px: 1.5, mx: 0.25,
                border: 1, borderColor: active ? "divider" : "transparent",
                borderBottom: 2, borderBottomColor: active ? "primary.main" : "transparent",
                borderRadius: "5px 5px 0 0",
                bgcolor: active ? "background.paper" : "transparent",
                color: active ? "text.primary" : "text.secondary",
                font: "inherit", fontSize: 12, fontWeight: active ? 600 : 500,
                cursor: "pointer", whiteSpace: "nowrap",
                transition: "background-color 0.15s, color 0.15s, border-color 0.15s",
                "&:hover": { bgcolor: active ? "background.paper" : "action.hover", color: "text.primary" },
              }}
            >
              <Box component="span" sx={{ overflow: "hidden", textOverflow: "ellipsis" }}>{t.name}</Box>
            </Box>
          );
        })}
      </Box>

      {/* 连接状态：状态点 + 文案（不再用描边胶囊） */}
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.75, pl: 2, flexShrink: 0 }}>
        <Box
          sx={{
            width: 7, height: 7, borderRadius: "50%",
            bgcolor: conn === "live" ? "success.main" : conn === "off" ? "error.main" : "text.disabled",
            boxShadow: conn === "live" ? "0 0 0 3px rgba(74,222,128,0.16)" : "none",
          }}
        />
        <Typography sx={{ fontSize: 11.5, fontWeight: 500, color: conn === "off" ? "error.main" : "text.secondary" }}>
          {CONN_TEXT[conn]}
        </Typography>
      </Box>
    </Box>
  );
}
