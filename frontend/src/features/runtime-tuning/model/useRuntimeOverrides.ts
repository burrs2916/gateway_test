/**
 * runtime/console/hooks/useRuntimeOverrides.ts — 运行态调参的数据面。
 *
 * - 覆盖表：GET /flows/:id/overrides（切流程 / 保存后刷新），控制台据此显示「运行时覆盖 / 恢复默认」；
 * - 保存：PATCH /flows/:id/nodes/:nodeId/params → 网关写 runtime-overrides.json 并重载该流程。
 */
import { useCallback, useEffect, useState } from "react";
import { fetchFlowOverrides, setNodeParams } from "../../../shared/api";

export function useRuntimeOverrides(
  tabId: string,
  showNotice: (message: string, ms?: number) => void,
  clearNotice: () => void,
) {
  const [overrides, setOverrides] = useState<Record<string, Record<string, unknown>>>({});
  const [saving, setSaving] = useState(false);

  const refreshOverrides = useCallback(async (flowId: string) => {
    try {
      const r = await fetchFlowOverrides(flowId);
      setOverrides(r.overrides ?? {});
    } catch { /* 离线：保持旧值 */ }
  }, []);

  useEffect(() => { void refreshOverrides(tabId); }, [tabId, refreshOverrides]);

  const patchParams = useCallback(async (nodeId: string, params: Record<string, unknown>) => {
    if (!tabId || !nodeId) return;
    setSaving(true);
    try {
      await setNodeParams(tabId, nodeId, params);
      clearNotice();
      await refreshOverrides(tabId);
    } catch (e: unknown) {
      showNotice(`参数保存失败：${e instanceof Error ? e.message : String(e)}`, 5000);
    } finally {
      setSaving(false);
    }
  }, [tabId, refreshOverrides, showNotice, clearNotice]);

  return { overrides, saving, patchParams };
}
