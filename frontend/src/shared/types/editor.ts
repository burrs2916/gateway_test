/**
 * 控制台用到的编辑器类型子集：`BackgroundType` / `GradientDirection` / `ImageFit` / `CanvasBackground` / `ConfigField`。
 * 由编辑器发布时从编辑器仓 `types/editor.ts` 按声明抽取（预览会重写）；要改请在编辑器仓改。
 */
export type BackgroundType = "solid" | "gradient" | "image" | "video";

export type GradientDirection = "to-right" | "to-left" | "to-bottom" | "to-top" | "to-bottom-right" | "to-bottom-left" | "to-top-right" | "to-top-left" | "radial";

export type ImageFit = "cover" | "contain" | "fill" | "none";

export interface CanvasBackground {
  type: BackgroundType;
  color: string;
  gradient: {
    direction: GradientDirection;
    colors: [string, string];
  };
  imageUrl: string;
  imageFit: ImageFit;
  videoUrl: string;
  videoAutoplay: boolean;
  videoMuted: boolean;
  videoLoop: boolean;
}

export interface ConfigField {
  key: string;
  label: string;
  /**
   * typed-input 专用（2026-12-17，对标 Node-RED typedInput）：一个控件同时写「类型」与「值」两个 key。
   * key = 值键；typeKey = 类型键；valueTypes = 候选类型，hasValue:false 的类型（如 full/auto/counter）
   * 选中后隐藏值输入框（Node-RED typedInput 的 hasValue 语义）。
   */
  typeKey?: string;
  valueTypes?: Array<{ value: string; label: string; hasValue?: boolean }>;
  /**
   * schedule 专用（2026-12-17，对标 Node-RED inject 四模式定时器）：四模式可视化编辑，
   * 内部编译成 repeat（秒）+ crontab（5 段）两个存储键，与 Rust CronExpr 解析同构。
   * 缺省键名 repeat/crontab，可用此覆盖。
   */
  scheduleKeys?: { repeat?: string; crontab?: string };
  type?: "number" | "text" | "select" | "color" | "toggle" | "slider" | "textarea" | "json" | "file" | "group" | "mapLibrary" | "datasource" | "datafield" | "deviceSelect" | "tagMultiSelect" | "dbTable" | "dbColumn" | "action" | "deviceMultiSelect" | "keyValueMapping" | "dataSourceInfo" | "menu-items" | "pane-editor" | "tab-editor" | "icon-picker" | "metric-icon-picker" | "json-data" | "map-editor" | "list-editor" | "tree-editor" | "cascader-options" | "api-field-picker" | "api-columns-picker" | "tree-api-columns-picker" | "row-filters" | "form-fields" | "global-datasource" | "table-editor" | "button-action" | "date" | "calendar-day-editor" | "calendar-color-editor" | "calendar-grid-editor" | "calendar-basic-editor" | "category-values" | "series-values" | "matrix-values" | "dataset-transform" | "chart-api-mapper" | "typed-input" | "schedule";
  /** menu-items 专用：是否允许子级菜单（侧边栏 true，水平导航 false） */
  nested?: boolean;
  defaultValue?: unknown;
  /**
   * deviceMultiSelect 专用：设备过滤条件
   * productCode：只显示指定产品码的设备（如只显示集控器）
   */
  deviceFilter?: { productCode?: string[] };
  /**
   * deviceMultiSelect 专用：最大可选数量（用于实现单选限制，如 maxSelectable: 1）
   */
  maxSelectable?: number;
  options?: { label: string; value: unknown }[];
  /**
   * 字段说明文字（显示在输入框下方）
   */
  help?: string;
  /**
   * 字段级实时诊断：返回则在下拉框下方渲染状态条（成功/提醒/错误），返回 null 不渲染。
   *
   * 用途：把「当前写法被解析成了什么」直接告诉用户，替掉静默降级/静默截断。
   * 典型：级联选择的「选项数据」写错 JSON、「默认选中路径」写错层级。
   * 回调必须是纯函数（每次渲染都会调用），不得有副作用。
   */
  diagnose?: (config: Record<string, unknown>) => {
    level: "ok" | "warn" | "error" | "info";
    text: string;
    detail?: string;
  } | null;
  /**
   * tagMultiSelect 专用：动态生成选项的回调（一般是当前设备的 ProductTag[]）
   * 返回 [{ label, value }, ...]；返回 undefined 时该字段不渲染
   */
  dynamicOptions?: (config: Record<string, unknown>) => Array<{ label: string; value: string }> | undefined;
  min?: number;
  max?: number;
  step?: number;
  placeholder?: string;
  group?: string;
  /** dbColumn 专用：过滤字段类型（time=只显示时间类型，numeric=只显示数值类型） */
  columnFilter?: "time" | "numeric";
  /** select 专用：为 true 时渲染为可自由输入的 Autocomplete（combobox 模式） */
  editable?: boolean;
  /** 适用的图表类型列表（仅折线图等支持多类型的组件使用）。未指定则全部适用 */
  types?: string[];
  /**
   * chart-api-mapper 专用：本图表的接口映射形状（结构型图表按各自数据契约收敛后端返回）。
   * 未指定 = "name-value"（类目-数值老路径）。形状与角色声明见 editor/chart/chartMappingShapes.ts。
   */
  mapShape?: string;
  hidden?: (config: Record<string, unknown>) => boolean;
  fields?: ConfigField[];
  mapType?: "cad" | "tile" | "blueprint" | "globe" | "heatmap";
  /** action 字段专用：动作名（注册到 actionHandlers 的 key） */
  action?: string;
  /** action 字段专用：按钮文案（默认=label） */
  buttonLabel?: string;
  /** action 字段专用：点击后是否立即写回 config（用于触发"加载设备"等副作用） */
  writesConfig?: boolean;
  /** keyValueMapping 字段专用：键的标签（默认"键"） */
  keyLabel?: string;
  /** keyValueMapping 字段专用：值的标签（默认"值"） */
  valueLabel?: string;
  /**
   * category-values 专用：类目/数值两个 config key（2026-10-26，柱状图属性栏去 JSON 化）。
   * 存储结构不变（仍是两个平行数组），仅编辑 UI 成对化 —— 一次编辑同时写回两个 key。
   * 缺省 { labels: "categories", values: "values" }。
   *
   * `colors`（2026-10-30 新增，第三个平行数组）：**逐数据项配色**。
   *  为什么柱状图规格里饼图/漏斗图缺这一项：柱状图/折线是「多系列」图，柱状图 2026-10-27
   *  已经通过 series-values 的 `seriesKeys.colors` 拿到逐系列配色；饼图与漏斗图天生只有
   *  **一个系列**，它们的「类别」落在 data 的每一项上 —— 于是逐系列配色这套能力在两张图上
   *  完全落不到地，想给「成交」这一片扇区单独指定品牌色只能去写「自定义配置」JSON。
   *  这一档把同一能力按各自的图形语义补齐：`colors` 指向一个与类目等长的颜色数组，
   *  渲染端按 `data[i].itemStyle.color` 逐项施加（ECharts 原生通路，非自造机制）。
   *  缺省不声明 = 面板不出现该列、config 不写该键、两端画面与产物字节零变化。
   */
  pairKeys?: { labels: string; values: string; colors?: string };
  /**
   * category-values 的 colors 列专用：**色块缺省显示值**的回落调色板（纯展示用途，不入库）。
   * 用户没给某一项选色时，色块显示的是「这一项实际会拿到的颜色」，所以必须与两端渲染回落
   * 同一张表（源见 `editor/chart/chartPalettes.ts`，一致性由契约锁逐键核对）。
   */
  colorFallbacks?: readonly string[];
  /**
   * category-values 的 colors 列专用：先于调色板生效的**全局色 config key**（纯展示用途）。
   * 例：饼图逐项色留空时实际吃 `pieColor`（统一扇区颜色），色块就该显示 pieColor 而不是色板色，
   * 否则用户会看到「色块是蓝的、扇区是红的」。没有全局色的图（漏斗）不填此项。
   */
  colorGlobalKey?: string;
  /**
   * series-values 专用：多系列数据集的三个 config key（2026-10-27 柱状图多系列编辑器）。
   * 一次编辑写回三个 key：categories（共享类目）/ values（数值套数组 number[][]）/
   * seriesName（系列名套数组 string[]）。存储结构沿用柱状图既有键，仅 values 升为嵌套数组。
   * 缺省 { categories: "categories", values: "values", names: "seriesName" }。
   */
  seriesKeys?: { categories: string; values: string; names: string; colors?: string };
  /**
   * matrix-values 专用：矩阵/网格数据编辑器的 config key（2026-10-29 图表族去 JSON 化）。
   *
   * 为什么还要第三种数据编辑器（category-values / series-values 都不够）：
   * 图表里有一类数据的形状是「二维」的 —— 热力图是 X类目 × Y类目 的数值网格、箱线图是
   * 分类 × 五数概括、K 线图是日期 × 开收低高。前两者只能编辑「一维成对」或「共享类目 ×
   * 多系列一维数值」，套到这些图上就退化成「让用户手写 [[0,0,50],[0,1,30],…]」。
   * 本类型按 shape 决定读写哪几个 key、每个 key 落什么形态，**存储结构仍由各图表既有键决定**，
   * 因此渲染层与发布端零改动、历史实例零迁移。
   */
  matrixKeys?: {
    /**
     * - `rows`    一行 = values 键里的一个子数组（箱线 5 列 / K 线 4 列）→ 写 labels + values
     * - `grid`    双类目轴数值网格（热力图）→ 写 cols + rowLabels + cells（[[x,y,值],…]）
     * - `points`  多系列的坐标点集（极坐标折线）→ 写 names + values
     * - `dataset` ECharts dataset.source（首行 = 表头、首列 = 名字）→ 只写 values
     */
    shape: "rows" | "grid" | "points" | "dataset";
    /** rows/points 形态：类目或日期标签键（rows 用，如 categories / xAxisData） */
    labels?: string;
    /** rows/points 形态：行数组键（如 data / seriesData） */
    values?: string;
    /** points 形态：系列名键（如 seriesNames） */
    names?: string;
    /** grid 形态：列类目键（如 xAxisData） */
    cols?: string;
    /** grid 形态：行类目键（如 yAxisData） */
    rowLabels?: string;
    /** grid 形态：单元格键（如 data，形态 [[xIndex,yIndex,值],…]） */
    cells?: string;
    /**
     * rows 形态：列头从**同级 config 键**动态取（平行坐标图的列 = parallelAxis 里的维度名）。
     * 配了它就忽略 matrixColumns，列数随该键条目数走 —— 面板、维度定义、数据三处永远同步，
     * 不会出现「维度改了 5 个、数据列头还写着 4 个」的假对应。
     */
    columnsFrom?: string;
    /** columnsFrom 取列名时：每个条目里当列名的字段（默认 "name"） */
    columnsNameKey?: string;
  };
  /** matrix-values 专用：列声明（rows = 每行的数值列；grid = 单元格数值列 1 列） */
  matrixColumns?: Array<{ label: string; defaultValue?: number; help?: string }>;
  /** matrix-values 专用：行/系列标签列的列头文案（默认「分类」） */
  matrixLabelHeader?: string;
  /** matrix-values 专用：grid 形态留空单元格时**不写入** cells（默认 true = 空格子不入数据，画面不出现 0 值格） */
  matrixSkipEmpty?: boolean;
  /** category-values 专用：类目列列头文案（默认"分类"） */
  labelsLabel?: string;
  /** category-values 专用：数值列列头文案（默认"数值"） */
  valuesLabel?: string;
  /** keyValueMapping 字段专用：值下拉选项（不填则 value 自由输入） */
  valueOptions?: Array<{ label: string; value: string }>;
  /** deviceMultiSelect 字段专用：列表显示列字段（deviceId / productName / kind / online） */
  displayColumns?: string[];
  /** text/number 等输入字段专用：只读，不可编辑 */
  readOnly?: boolean;
  /**
   * 生产可调（2026-12-29）：运行态（预览/生产）允许现场调整的字段（阈值/量程/节奏/调试开关等）。
   * 单一真源：编辑器属性面板据此显示「生产可调」标记；网关运行时控制台据此把字段渲染成可编辑控件；
   * manifest 带入后网关写接口（PATCH /flows/:id/nodes/:nodeId/params）按它做白名单校验。
   * 缺省 = 编辑器专属或只读（增删节点/连线/分组/协议地址/脚本等一律不标）。
   */
  runtimeTunable?: boolean;
  /** text 字段专用：输入框内左侧固定前缀（如 inject 属性名的 "msg."），对齐 Node-RED typedInput。 */
  prefix?: string;
  /**
   * text 字段专用：标签与输入框同一行（标签在左、输入框在右），对齐 Node-RED inject 的「名称」行。
   * 默认 false（浮动标签在上），仅显式开启的字段受影响，其余字段零回归。
   */
  labelInline?: boolean;
  /**
   * list-editor 子字段专用：当同条目某兄弟字段等于指定值时，本 text 字段升级为 JSONata 表达式框——
   * 挂「编辑」按钮打开通用 JsonataExpressionEditor（函数手册 + 试算），与人读/AI 手册同一真源。
   * 用途：inject 的 v（vt=jsonata）、change 规则的 to（tot=jsonata）——避免每个节点各实现一次。
   */
  expressionFor?: { typeKey: string; equals: string };
  /**
   * list-editor 专用：每条记录的字段 schema（复用 ConfigField[]）。
   * 子字段支持 text / textarea / number / select / toggle / color / icon-picker / date。
   * 子字段上的 `group` 会渲染成分组小标题（面板窄，10 个字段平铺太长）。
   */
  itemFields?: ConfigField[];
  /** list-editor 专用：每条记录的标题字段 key（用于折叠面板摘要显示） */
  itemLabelKey?: string;
  /**
   * list-editor 专用：摘要里除标题字段外还要展示的字段（最多 3 个，超出截断）。
   * 用途：标题字段是"日期"这种编号，摘要只显示 `2026-12-25` 看不出这条配了什么。
   */
  itemSummaryKeys?: string[];
  /** list-editor 专用：添加按钮文案 */
  addItemLabel?: string;
  /**
   * list-editor 专用：平铺模式（对齐 Node-RED editableList）——每条记录直接一行显示
   * 「拖拽手柄 + 各字段（含 typed-input）+ 删除」，不折叠、无摘要头、上下移按钮；
   * 添加按钮沉到列表底部成小文字「+ 添加」。用途：inject 的 props（属性名 = 值 一眼可见）。
   */
  inline?: boolean;
  /**
   * list-editor 子字段专用：在该字段前渲染一个纯视觉分隔符（Node-RED「属性名 = 值」的等号）。
   * 仅 inline 平铺模式生效，缺省不渲染。
   */
  separatorBefore?: string;
  /**
   * list-editor 专用（inline 模式）：底部「+ 添加」行右侧渲染「立即注入」按钮。
   * 点击派发 idaq:flow-node-inject（携带当前节点 id/z），由 FlowNodeConfigPanel 统一走 flowEngineProbe，
   * 与画布节点按钮 / Agent API 探针同一条腿。缺省不渲染，其余节点零回归。
   */
  inlineFooterInject?: boolean;
  /** list-editor 专用：最大条目数（0 = 不限制） */
  maxItems?: number;
  /**
   * list-editor 专用：把每条记录规范化成「可编辑的扁平对象」+ 写回时反向序列化。
   *
   * 为什么要这两个钩子：结构化数据的历史配置有多种写法（JSON 字符串、对象映射、
   * kebab-case 键名…），而 list-editor 只认「对象数组」这一种编辑形态。
   * 不给钩子就会出现「面板读不出来 → 显示成空列表 → 用户一存就把老数据覆盖没了」。
   * 给了钩子，各组件直接复用自己 `data/` 下的真源归一函数，两端口径天然一致。
   *   - normalize: (raw) => Record<string, unknown>[]（面板每次渲染都调，必须纯函数）
   *   - serialize: (items) => unknown（写回 config 的形态，默认直接给原数组）
   */
  itemNormalize?: (raw: unknown) => Record<string, unknown>[];
  itemSerialize?: (items: Record<string, unknown>[]) => unknown;
  /**
   * list-editor 条目字段专用：text 控件的**数据感知候选**。
   *
   * 配了它，该字段的 text 输入框升级为「可手打 + 可下拉选」的 freeSolo 自动补全，
   * 候选按当前条目与组件 config 现算（如树表格列字段名 = 从树数据收集的业务字段，
   * 经 inferTreeColumnDefs 口径排除结构/元字段）。
   * 未配置 → 原样 text 输入框（零回归）。必须纯函数（面板每次渲染都调）。
   */
  suggestionsOf?: (ctx: { item: Record<string, unknown>; config: Record<string, unknown> }) => string[];
  /**
   * list-editor 条目字段专用：用户**点选候选**后的联动回填。
   *
   * 返回要合并进当前条目的键值（如树表格列：选 "url" 字段 → 自动带出 type:"link" +
   * 推断的对齐）。只在点选候选时触发（手打不触发）；返回空对象 = 不回填。
   * 需要条目级多键写回，依赖 ObjectListEditor 传 onItemPatch —— 顶层渲染器没有此通道。
   */
  onPickSuggestion?: (
    picked: string,
    ctx: { item: Record<string, unknown>; config: Record<string, unknown> },
  ) => Partial<Record<string, unknown>>;
  /**
   * tree-editor 专用：树的配置形态。
   *
   * 为什么需要独立类型（不能直接用 list-editor）：
   *  list-editor 只能编辑**扁平**的对象数组，而树是**任意深度嵌套**结构
   *  （`{label, children: [{label, children: …}]}`）。强行用 list-editor 会出现
   *  "子节点只能手填 JSON" —— 等于把问题往下推了一层，没有真正去 JSON 化。
   *  tree-editor 递归渲染每一层节点，可在任意层加/删子节点。
   */
  treeConfig?: {
    /** 节点标题字段 key（默认 "label"），用于折叠面板摘要 */
    labelKey?: string;
    /** 子节点数组字段 key（默认 "children"） */
    childrenKey?: string;
    /**
     * 写回形态（2026-10-29 图表层级数据去 JSON 化）：
     *  - 缺省 false = 老行为，写回 **JSON 字符串**（15 类树组件与它们的 codegen 都吃串）；
     *  - true = 写回**真数组**，给「渲染层直接把 config.data 当数组用」的图表组件
     *    （矩形树图 / 旭日图）—— 否则编辑区拿到字符串会画不出任何东西。
     * 读取侧两种形态都能解析，所以老配置零迁移。
     */
    emitParsed?: boolean;
    /**
     * 单根对象形态（历史树图件遗留键形）：该图表的 data 存的是**一个根对象**而不是数组。
     * true = 读时把对象包成 [对象] 编辑、写时解包回对象（只剩一个根时），空列表写回 {}。
     * 缺省 false = 数组形态（老行为）。
     */
    singleRoot?: boolean;
    /** "添加根节点" 按钮文案 */
    addRootLabel?: string;
    /** "添加子节点" 按钮文案 */
    addChildLabel?: string;
    /** 每个节点除标题外可编辑的其它字段（图标/徽标/链接/描述等，按组件需要） */
    nodeFields?: ConfigField[];
    /**
     * 节点是否提供「链接」编辑区（对齐导航栏 linkType：页面/面板/弹出框/抽屉/URL/锚点）。
     * 提供后 href/target 从 nodeFields 中移除（由链接区统一接管）。
     */
    nodeLink?: boolean;
    /** 最大深度（0 = 不限），防止误建超深树导致面板卡顿 */
    maxDepth?: number;
    /** 摘要里除标题外还要展示的字段（最多 3 个） */
    summaryKeys?: string[];
    /**
     * 数据列派生节点字段（tree-table 用）：指向组件 config 里列定义所在的键
     * （如 "columns"）——TreeListEditor 按 parseColumnDefs 真源为每个可见列
     * 自动生成一个节点文本字段，用户可直接给节点填该列的业务值。
     * 不配 = 老行为（只有 nodeFields 里的字段可编辑）。
     */
    dataColumnsKey?: string;
  };
  /**
   * 旧字段名（自动迁移兼容）：当 config[key] 不存在时，从该字段取值并在属性面板中呈现，
   * 保证"面板所见 = 画布/发布所得"。用户一旦编辑即写回 key（旧字段自然失效）。
   * 典型：form-select 由 options 文本迁移到 items 数组。
   */
  legacyKey?: string;
  /** legacyKey 取值的转换（如旧文本 → 条目数组）；缺省原样返回 */
  legacyParse?: (raw: unknown) => unknown;
}
