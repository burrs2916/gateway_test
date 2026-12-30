/**
 * runtime/console/components/ConsoleHeader.tsx — 控制台顶栏：
 * 工程标识（图标块 + 工程名/副标题）+ 流程 tab（照编辑器 SceneTabBar 的 Node-RED tab 规格：
 * 高 30、上圆角、选中 #DDAA99 下划线）+ 连接状态胶囊。
 */
import { Box, Typography, Divider } from "@mui/material";
import AccountTreeOutlinedIcon from "@mui/icons-material/AccountTreeOutlined";
import type { ConsoleTab } from "../../../features/console-tabs";
import type { ConnState } from "../../../features/node-status";

export function ConsoleHeader(props: {
  name: string;
  tabs: ConsoleTab[];
  tabId: string;
  conn: ConnState;
  onSelectTab: (id: string) => void;
}) {
  const { name, tabs, tabId, conn, onSelectTab } = props;
  return (
    <Box component="header" sx={{
      height: 52, flexShrink: 0, display: "flex", alignItems: "center", gap: 1.5, pl: 1.5, pr: 2,
      borderBottom: "1px solid", borderColor: "divider", bgcolor: "background.paper",
    }}>
      {/* 工程标识：图标块 + 工程名 / 副标题（不是裸的一行标题） */}
      <Box sx={{ display: "flex", alignItems: "center", gap: 1.1, minWidth: 0, maxWidth: 280, flexShrink: 0 }}>
        <Box sx={{
          width: 30, height: 30, borderRadius: 1.5, flexShrink: 0, display: "grid", placeItems: "center",
          background: "linear-gradient(135deg, #DDAA99 0%, #b47e6a 100%)", color: "#1d1411", boxShadow: 1,
        }}>
          <AccountTreeOutlinedIcon sx={{ fontSize: 17 }} />
        </Box>
        <Box sx={{ minWidth: 0 }}>
          <Typography noWrap title={name} sx={{ fontSize: 13.5, fontWeight: 700, lineHeight: 1.3, letterSpacing: 0.2 }}>
            {name}
          </Typography>
          <Typography noWrap sx={{ fontSize: 10.5, lineHeight: 1.3, color: "text.secondary" }}>
            流程运行图 · 运行时控制台
          </Typography>
        </Box>
      </Box>
      <Divider orientation="vertical" flexItem sx={{ my: 1.5 }} />
      {/* 流程 tab */}
      <Box sx={{
        display: "flex", alignItems: "flex-end", gap: 0.5, height: 30, minWidth: 0, flex: 1,
        overflowX: "auto", overflowY: "hidden", scrollbarWidth: "none", "&::-webkit-scrollbar": { display: "none" },
      }}>
        {tabs.map((t) => {
          const active = t.id === tabId;
          return (
            <Box
              key={t.id}
              component="button"
              title={t.name}
              onClick={() => onSelectTab(t.id)}
              sx={{
                display: "flex", alignItems: "center", gap: 0.6, height: 30, minWidth: 64, maxWidth: 340, flexShrink: 0,
                px: 1.25, cursor: "pointer", userSelect: "none", whiteSpace: "nowrap",
                border: 1, borderColor: active ? "rgba(221,170,153,0.4)" : "transparent",
                borderBottom: 2, borderBottomColor: active ? "#DDAA99" : "transparent",
                borderRadius: "4px 4px 0 0",
                bgcolor: active ? "rgba(221,170,153,0.16)" : "rgba(221,170,153,0.06)",
                color: active ? "text.primary" : "text.secondary",
                transition: "background-color 0.15s, color 0.15s",
                "&:hover": { bgcolor: "rgba(221,170,153,0.16)", color: "text.primary" },
              }}
            >
              <Box component="span" sx={{ width: 6, height: 6, borderRadius: "50%", flexShrink: 0, bgcolor: active ? "#DDAA99" : "rgba(221,170,153,0.45)" }} />
              <Box component="span" sx={{ fontSize: 12, overflow: "hidden", textOverflow: "ellipsis" }}>{t.name}</Box>
            </Box>
          );
        })}
      </Box>
      <Box sx={{
        ml: "auto", flexShrink: 0, display: "flex", alignItems: "center", gap: 0.75,
        height: 24, px: 1.1, borderRadius: 999, border: "1px solid", borderColor: "divider",
        bgcolor: conn === "live" ? "rgba(102,187,106,0.10)" : conn === "off" ? "rgba(229,57,53,0.10)" : "action.hover",
      }}>
        <Box sx={{ width: 7, height: 7, borderRadius: "50%", bgcolor: conn === "live" ? "success.main" : conn === "off" ? "error.main" : "text.disabled" }} />
        <Typography sx={{ fontSize: 11, lineHeight: 1, color: conn === "live" ? "success.main" : conn === "off" ? "error.main" : "text.secondary" }}>
          {conn === "live" ? "已连接" : conn === "off" ? "离线" : "连接中…"}
        </Typography>
      </Box>
    </Box>
  );
}
