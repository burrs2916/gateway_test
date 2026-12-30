/**
 * 节点家族（entities/node）：能力目录按 family 归类的只读视图。
 * 由编辑器发布时生成（预览会重写）；要改请在编辑器仓改。
 */
import { CAPABILITIES, FAMILY_LABELS, type CapabilityFamily } from "./catalog";

export interface NodeFamily {
  key: CapabilityFamily;
  label: string;
  types: string[];
}

export const NODE_FAMILIES: readonly NodeFamily[] = (Object.keys(FAMILY_LABELS) as CapabilityFamily[]).map((key) => ({
  key,
  label: FAMILY_LABELS[key],
  types: CAPABILITIES.filter((c) => c.family === key).map((c) => c.type),
}));

export const familyOf = (type: string): CapabilityFamily | null => CAPABILITIES.find((c) => c.type === type)?.family ?? null;
