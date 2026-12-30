/**
 * 画布网格吸附 + 连线形状单一真源（2026-12-17，对照 Node-RED view.js）。
 *
 * Node-RED：gridSize=20（view.js:70），拖动节点时坐标归整到网格（snapGrid），
 * 连线用三次贝塞尔（generateLinkPath → `M..C..`）：同一水平线的两端自动拉成直线，
 * 反向/近距离控制点自适应收拢——这就是用户说的「能扯直、连贯」。
 * 我们此前只画了背景格子、没开吸附，连线写死 smoothstep 折线，故对齐难、拐角生硬。
 *
 * 一处声明、画布渲染/落点/测试三处复用，避免口径漂移。
 */

/**
 * 连线类型：RF 内建 `default` 即三次贝塞尔（等价于 Node-RED generateLinkPath 的平滑曲线）。
 * 同高两端 → 直线；反向 → 平滑绕行。不用 smoothstep（直角折线，对齐也拉不直）。
 */
export const FLOW_EDGE_TYPE = "default";

/**
 * 坐标吸附到网格：与 RF nodeExtent 内部 snapPosition 同公式（gap * round(pos/gap)）。
 * 供拖入落点使用——新节点也归整到网格，才不会一拖进来就与已有节点错开半格、连线歪斜。
 */
export function snapToFlowGrid(value: number, gap: number): number {
  if (!Number.isFinite(gap) || gap <= 0) return value;
  return gap * Math.round(value / gap);
}
