/**
 * editor/flow/flowCanvasStyle.ts — 流程画布底色（scene.canvasConfig.background）渲染单一真源。
 *
 * 编辑器画布与网关运行时控制台共用：同一份背景样式 + 同一份网格基色，
 * 保证「编辑区看到的画布底色 = 预览/运行时看到的画布底色」。
 */
import type React from "react";
import type { CanvasBackground } from "../../../shared/types";

/**
 * 视图 canvasConfig.background → 流程画布 CSS 背景（画布属性映射）：
 * solid → 纯色 / gradient → linear-gradient / image → 背景图；video 流程画布不支持（降级纯色）。
 */
export function canvasBackgroundStyle(bg?: import("../../../shared/types").CanvasBackground): React.CSSProperties | undefined {
  if (!bg) return undefined;
  if (bg.type === "gradient" && bg.gradient?.colors?.length) {
    const dirMap: Record<string, string> = {
      "to-bottom": "180deg", "to-top": "0deg", "to-right": "90deg", "to-left": "270deg",
      "to-bottom-right": "135deg", "to-bottom-left": "225deg", "to-top-right": "45deg", "to-top-left": "315deg",
      radial: "radial",
    };
    const dir = dirMap[bg.gradient.direction] ?? "180deg";
    return {
      background: dir === "radial"
        ? `radial-gradient(circle, ${bg.gradient.colors.join(", ")})`
        : `linear-gradient(${dir}, ${bg.gradient.colors.join(", ")})`,
    };
  }
  if (bg.type === "image" && bg.imageUrl) {
    return {
      backgroundImage: `url(${bg.imageUrl})`,
      backgroundSize: bg.imageFit === "contain" ? "contain" : bg.imageFit === "none" ? "auto" : "cover",
      backgroundPosition: "center",
    };
  }
  if (bg.color) return { background: bg.color };
  return undefined;
}

/** 子流程工具栏面板色调：工具栏是浮在画布上的实体面板（Node-RED red-ui-workspace-toolbar 同策略），
 *  底色永远与画布底色分离——画布亮底 → 白面板深字；画布暗底 → 深面板浅字（颜色适配性设计 2026-12-04） */
export const TOOLBAR_TONES = {
  light: {
    pillBg: "rgba(255,255,255,0.94)", pillBorder: "rgba(0,0,0,0.14)",
    text: "#1d2026", textDim: "#4d535c",
    gold: "#a06a35", goldDim: "#7d5222",
    activeText: "#7a4a26",
    divider: "rgba(0,0,0,0.16)",
    idleBg: "rgba(0,0,0,0.05)", idleHoverBg: "rgba(0,0,0,0.09)", idleBorder: "rgba(0,0,0,0.20)",
    shadow: "0 1px 4px rgba(0,0,0,0.18)",
  },
  dark: {
    pillBg: "rgba(35,39,48,0.94)", pillBorder: "rgba(255,255,255,0.16)",
    text: "rgba(255,255,255,0.94)", textDim: "rgba(255,255,255,0.62)",
    gold: "#DDAA99", goldDim: "rgba(221,170,153,0.75)",
    activeText: "#f2d8c8",
    divider: "rgba(255,255,255,0.16)",
    idleBg: "rgba(255,255,255,0.06)", idleHoverBg: "rgba(255,255,255,0.12)", idleBorder: "rgba(255,255,255,0.22)",
    shadow: "0 1px 4px rgba(0,0,0,0.40)",
  },
} as const;
export type ToolbarTone = keyof typeof TOOLBAR_TONES;

/** 网格色参照底色：solid 用色值 / gradient 用首色 / 无配置走暗色默认（与 FlowCanvas 同口径）。 */
export function canvasBaseColor(bg?: CanvasBackground): string {
  if (bg?.type === "solid" && bg.color) return bg.color;
  if (bg?.type === "gradient" && bg.gradient?.colors?.[0]) return bg.gradient.colors[0];
  return "#1b1e26";
}
