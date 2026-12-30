/**
 * runtime/console/hooks/useConsoleTabs.ts — 流程 tab 清单与当前 tab（与编辑器同源）。
 *
 * 编辑器里「视图即流程 tab」：tab 清单在 scene.views（id + name + hidden），不在 flows 里；
 * 隐藏的流程（view.hidden）运行时不占 tab；无可见 tab 时退回有节点的流程。
 */
import { useCallback, useMemo, useState } from "react";
import { consoleTabs } from "./consoleTabs";
import type { GatewayConsoleBootstrap } from "../../../shared/api";

export function useConsoleTabs(boot: GatewayConsoleBootstrap) {
  const flows = boot.flows;
  const hiddenTabs = useMemo(() => new Set(boot.hiddenTabs ?? []), [boot.hiddenTabs]);
  // tab 清单与编辑器同源：引导数据里的 scene.views（+ 兼容 flows 里的 Node-RED tab 节点）
  const tabs = useMemo(() => consoleTabs(boot.tabs, flows, hiddenTabs), [boot.tabs, flows, hiddenTabs]);
  const [tabId, setTabId] = useState<string>(() => tabs[0]?.id ?? flows.find((n) => n.z && !hiddenTabs.has(n.z))?.z ?? "");
  const tabName = useCallback((id: string) => {
    const t = tabs.find((x) => x.id === id);
    return t ? t.name : id;
  }, [tabs]);
  return { flows, tabs, tabId, setTabId, tabName };
}
