/** 公开出口（features/debug-drawer）：调试输出弹窗（数据面 + 视图 + 展示口径）。 */
export { useDebugCapture } from "./model/useDebugCapture";
export type { DebugEntry, DebugScope, DebugCapture, DebugCaptureOptions } from "./model/useDebugCapture";
export { DebugDialog } from "./ui/DebugDialog";
export type { DebugDialogProps } from "./ui/DebugDialog";
export { entryMatches, formatClock, isScalarValue, nodeColor, prettyValue, summarizeValue, valueKind } from "./model/debugFormat";
export type { ValueKind } from "./model/debugFormat";
