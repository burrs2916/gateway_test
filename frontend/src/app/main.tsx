/**
 * runtime/console/main.tsx — 网关运行时控制台入口（Vite 第二构建，见 vite.console.config.ts）。
 *
 * 产物：src/generated/gateway-console/console.js + console.css.txt（IIFE + 单 CSS），
 * 由 gatewayRuntimeFrontend.ts 以 ?raw 内联写进网关工程 frontend/dist/console/，
 * 网关进程静态托管（与 Node-RED 运行时托管 editor-client 同款：运行时与编辑器同一份 UI 代码）。
 */
import { createRoot } from "react-dom/client";
import { ThemeProvider } from "@mui/material/styles";
import CssBaseline from "@mui/material/CssBaseline";
import "@xyflow/react/dist/style.css";
import { buildTheme } from "../shared/theme";
import { GatewayConsole } from "../pages/console/ConsolePage";

const boot = window.__GATEWAY_CONSOLE__;
const el = document.getElementById("root");
if (el) {
  const theme = buildTheme(boot?.themeMode === "light" ? "light" : "dark");
  createRoot(el).render(
    <ThemeProvider theme={theme}>
      <CssBaseline enableColorScheme />
      {boot ? <GatewayConsole boot={boot} /> : <div style={{ padding: 24 }}>缺少网关引导数据（__GATEWAY_CONSOLE__）</div>}
    </ThemeProvider>,
  );
}
