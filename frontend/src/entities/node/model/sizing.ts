/**
 * 节点视觉尺寸单一真源（2026-12-17）：palette 行与画布节点必须同宽。
 *
 * 用户口径（对齐 Node-RED）：左侧导航里卡片什么样，拖到画布上就是什么样；
 * 宽度不能随左栏拖动伸缩——宽卡片的 HTML5 拖拽 hot spot 落在抓取点，
 * 卡片越宽、从边缘抓取时「视觉已进画布但指针仍在左栏」的错配越严重，
 * 直接导致 drop 落在 palette 而不是画布（用户「放不到中间就拖不进，试三次才成功」）。
 * 固定宽度 + 拖拽图像 hot spot 居中，保证所见即所得、落点可预期。
 */

/** palette 节点行与画布节点的统一宽度（px）。 */
export const FLOW_NODE_WIDTH = 138;

/** 拖拽图像 hot spot：固定取卡片中心（palette 行高 28px），使「看到的卡片中心 = 真正 drop 点」。 */
export const DRAG_HOTSPOT_X = FLOW_NODE_WIDTH / 2;
export const DRAG_HOTSPOT_Y = 14;
