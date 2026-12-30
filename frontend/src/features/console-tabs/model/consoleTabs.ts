/**
 * runtime/console/consoleTabs.ts — 运行时控制台的流程 tab 清单（与编辑器 tab 同源）。
 *
 * 编辑器里「视图即流程 tab」：tab 清单在 scene.views（id + name + hidden），不在 flows 里——
 * flows 只是节点（z 指向视图 id）。控制台早先照抄 Node-RED 的「flows 里找 type==='tab' 节点」
 * 拿 tab，结果本编辑器的流程一个 tab 都列不出来：只能退回第一个节点的 z，三个流程只看得见一个。
 *
 * 这里统一口径：
 * 1. 先取引导数据里的视图清单（编辑器 scene.views 的非隐藏项，顺序即编辑器 tab 顺序）；
 * 2. 再补 flows 里的 Node-RED 风格 tab 节点（导入产物 / 老工程），去重；
 * 3. 跳过 hidden（编辑器里隐藏的流程运行时不占 tab）。
 */
import type { FlowNodeDef } from "../../../shared/types";

export interface ConsoleTab {
  id: string;
  name: string;
}

/** 引导数据里的 tab 条目（runtimeConsolePage 从 scene.views 生成）。 */
export interface BootTab {
  id: string;
  name?: string;
}

export function consoleTabs(
  bootTabs: BootTab[] | undefined,
  flows: FlowNodeDef[],
  hiddenTabs: Set<string>,
): ConsoleTab[] {
  const list: ConsoleTab[] = [];
  const seen = new Set<string>();
  const push = (id: string, name: string) => {
    if (!id || hiddenTabs.has(id) || seen.has(id)) return;
    seen.add(id);
    list.push({ id, name: name || id });
  };
  for (const t of bootTabs ?? []) push(String(t.id ?? ""), String(t.name ?? ""));
  for (const n of flows) {
    if (n.type !== "tab") continue;
    const label = (n as { label?: unknown }).label;
    push(n.id, String(label ?? n.name ?? n.id));
  }
  return list;
}
