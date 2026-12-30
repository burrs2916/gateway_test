/**
 * editor/flow/flowNodeIcons.ts — 节点功能图标表（唯一真源）。
 *
 * palette 行 / 画布节点 / Explorer 大纲共用同一图标，保证「左侧导航栏的节点长什么样，
 * 拖进画布就是什么样」（用户 2026-12-04：palette 与画布样式必须一致）。
 * 独立模块避免 FlowCanvas ⇄ FlowNodePalette 循环 import。
 */
import TimerOutlinedIcon from "@mui/icons-material/TimerOutlined";
import BugReportOutlinedIcon from "@mui/icons-material/BugReportOutlined";
import SettingsEthernetOutlinedIcon from "@mui/icons-material/SettingsEthernetOutlined";
import CloudDownloadOutlinedIcon from "@mui/icons-material/CloudDownloadOutlined";
import CloudUploadOutlinedIcon from "@mui/icons-material/CloudUploadOutlined";
import TuneOutlinedIcon from "@mui/icons-material/TuneOutlined";
import FilterAltOutlinedIcon from "@mui/icons-material/FilterAltOutlined";
import DataObjectOutlinedIcon from "@mui/icons-material/DataObjectOutlined";
import AltRouteOutlinedIcon from "@mui/icons-material/AltRouteOutlined";
import RuleOutlinedIcon from "@mui/icons-material/RuleOutlined";
import StraightenOutlinedIcon from "@mui/icons-material/StraightenOutlined";
import NotificationsActiveOutlinedIcon from "@mui/icons-material/NotificationsActiveOutlined";
import ScheduleOutlinedIcon from "@mui/icons-material/ScheduleOutlined";
import ReportOutlinedIcon from "@mui/icons-material/ReportOutlined";
import LogoutOutlinedIcon from "@mui/icons-material/LogoutOutlined";
import LoginOutlinedIcon from "@mui/icons-material/LoginOutlined";
import NumbersOutlinedIcon from "@mui/icons-material/NumbersOutlined";
import ShowChartOutlinedIcon from "@mui/icons-material/ShowChartOutlined";
import RadarOutlinedIcon from "@mui/icons-material/RadarOutlined";
import CheckCircleOutlineOutlinedIcon from "@mui/icons-material/CheckCircleOutlineOutlined";
import SpeedOutlinedIcon from "@mui/icons-material/SpeedOutlined";
import LoopOutlinedIcon from "@mui/icons-material/LoopOutlined";
import CommentOutlinedIcon from "@mui/icons-material/CommentOutlined";
import CodeOutlinedIcon from "@mui/icons-material/CodeOutlined";
import DescriptionOutlinedIcon from "@mui/icons-material/DescriptionOutlined";
import BoltOutlinedIcon from "@mui/icons-material/BoltOutlined";
import TerminalOutlinedIcon from "@mui/icons-material/TerminalOutlined";
import LanguageOutlinedIcon from "@mui/icons-material/LanguageOutlined";
import CallSplitOutlinedIcon from "@mui/icons-material/CallSplitOutlined";
import MergeTypeOutlinedIcon from "@mui/icons-material/MergeTypeOutlined";
import SortOutlinedIcon from "@mui/icons-material/SortOutlined";
import LayersOutlinedIcon from "@mui/icons-material/LayersOutlined";
import TableChartOutlinedIcon from "@mui/icons-material/TableChartOutlined";
import SaveOutlinedIcon from "@mui/icons-material/SaveOutlined";
import FolderOpenOutlinedIcon from "@mui/icons-material/FolderOpenOutlined";
import VisibilityOutlinedIcon from "@mui/icons-material/VisibilityOutlined";
import MapOutlinedIcon from "@mui/icons-material/MapOutlined";
import QueryStatsOutlinedIcon from "@mui/icons-material/QueryStatsOutlined";
import SaveAltOutlinedIcon from "@mui/icons-material/SaveAltOutlined";
import TimelineOutlinedIcon from "@mui/icons-material/TimelineOutlined";
import MemoryOutlinedIcon from "@mui/icons-material/MemoryOutlined";
import StorageOutlinedIcon from "@mui/icons-material/StorageOutlined";
import StreamOutlinedIcon from "@mui/icons-material/StreamOutlined";
import CableOutlinedIcon from "@mui/icons-material/CableOutlined";
import DeviceHubOutlinedIcon from "@mui/icons-material/DeviceHubOutlined";
import RouterOutlinedIcon from "@mui/icons-material/RouterOutlined";
import SendOutlinedIcon from "@mui/icons-material/SendOutlined";
import TableRowsOutlinedIcon from "@mui/icons-material/TableRowsOutlined";
import PublicOutlinedIcon from "@mui/icons-material/PublicOutlined";
import AdsClickOutlinedIcon from "@mui/icons-material/AdsClickOutlined";

/** type → 功能图标（与功能啮合；Node-RED 每节点专属 SVG 的等价物）。 */
export const TYPE_ICONS: Record<string, React.ComponentType<{ sx?: object }>> = {
  "idaq-inject": TimerOutlinedIcon,
  "idaq-debug": BugReportOutlinedIcon,
  "idaq-modbus-tcp-in": SettingsEthernetOutlinedIcon,
  "idaq-mqtt-in": CloudDownloadOutlinedIcon,
  "idaq-mqtt-out": CloudUploadOutlinedIcon,
  "idaq-scale": TuneOutlinedIcon,
  "idaq-deadband": FilterAltOutlinedIcon,
  "idaq-parse-generic": DataObjectOutlinedIcon,
  "idaq-switch": AltRouteOutlinedIcon,
  "idaq-change": RuleOutlinedIcon,
  "idaq-range": StraightenOutlinedIcon,
  "idaq-rbe": NotificationsActiveOutlinedIcon,
  "idaq-delay": ScheduleOutlinedIcon,
  "idaq-catch": ReportOutlinedIcon,
  function: CodeOutlinedIcon,
  template: DescriptionOutlinedIcon,
  trigger: BoltOutlinedIcon,
  exec: TerminalOutlinedIcon,
  "http in": LanguageOutlinedIcon,
  "http response": LanguageOutlinedIcon,
  "http request": LanguageOutlinedIcon,
  "websocket in": LanguageOutlinedIcon,
  "websocket out": LanguageOutlinedIcon,
  "tcp in": SettingsEthernetOutlinedIcon,
  "tcp out": SettingsEthernetOutlinedIcon,
  "tcp request": SettingsEthernetOutlinedIcon,
  "udp in": SettingsEthernetOutlinedIcon,
  "udp out": SettingsEthernetOutlinedIcon,
  split: CallSplitOutlinedIcon,
  join: MergeTypeOutlinedIcon,
  sort: SortOutlinedIcon,
  batch: LayersOutlinedIcon,
  csv: TableChartOutlinedIcon,
  html: CodeOutlinedIcon,
  json: DataObjectOutlinedIcon,
  xml: DataObjectOutlinedIcon,
  yaml: DataObjectOutlinedIcon,
  file: SaveOutlinedIcon,
  "file in": FolderOpenOutlinedIcon,
  watch: VisibilityOutlinedIcon,
  complete: CheckCircleOutlineOutlinedIcon,
  status: SpeedOutlinedIcon,
  "link call": LoopOutlinedIcon,
  comment: CommentOutlinedIcon,
  "link out": LogoutOutlinedIcon,
  "link in": LoginOutlinedIcon,
  "idaq-ui-value": NumbersOutlinedIcon,
  "idaq-ui-chart": ShowChartOutlinedIcon,
  "idaq-ui-status": RadarOutlinedIcon,
  "idaq-spatial-screen": MapOutlinedIcon,
  // 数据源族：查询用「放大镜看数」，写入用「存入」箭头（与 storage 的 Save 区分开）
  "idaq-db-query": QueryStatsOutlinedIcon,
  "idaq-db-write": SaveAltOutlinedIcon,
  // 数据源族第二批：趋势/内存/文档/订阅/对象存储
  "idaq-tsdb-write": TimelineOutlinedIcon,
  "idaq-redis-cmd": MemoryOutlinedIcon,
  "idaq-mongo-write": StorageOutlinedIcon,
  "idaq-db-stream": StreamOutlinedIcon,
  "idaq-s3-put": CloudUploadOutlinedIcon,
  // 现场协议采样与外发：串口/OPC UA/SNMP/Kafka
  "idaq-modbus-rtu-in": CableOutlinedIcon,
  "idaq-opc-ua-in": DeviceHubOutlinedIcon,
  "idaq-snmp-get": RouterOutlinedIcon,
  "idaq-kafka-out": SendOutlinedIcon,
  // 显示族收口：表格/网页/画面事件
  "idaq-ui-table": TableRowsOutlinedIcon,
  "idaq-ui-web": PublicOutlinedIcon,
  "idaq-ui-event": AdsClickOutlinedIcon,
};
