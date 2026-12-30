/**
 * 运行时状态契约：网关 GET /nodes/status 的返回项（与编辑器仓 services/tauri/flowEngineApi.ts 的 NodeStatus 同一份）。
 */
export interface NodeStatus {
  node_id: string;
  /** green / yellow / red / blue / grey */
  state: string;
  /** dot=实心点 / ring=空心环（Node-RED status.shape） */
  shape?: string;
  text: string;
  /** 状态产生的 unix 毫秒 */
  ts: number;
}
