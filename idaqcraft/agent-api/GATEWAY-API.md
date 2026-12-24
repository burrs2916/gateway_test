# 智能数采边缘网关 · 网关编辑全量能力说明书

specVersion: 1.0.0 · digest: fnv1a-708dd900

## 数据模型与真源

- **FlowNodeDef**：gateway/flows.json 中的一条节点：id/type/z/x/y/wires/configs(g)/name；type 即能力目录 type，坐标为画布布局真值。
- **ConfigNode**：idaq-channel-config / idaq-broker-config / idaq-db-config：无 x/y、多节点按 id 引用；不进任务图。
- **Subflow**：subflow:<id> 实例，定义节点 type:subflow、虚拟 in/out/status 节点 <defId>::in:<i> / out:<i> / status。
- **Group**：type:group 的逻辑分区：{id,z,x,y,w,h,name,style,nodes:[]}；成员用 g:<groupId> 归属，不是子流程。
- **EditorConfig**：gateway/editor-config.json：viewports/grid.gap/ui.minimapVisible，视图状态镜像，不动画布拓扑。
- **SpatialScreenProfile**：gateway/screens/<id>.json：canvas/layers/components/bindings/datasources/views/runtime/publish；清单 index.json。
- **NodeStatus**：引擎状态快照 {node_id,state,shape,text,latest}，画布状态点与运行画面从此处读最新值。
- **FlowDebug**：debug/inject 消息回读：id/ts/payload/msgId，flow_monitor 与 FlowDebugPanel 消费。

## 节点族与编号

### 通用（common，9 枚）

- F01 **idaq-inject** — 定时触发 / inject；0入 1出；implemented-in-shared-crate
  - 源节点：四模式触发（不触发 / 每 N 秒分时 / 时段内每 N 分钟 / 指定时刻），对齐 Node-RED inject；props 多属性注入 / once 首发延迟
  - 配置键：name, props, payload, topic, schedule, repeat, crontab, once, onceDelay
- F02 **idaq-debug** — 调试输出 / debug；1入 0出；implemented-in-shared-crate
  - 把流经的消息输出到调试侧栏 / 运行时日志 / 节点状态（汇节点，无输出）；支持 msg 属性 / 完整消息 / JSONata 三种取值
  - 配置键：name, active, complete, tosidebar, console, tostatus, statusVal, targetType, statusType, expression
- F32 **complete** — 完成监听 / complete；0入 1出；passthrough-parity-placeholder
  - 捕获监听节点的完成事件并继续传递消息（对齐 Node-RED complete；本体恒等透传，事件路由收口在引擎层）
  - 配置键：name, scope
- F33 **idaq-catch** — 错误捕获 / catch；1入 1出；implemented-in-shared-crate
  - 捕获监听节点抛出的错误（采集失败/配置错误），输出 {error:{source,message}} 到告警流
  - 配置键：name, scope
- F34 **status** — 状态监听 / status；0入 1出；passthrough-parity-placeholder
  - 把画布节点的运行状态变化转成消息输出（对齐 Node-RED status；状态源 = 引擎 NodeStatus 广播）
  - 配置键：name, scope
- F35 **link in** — 链接输入 / link in；0入 1出；passthrough-parity-placeholder
  - 接收链接输出转投来的消息（跨视图连线的入口，可再连线到下游）
  - 配置键：name
- F36 **link call** — 链接调用 / link call；1入 1出；passthrough-parity-placeholder
  - 把消息转入对应链接输入起点的子流并等待返回后继续（对齐 Node-RED link call；目标 id 列表由 links 表达）
  - 配置键：name, links
- F37 **link out** — 链接输出 / link out；1入 0出；passthrough-parity-placeholder
  - 把消息发到跨视图的链接输入（parse 层折算连线；目标 id 列表由 links 表达）
  - 配置键：name, links
- F38 **comment** — 注释 / comment；0入 0出；passthrough-parity-placeholder
  - 画布排版说明节点，不参与消息流（无端口，纯视觉锚点）
  - 配置键：name, info

### 功能（function，11 枚）

- F05 **idaq-scale** — 缩放系数 / scale；1入 1出；implemented-in-shared-crate
  - 解析：按 系数×原值+偏移 换算工程量
  - 配置键：name, factor, offset, precision
- F06 **idaq-deadband** — 坏值/死区过滤 / deadband；1入 1出；implemented-in-shared-crate
  - 边缘自治：跳过超量程与微小抖动值
  - 配置键：name, min, max, deadband, dropInvalid
- F23 **function** — 自定义代码 / function；1入 1出；passthrough-parity-placeholder
  - 对消息执行自定义脚本后继续传递（对齐 Node-RED function；本体恒等透传，脚本执行后续接入引擎）
  - 配置键：name, func
- F24 **idaq-switch** — 条件分流 / switch；1入 1出；implemented-in-shared-crate
  - 按规则把消息路由到不同输出端口（==/!=/区间/包含/类型/空值/JSONata 表达式/else 兜底）；多输出对应多条规则
  - 配置键：name, rules, property, checkall
- F25 **idaq-change** — 规则改写 / change；1入 1出；implemented-in-shared-crate
  - 规则链改写消息：set 设置（支持 JSONata 表达式） / change 替换 / delete 删除 / move 移动，顺序执行
  - 配置键：name, rules
- F26 **idaq-range** — 量程映射 / range；1入 1出；implemented-in-shared-crate
  - 双端量程线性映射（原始值→工程量）；越界 clamp 夹取 / drop 丢弃 / roll 环形
  - 配置键：name, minin, maxin, minout, maxout, action, round, property
- F27 **template** — 消息模板 / template；1入 1出；passthrough-parity-placeholder
  - 按模板文本生成 msg.payload（对齐 Node-RED template；本体恒等透传，模板渲染后续接入引擎）
  - 配置键：name, template
- F28 **idaq-delay** — 延时/限流 / delay；1入 1出；implemented-in-shared-crate
  - 消息整形：固定延时后转发（delay）/ 令牌桶限流（rate，间隔内丢弃，按 topic 分桶）
  - 配置键：name, mode, timeout, rate, rateUnits, sepTopics
- F29 **trigger** — 触发器 / trigger；1入 1出；passthrough-parity-placeholder
  - 按间隔/重发规则主动产生消息（对齐 Node-RED trigger；本体恒等透传，触发调度后续接入引擎）
  - 配置键：name, interval
- F30 **exec** — 执行命令 / exec；1入 1出；passthrough-parity-placeholder
  - 运行系统命令并返回输出（对齐 Node-RED exec；本体恒等透传，命令执行与安全沙箱后续接入引擎）
  - 配置键：name, command
- F31 **idaq-rbe** — 变化上报 / filter；1入 1出；implemented-in-shared-crate
  - 报告异常即报：值变化才发（rbe）/ 变化超阈值才发（deadband 支持百分比）/ 恢复窄带内上报（narrowband）；按 topic 分桶互不干扰
  - 配置键：name, func, gap, property, sepTopics, inout

### 网络（network，13 枚）

- F03 **idaq-modbus-tcp-in** — Modbus TCP 轮询 / modbus in；0入 1出；implemented-in-shared-crate
  - 南向采集：按通道配置轮询从站寄存器（源节点）
  - 引用配置节点：idaq-channel-config
  - 配置键：name, channel, unitId, startAddress, quantity, pollInterval
- F04 **idaq-mqtt-in** — MQTT 订阅 / mqtt in；0入 1出；implemented-in-shared-crate
  - 南向下行：订阅 broker topic，把下行控制消息注入流程（源节点）
  - 引用配置节点：idaq-broker-config
  - 配置键：name, broker, topic, qos, pollInterval
- F07 **idaq-mqtt-out** — MQTT 上报 / mqtt out；1入 0出；implemented-in-shared-crate
  - 北向：把消息发布到 MQTT topic（汇节点）
  - 引用配置节点：idaq-broker-config
  - 配置键：name, broker, topic, qos, retain
- F08 **http in** — HTTP 入口 / http in；0入 1出；passthrough-parity-placeholder
  - 提供 HTTP 服务端点：独立网关进程按 url 真实监听，请求投进流程、由 http response 回包（对齐 Node-RED http in）
  - 配置键：name, url
- F09 **http response** — HTTP 响应 / http response；1入 0出；passthrough-parity-placeholder
  - 把消息作为 HTTP 响应回给请求方：状态码取 statusCode，独立网关进程按同 msg_id 认领回包（对齐 Node-RED http response）
  - 配置键：name, statusCode
- F10 **http request** — HTTP 请求 / http request；1入 1出；passthrough-parity-placeholder
  - 向远端发起 HTTP 请求并把响应转成消息（对齐 Node-RED http request；本体恒等透传，请求发起后续接入引擎）
  - 配置键：name, url, method
- F11 **websocket in** — WebSocket 接入 / websocket in；0入 1出；passthrough-parity-placeholder
  - 监听 WebSocket 连接收到的消息（对齐 Node-RED websocket in；本体恒等透传，连接监听后续接入引擎）
  - 配置键：name, url
- F12 **websocket out** — WebSocket 发送 / websocket out；1入 0出；passthrough-parity-placeholder
  - 把消息推送到 WebSocket 连接（对齐 Node-RED websocket out；本体恒等透传，推送后续接入引擎）
  - 配置键：name, url
- F13 **tcp in** — TCP 接入 / tcp in；0入 1出；passthrough-parity-placeholder
  - 从 TCP 连接读取数据流（对齐 Node-RED tcp in；本体恒等透传，TCP 客户端后续接入引擎）
  - 配置键：name, host, port
- F14 **tcp out** — TCP 发送 / tcp out；1入 0出；passthrough-parity-placeholder
  - 把消息写入 TCP 连接（对齐 Node-RED tcp out；本体恒等透传，TCP 客户端后续接入引擎）
  - 配置键：name, host, port
- F15 **tcp request** — TCP 请求 / tcp request；1入 1出；passthrough-parity-placeholder
  - 发起 TCP 请求-应答并把回复转成消息（对齐 Node-RED tcp request；本体恒等透传，后续接入引擎）
  - 配置键：name, host, port
- F16 **udp in** — UDP 接入 / udp in；0入 1出；passthrough-parity-placeholder
  - 监听 UDP 端口收到的数据报（对齐 Node-RED udp in；本体恒等透传，UDP 监听后续接入引擎）
  - 配置键：name, port
- F17 **udp out** — UDP 发送 / udp out；1入 0出；passthrough-parity-placeholder
  - 把消息作为 UDP 数据报发出（对齐 Node-RED udp out；本体恒等透传，UDP 发送后续接入引擎）
  - 配置键：name, host, port

### 数据源（datasource，11 枚）

- F51 **idaq-db-query** — 数据库查询 / db query；1入 1出；implemented-in-shared-crate
  - 按 SQL 查询数据库（参数走绑定不拼串），结果按 rows / first / count 折进 payload（一对一出消息）
  - 引用配置节点：idaq-db-config
  - 配置键：name, sql, params, timeout, maxRow, output
- F52 **idaq-db-write** — 数据库写入 / db write；1入 1出；implemented-in-shared-crate
  - 把消息（对象或对象数组）写成一条多值 INSERT；回执带写入行数与耗时，下游可判定到底写进去没有
  - 引用配置节点：idaq-db-config
  - 配置键：name, table, mode, fields, keyColumns, tsColumn, tsMode, tsValue, timeout, onError
- F53 **idaq-tsdb-write** — 时序库写入 / tsdb write；1入 1出；implemented-in-shared-crate
  - 把测点写成行协议或 ClickHouse 多值 INSERT，支持标签/字段模板、时间戳来源与精度
  - 引用配置节点：idaq-db-config
  - 配置键：name, protocol, measurement, tags, fields, tsMode, tsColumn, tsValue, precision, timeout, onError
- F54 **idaq-redis-cmd** — Redis 命令 / redis cmd；1入 1出；implemented-in-shared-crate
  - 执行白名单 Redis 命令；payload 原样保留，结果放 result/value，不打断下游链路
  - 引用配置节点：idaq-db-config
  - 配置键：name, command, key, valuePath, value, ttl, resultShape
- F55 **idaq-mongo-write** — 文档库写入 / mongo write；1入 1出；implemented-in-shared-crate
  - 把消息写成 MongoDB 文档，支持 insert/update/replace 与模板集合名
  - 引用配置节点：idaq-db-config
  - 配置键：name, collection, op, docTemplate, filterPath, upsert
- F56 **idaq-db-stream** — 库端订阅 / db stream；0入 1出；implemented-in-shared-crate
  - Redis Pub/Sub、Mongo Change Stream、pg-notify 或 SQL 轮询，作为流程自持数据源入口
  - 引用配置节点：idaq-db-config
  - 配置键：name, mode, channel, sql, pollMs, reconnectMs
- F57 **idaq-s3-put** — 对象存储写入 / s3 put；1入 1出；implemented-in-shared-crate
  - SigV4 上传对象；字符串按 UTF-8 写，对象/数组序列化为紧凑 JSON
  - 引用配置节点：idaq-db-config
  - 配置键：name, bucket, prefix, objectName, contentType, overwrite
- F58 **idaq-modbus-rtu-in** — Modbus RTU 采集 / modbus rtu in；0入 1出；implemented-in-shared-crate
  - 串口 RTU 轮询，输出与 Modbus TCP 同构；仅工程量换算留给下游
  - 配置键：name, port, baudRate, unitId, startAddress, count, period
- F59 **idaq-opc-ua-in** — OPC UA 订阅 / opc ua in；0入 1出；implemented-in-shared-crate
  - opc.tcp 明文订阅节点变化；一条消息一个节点值，失败如实报错进 catch
  - 配置键：name, endpoint, nodeIds, publishingMs, username, password
- F60 **idaq-snmp-get** — SNMP GET / snmp get；0入 1出；implemented-in-shared-crate
  - SNMP v1/v2c GET 轮询，自研 BER 编解码，不引入 OpenSSL 依赖
  - 配置键：name, host, port, community, version, oids, period
- F61 **idaq-kafka-out** — Kafka 上报 / kafka out；1入 0出；implemented-in-shared-crate
  - 真 Kafka 线协议生产消息，支持多 broker 引导、批次打包与 ack 档位
  - 引用配置节点：idaq-broker-config
  - 配置键：name, brokers, topic, keyPath, batchSize, acks, timeout

### 序列（sequence，4 枚）

- F18 **split** — 拆分 / split；1入 1出；passthrough-parity-placeholder
  - 把数组/字符串/对象按规则拆成多条消息逐条下发（对齐 Node-RED split；本体恒等透传，拆分逻辑后续接入引擎）
  - 配置键：name
- F19 **join** — 合并 / join；1入 1出；passthrough-parity-placeholder
  - 把多条消息按规则合并成一条（与 split 配对；对齐 Node-RED join；本体恒等透传，合并逻辑后续接入引擎）
  - 配置键：name
- F20 **sort** — 排序 / sort；1入 1出；passthrough-parity-placeholder
  - 对消息序列或数组按属性排序（对齐 Node-RED sort；本体恒等透传，排序逻辑后续接入引擎）
  - 配置键：name, target
- F21 **batch** — 分批 / batch；1入 1出；passthrough-parity-placeholder
  - 把连续消息按数量/时间窗/拼接规则分批（对齐 Node-RED batch；本体恒等透传，分批逻辑后续接入引擎）
  - 配置键：name, count

### 解析（parser，6 枚）

- F22 **idaq-parse-generic** — 通用帧解析 / parse；1入 1出；implemented-in-shared-crate
  - 解析：按帧识别（5 种）+ DataSchema 字段表把 hex 帧解析成 JSON；类型查表由 fieldSchema 数据驱动
  - 配置键：name, frameDetection, headerHex, trailerHex, delimiter, fixedDataLength, lengthFieldOffset, lengthFieldLength, byteOrder, schema, fieldSchema
- F39 **csv** — CSV 解析 / csv；1入 1出；passthrough-parity-placeholder
  - CSV 文本与 JSON 对象互转（对齐 Node-RED csv；本体恒等透传，CSV 编解码后续接入引擎）
  - 配置键：name
- F40 **html** — HTML 提取 / html；1入 1出；passthrough-parity-placeholder
  - 用 CSS 选择器从 HTML 文档提取内容（对齐 Node-RED html；本体恒等透传，选择器提取后续接入引擎）
  - 配置键：name, selector
- F41 **json** — JSON 解析 / json；1入 1出；passthrough-parity-placeholder
  - JSON 文本与 JS 对象互转（对齐 Node-RED json；本体恒等透传，JSON 编解码后续接入引擎）
  - 配置键：name
- F42 **xml** — XML 解析 / xml；1入 1出；passthrough-parity-placeholder
  - XML 文本与 JSON 对象互转（对齐 Node-RED xml；本体恒等透传，XML 编解码后续接入引擎）
  - 配置键：name
- F43 **yaml** — YAML 解析 / yaml；1入 1出；passthrough-parity-placeholder
  - YAML 文本与 JSON 对象互转（对齐 Node-RED yaml；本体恒等透传，YAML 编解码后续接入引擎）
  - 配置键：name

### 存储（storage，3 枚）

- F44 **file** — 写入文件 / write file；1入 1出；passthrough-parity-placeholder
  - 把 msg.payload 写入文件（对齐 Node-RED file；本体恒等透传，文件写入后续接入引擎）
  - 配置键：name, filename
- F45 **file in** — 读取文件 / read file；1入 1出；passthrough-parity-placeholder
  - 读取文件内容为字符串或 Buffer（对齐 Node-RED file in；本体恒等透传，文件读取后续接入引擎）
  - 配置键：name, filename
- F46 **watch** — 监视文件 / watch；0入 1出；passthrough-parity-placeholder
  - 监视文件/目录变化并触发消息（对齐 Node-RED watch；本体恒等透传，文件监视后续接入引擎）
  - 配置键：name, path

### 显示（display，7 枚）

- F47 **idaq-ui-value** — 数值卡片 / ui value；1入 0出；passthrough-parity-placeholder
  - 运行画面：把上游消息的指定字段显示为数值卡片（汇节点）
  - 配置键：name, title, field, unit, precision, min, max, panel, width, height
- F48 **idaq-ui-chart** — 实时曲线 / ui chart；1入 0出；passthrough-parity-placeholder
  - 运行画面：按上游消息字段绘制实时折线（汇节点）
  - 配置键：name, title, field, unit, points, min, max, panel, width, height
- F49 **idaq-ui-status** — 状态指示 / ui status；1入 0出；passthrough-parity-placeholder
  - 运行画面：按上游消息字段显示在线/离线等状态（汇节点）
  - 配置键：name, title, field, onValue, offValue, panel, size, width, height
- F50 **idaq-spatial-screen** — 空间大屏 / spatial screen；1入 0出；passthrough-parity-placeholder
  - 运行画面：把上游消息送进独立桌面大屏；配置真源是 gateway/screens/<id>.json，发布只出配置包不重编壳
  - 配置键：name, mode, topicPrefix, fullscreen, kiosk, fallback, refreshMs
- F62 **idaq-ui-table** — 画面表格 / ui table；1入 0出；passthrough-parity-placeholder
  - 把消息归一成运行画面可渲染的表格补丁，产出只进 NodeStatus.latest
  - 配置键：name, title, dataPath, columns, pageSize, emptyText
- F63 **idaq-ui-web** — 画面网页 / ui web；1入 0出；passthrough-parity-placeholder
  - 拼出运行画面 iframe 要加载的最终 URL，产出只进 NodeStatus.latest
  - 配置键：name, urlTemplate, params, refreshMs
- F64 **idaq-ui-event** — 画面事件 / ui event；0入 1出；passthrough-parity-placeholder
  - 画面 → 流程反向通道：flow_engine_emit 把点击/输入投进节点后从端口 0 下发
  - 配置键：name, component, eventType, topic, payloadTemplate

## 配置节点

- **idaq-channel-config**（采集通道）：host, port, timeout
- **idaq-broker-config**（MQTT Broker）：host, port, clientId
- **idaq-db-config**（数据库连接）：dbType, connectionMode, host, port, username, password, database, maxConns, acquireTimeoutMs, options

## JSONata 函数手册（表达式编辑器同源）

选 jsonata 类型时属性面板挂「编辑」按钮打开带手册的编辑器；78 个函数全部原生可用：69 标准 + Node-RED 4 个自定义函数 + 9 个数采网关专用函数（$tag/$setTag/$scale/$clamp/$deadband/$duration/$toNumber/$setFlowContext/$setGlobalContext）。

### 字符串

-  **$string**(arg) — 通过以下的类型转换规则将参数 *arg* 转换成字符串: - 字符串不转换。 -函数转换成空的字符串。 - JSON的值无法用数字表示所以用无限大或者NaN（非数）表示。 - 用 
-  **$length**(str) — 输出字符串 `str` 的字数。如果 `str` 不是字符串，抛出错误。
-  **$substring**(str, start[, length]) — 输出 `start` 位置后的的首次出现的包括 `str` 的子字符串。 如果 `length` 被指定，那么的字符串中将只包括前 `length` 个文字。如果 `start` 
-  **$substringBefore**(str, chars) — 输出’str’中首次出现的’chars’之前的子字符串，如果’str’中不包括’chars’则输出’str’。
-  **$substringAfter**(str, chars) — 输出 `str` 中首次出现的 `chars` 之后的子字符串，如果 `str` 中不包括 `chars` 则输出 `str` 。
-  **$uppercase**(str) — 将 `str` 中的所有字母变为大写后输出。
-  **$lowercase**(str) — 将’str’中的所有字母变为小写后输出。
-  **$trim**(str) — 将以下步骤应用于 `str` 来去除所有空白文字并实现标准化。 – 将全部tab制表符、回车键、换行字符用空白代替。 - 将连续的空白文字变成一个空白文字。 - 消除开头和末尾的空
-  **$contains**(str, pattern) — 字符串 `str` 和 `pattern` 匹配的话输出 `true` ，不匹配的情况下输出 `false` 。 不指定 `str` 的情况下(比如用一个参数调用本函数时)、将上下
-  **$split**(str[, separator][, limit]) — 将参数 `str` 分解成由子字符串组成的数组。 如果 `str` 不是字符串抛出错误。可以省略的参数 `separator` 中指定字符串 `str` 的分隔符。分隔符可以是文字
-  **$join**(array[, separator]) — 用可以省略的参数 `separator` 来把多个字符串连接。如果 `array` 不是字符串则抛出错误。 如果没有指定 `separator` ，则用空字符串来连接字符(即字符串
-  **$match**(str, pattern [, limit]) — 对字符串 `str` 使用正则表达式 `pattern` 并输出与 `str` 相匹配的部分信息。
-  **$replace**(str, pattern, replacement [, limit]) — 在字符串 `str` 中搜索 `pattern` 并用 `replacement` 来替换。 可选参数 `limit` 用来指定替换次数的上限。
-  **$pad**(string, width [, char]) — 根据需要，向字符串 `string` 的副本中填充文字使该字符串的字数达到 `width` 的绝对值并返回填充文字后的字符串。 如果 `width` 的值为正，则向字符串 `str
-  **$encodeUrlComponent**(str) — 通过用表示字符的UTF-8编码的一个，两个，三个或四个转义序列替换某些字符的每个实例，对统一资源定位符（URL）组件进行编码。 示例： `$encodeUrlComponent("
-  **$encodeUrl**(str) — 通过用表示字符的UTF-8编码的一个，两个，三个或四个转义序列替换某些字符的每个实例，对统一资源定位符（URL）进行编码。 示例： `$encodeUrl("https://moz
-  **$decodeUrlComponent**(str) — 解码以前由encodeUrlComponent创建的统一资源定位器（URL）组件。 示例： `$decodeUrlComponent("%3Fx%3Dtest")` => `"?x
-  **$decodeUrl**(str) — 解码先前由encodeUrl创建的统一资源定位符（URL）。 示例： `$decodeUrl("https://mozilla.org/?x=%D1%88%D0%B5%D0%BB%

### 数值

-  **$number**(arg) — 用下述的规则将参数 `arg` 转换为数值。: – 数值不做转换。 – 将字符串中合法的JSON数値表示转换成数値。 – 其他形式的值则抛出错误。
-  **$abs**(number) — 输出参数 `number` 的绝对值。
-  **$floor**(number) — 输出比 `number` 的值小的最大整数。
-  **$ceil**(number) — 输出比 `number` 的值大的最小整数。
-  **$round**(number [, precision]) — 输出四舍五入后的参数 `number` 。可省略的参数 `precision` 指定四舍五入后小数点下的位数。
-  **$power**(base, exponent) — 输出底数 `base` 的 `exponent` 次幂。
-  **$sqrt**(number) — 输出参数 `number` 的平方根。
-  **$random**() — 输出比0大，比1小的伪随机数。
-  **$formatNumber**(number, picture [, options]) — 将 `number` 转换成具有 `picture` 所指定的数值格式的字符串。 此函数的功能与XPath F&O 3.1规格中定义的XPath/XQuery函数的fn:forma
-  **$formatBase**(number [, radix]) — 将 `number` 变换为以参数 `radix` 的值为基数形式的字符串。如果不指定 `radix` 的值，则默认基数为10。指定的 `radix` 值必须在2～36之间，否则抛
-  **$formatInteger**(number, picture) — 将“数字”转换为字符串，并将其格式化为“图片”字符串指定的整数表示形式。图片字符串参数定义了数字的格式，并具有与XPath F&O 3.1 规范中的fn：format-intege
-  **$parseInteger**(string, picture) — 使用“图片”字符串指定的格式将“字符串”参数的内容解析为整数（作为JSON数字）。图片字符串参数与$formatInteger格式相同。.

### 聚合

-  **$sum**(array) — 输出数组 `array` 的总和。如果 `array` 不是数值则抛出错误。
-  **$max**(array) — 输出数组 `array` 的最大值。如果 `array` 不是数值则抛出错误。
-  **$min**(array) — 输出数组 `array` 的最小值。如果 `array` 不是数值则抛出错误。。
-  **$average**(array) — 输出数组 `array` 的平均数。如果 `array` 不是数值则抛出错误。。

### 数组

-  **$append**(array, array) — 将两个数组连接。
-  **$sort**(array [, function]) — 输出排序后的数组 `array` 。 如果使用了比较函数 `function` ，则下述两个参数需要被指定。 `function(left, right)` 该比较函数是为了比较`
-  **$reverse**(array) — 输出倒序后的数组 `array` 。
-  **$shuffle**(array) — 输出随机排序后的数组 `array` 。
-  **$zip**(array, ...) — 将数组中的值按索引顺序打包后输出。
-  **$distinct**(array) — 返回一个数组，其中重复的值已从 `数组` 中删除
-  **$single**(array, function) — 返回满足参数function谓语的array参数中的唯一值 (比如：传递值时，函数返回布尔值“true”)。如果匹配值的数量不唯一时，则抛出异常。 应在以下签名中提供函数： `fu

### 对象

-  **$keys**(object) — 输出由对象内的键组成的数组。如果参数是对象的数组则输出由所有对象中的键去重后组成的队列。
-  **$lookup**(object, key) — 输出对象中与参数 `key` 对应的值。如果第一个参数 `object` 是数组，那么数组中所有的对象都将被搜索并输出这些对象中与参数 `key` 对应的值。
-  **$spread**(object) — 将对象中的键值对分隔成每个要素中只含有一个键值对的数组。如果参数 `object` 是数组，那么返回值的数组中包含所有对象中的键值对。
-  **$merge**(array&lt;object&gt;) — 将输入数组 `objects` 中所有的键值对合并到一个 `object` 中并返回。如果输入数组的要素中含有重复的键，则返回的 `object` 中将只包含数组中最后出现要素的值
-  **$sift**(object, function) — 输出参数 `object` 中符合 `function` 的键值对。 `function` 必须含有下述参数。 `function(value [, key [, object]]
-  **$each**(object, function) — 将函数 `function` 应用于 `object` 中的所有键值对并输出由所有返回值组成的数组。
-  **$map**(array, function) — 将函数 `function` 应用于数组 `array` 中所有的值并输出由返回值组成的数组。 `function` 中必须含有下述参数。 `function(value [, i
-  **$filter**(array, function) — 输出数组 `array` 中符合函数 `function` 条件的值组成的数组。 `function` 必须包括下述参数。 `function(value [, index [, 
-  **$reduce**(array, function [, init]) — 将 `function` 依次应用于数组中的各要素值。 其中，前一个要素值的计算结果将参与到下一次的函数运算中。。 函数 `function` 接受两个参数并作为中缀表示法中的操作

### 布尔/判断

-  **$boolean**(arg) — 用下述规则将数据转换成布尔值。: - 不转换布尔值 `Boolean` 。 – 将空的字符串 `string` 转换为 `false` – 将不为空的字符串 `string` 转换
-  **$not**(arg) — 输出做取反运算后的布尔值。首先将 `arg` 转换为布尔值。
-  **$exists**(arg) — 如果算式 `arg` 的值存在则输出 `true` 。如果算式的值不存在(比如指向不存在区域的引用)则输出 `false` 。
-  **$count**(array) — 输出数组中的元素数。
-  **$type**(value) — 以字符串形式返回 `值` 的类型。 如果该 `值` 未定义，则将返回 `未定义`

### 日期时间

-  **$now**() — 生成ISO 8601互換格式的时刻，并作为字符串输出。
-  **$millis**() — 返回从UNIX时间 (1970年1月1日 UTC/GMT的午夜）开始到现在的毫秒数。在同一个表达式的测试中所有对 `$millis()` 的调用将会返回相同的值。
-  **$fromMillis**(number) — 将表示从UNIX时间 (1970年1月1日 UTC/GMT的午夜）开始到现在的毫秒数的数值转换成ISO 8601形式时间戳的字符串。
-  **$toMillis**(timestamp) — 将ISO 8601格式的字符串 `timestamp` 转换为从UNIX时间 (1970年1月1日 UTC/GMT的午夜）开始到现在的毫秒数。如果该字符串的格式不正确，则抛出错误。
-  **$moment**([input[, format]]) — 日期对象（对齐 Node-RED moment.js）：无参=当前时刻；可传毫秒时间戳、ISO8601 串或自定格式。返回对象可链式调用 format('YYYY-MM-DD') 

### 上下文/环境

-  **$flowContext**(path) — 读取本流程的流上下文属性（按 flow_id 隔离，change 节点 set flow.x 写入）。路径用点号如 flowCount；未命中返回空串。
-  **$globalContext**(path) — 读取全局上下文属性（进程级，所有流程共享；change 节点 set global.x 写入）。点号路径；未命中返回空串。
-  **$env**(name) — 返回进程环境变量的值（对齐 Node-RED 自定义函数）；变量未设置返回空串。

### 其它

-  **$base64encode**(string) — 将ASCII格式的字符串转换为Base 64格式。将字符串中的文字视作二进制形式的数据处理。包含URI编码在内的字符串文字必须在0x00到0xFF的范围内，否则不会被支持。
-  **$base64decode**(string) — 用UTF-8代码页将Base 64形式二进制值转换为字符串。
-  **$eval**(expr [, context]) — 使用当前上下文来作为评估依据，分析并评估字符串 `expr` ，其中包含文字JSON或JSONata表达式。
-  **$error**([str]) — 引发错误并显示一条消息。 可选的 `str` 将替代$error()函数评估的默认消息。
-  **$assert**(arg, str) — 如果 `arg` 为真，则该函数返回。 如果`arg`为假，则抛出带有`str`的异常作为异常消息。
-  **$clone**(value) — 安全克隆对象.

### 数采网关

-  **$tag**(path) — 读取实时点位快照（采集节点 / $setTag 写入，进程级共享）。路径用点号如 device.temp；未采集到返回 null。
-  **$setTag**(path, value) — 写入实时点位快照并返回该值。写入后同流程任意节点的 $tag(path) 都能读到，用于把计算结果回写点位。
-  **$scale**(x, inMin, inMax, outMin, outMax) — 线性量程变换：out = (x-inMin)/(inMax-inMin)*(outMax-outMin)+outMin。典型：4-20mA → 0-100 用 $scale(x,4
-  **$clamp**(x, min, max) — 限幅：把 x 限制在 [min,max] 内；min>max 时自动交换。超出范围返回边界值。
-  **$deadband**(value, prev, band[, returnBool]) — 变化死区：变化量未超过 band 时保持 prev（抑制抖动），超过则返回 value。第四参传 true 时改返回是否越过死区的布尔值。
-  **$duration**(string | number) — 时长转毫秒：支持 "1h30m" / "15s" / "250ms" 等连续单位（ms/s/m/h/d/w），纯数字按毫秒。典型：$duration('5m') = 300000，
-  **$toNumber**(x[, default]) — 容错数值转换：数字直出、字符串解析；解析失败返回 default（默认 0），不会抛错中断流程。
-  **$setFlowContext**(path, value) — 写入本流程上下文并返回该值（Node-RED 的 $flowContext 只能读，我们可写）。写入后本流程 $flowContext(path) 立即可读，跨流程隔离。
-  **$setGlobalContext**(path, value) — 写入全局上下文并返回该值（进程级、所有流程共享）。写入后 $globalContext(path) 立即可读。

## 动作面（网关相关）

- **flow_catalog** [网关流程] — 能力组件目录六族全量自描述（含 configSchema、默认配置、端口数、全局配置节点）。外部 AI 编排流程前先调它，别猜 type 和字段名。只读。；sideEffect=read
- **flow_list** [网关流程] — 列出全部视图的流程概况：活动视图、每视图实例节点/配置节点数、全局配置节点数。只读。；sideEffect=read
- **flow_group_lock** [网关流程] — 软锁分组：只防误删/误解散/成员变更，不防拖动、改名、改色、整组启停与布局。锁定状态写进 flows.json 的 group 节点，成品黑盒下第三方 AI 可读写。；sideEffect=write
- **screen_list** [空间大屏] — 列出绑定工程目录 gateway/screens/index.json 中的全部大屏。只读；黑盒成品下 AI 据此发现可编辑的屏幕。；sideEffect=read
- **screen_get** [空间大屏] — 回读 gateway/screens/<id>.json 完整 profile（画布/图层/组件/绑定/数据源/运行与发布参数）。改屏前必须先回读，禁止凭记忆下笔。；sideEffect=read
- **screen_set** [空间大屏] — 整份写入/新建屏幕 profile，并同步登记 index.json。id 以 screenId 为准；未提供的字段由 normalize 回落默认。host 编排写盘，禁进装配批。；sideEffect=write
- **screen_patch** [空间大屏] — 增量修改屏幕 profile：对象递归合并、数组整体替换，id 不可改写。AI 辅助设计大屏时优先用本动作，避免整份覆盖误伤。；sideEffect=write
- **screen_preview** [空间大屏] — P0 结构化预览：回读 profile 并给画布尺寸与组件/绑定计数。P1 接通用桌面壳像素预览；当前绝不假装已截到真实大屏。；sideEffect=read
- **screen_publish** [空间大屏] — 发布大屏：只生成 dist/screens/<id>/ 配置包、launcher 描述符与 build-history 镜像，绝不调用 cargo tauri build。桌面壳只编译一次。；sideEffect=write
- **flow_get** [网关流程] — 读指定视图（缺省活动视图）的 FlowNodeDef[] 全量：id/type/z/坐标/wires/configSchema 字段原样返回。外部 AI 改流程前必须先回读，禁止凭记忆下笔。；sideEffect=read
- **flow_add_node** [网关流程] — 按能力 type 或 typeNo 在流程视图新增节点（流程节点编号是独立命名空间，先 flow_catalog 反查）：配置键按 configSchema 白名单裁决，越界键丢弃并回 droppedKeys；wires 按输出端口数初始化为空。写流程 IR，禁进 plan_apply。；sideEffect=write
- **flow_update_node** [网关流程] — 更新流程节点：仅接受 name/x/y/wires 与该 type 的 configSchema 键，其余丢弃并点名；先 flow_get 再提交，避免整包覆盖丢字段。写流程 IR，禁进 plan_apply。；sideEffect=write
- **flow_remove_node** [网关流程] — 删除流程节点，并同步清掉所有指向它的 wires（不留悬空线）。写流程 IR，禁进 plan_apply。；sideEffect=write
- **flow_connect** [网关流程] — 把 source 的指定输出端口连到 target；重复连线不追加。两端必须存在。写流程 IR，禁进 plan_apply。；sideEffect=write
- **flow_disconnect** [网关流程] — 断开 source 指定输出端口到 target 的连线；端口保留空数组（不改其他端口）。写流程 IR，禁进 plan_apply。；sideEffect=write
- **flow_validate** [网关流程] — 把当前流程交给 Rust Flow Engine 做结构闸（id/type/wires/subflow/配置节点不可路由），返回逐条 defects 与 valid。host 编排异步 invoke，禁进 plan_apply。；sideEffect=read
- **flow_deploy** [网关流程] — 把当前流程部署为 Rust Tokio 任务图：配置变更只重启对应节点、连线变更走共享路由表热更新。未实现的协议节点透传+告警，不假装采集成功。host 编排，禁进 plan_apply。；sideEffect=write
- **gateway_build_runtime** [网关流程] — 编译网关运行时：在当前场景绑定的网关工程跑 cargo build --release --manifest-path backend/Cargo.toml，产出可脱离桌面壳、独立部署到边缘/云端的守护进程二进制。与 Node-RED 的 JS 解释执行相反，每个网关是一个编译出的独立进程，工程内每个流程再启一个独立引擎实例互不串台。target 为可选交叉编译目标 triple（每平台各编一次，需 rustup target add）。host 编排，禁进 plan_apply。；sideEffect=write
- **gateway_runtime_start** [网关流程] — 启动编译出的独立网关守护进程（axum 服务，监听 127.0.0.1:8084）：进程由宿主持有 Child 句柄，宿主退出/点停时回收，重复启动幂等。与编译、debug 面板「独立进程」数据源构成编译→启动→调试闭环。binaryPath 省略时从当前场景绑定工程解析产物。host 编排，禁进 plan_apply。；sideEffect=write
- **gateway_runtime_stop** [网关流程] — 停止独立网关守护进程：kill 并回收宿主持有的子进程句柄，未启动返回 false。与 gateway_runtime_start 成对，用户按钮，AI 不代点发布类动作时遵守。host 编排，禁进 plan_apply。；sideEffect=write
- **gateway_runtime_status** [网关流程] — 查询独立网关守护进程子进程是否存活（try_wait，已退出顺手回收句柄）：这是进程级状态，不等于 8084 HTTP 控制面就绪；后者由调试面板在线点或 /health 探测判定。host 编排，禁进 plan_apply。；sideEffect=read
- **github_config_read** [网关流程] — 读当前网关的 GitHub 发布配置（仓库 owner/repo、分支、Actions 开关、tag 发布开关）与双通道产物约定：测试版=push/PR 的 artifact（名带 TEST-<run号>），正式版=v* tag 的 Release（tag 名即版本），产物拉到工程根 releases/<通道>/<版本>/。第三方 AI 冷启动先调它，知道这个网关绑了哪个仓库、配置从哪读、产物怎么分。只读、不改任何东西。host 编排，禁进 plan_apply。；sideEffect=read
- **github_artifacts_list** [网关流程] — 列出 GitHub Actions 双通道可拉取产物（只读元数据、不下载文件）：channel=test 列最近成功 push/PR run 的 artifact（名带 TEST-，下载需 token）；channel=release 列最近 Release 的 assets（公开库免 token）。按版本+平台分组回包，每个产物带 id/平台/大小/时间/来源，供 github_artifacts_pull 按版本或 id 拉取。token 由前端本机注入，第三方 AI 不接触。host 编排，禁进 plan_apply。；sideEffect=read
- **github_artifacts_pull** [网关流程] — 把指定版本产物从 GitHub 拉到工程根 releases/<channel>/<version>/<platform>/ 集中管理：下载→解两层包（GitHub 把 tar.gz 又包成 zip）→写 manifest.json 去重（已拉过跳过）。ids 省略＝拉该版本全部平台产物。token 由前端从本机 localStorage 注入（第三方 AI 不传也不接触），测试版 artifact 要求本机有 token（GitHub 硬限制），正式版 Release 公开库可免。拉取是用户按钮动作，AI 不代点构建/发布类动作的红线不变；本动作只取回已编译产物，不触发编译。host 编排，禁进 plan_apply。；sideEffect=write
- **flow_probe** [网关流程] — 联通探针：向指定节点投一条测试消息并回读该节点进出样本（最近 20 条），用于验证采集→解析→显示链路是否真通。host 编排，禁进 plan_apply。；sideEffect=write
- **flow_monitor** [网关流程] — 回读运行观测：默认只返回 to 命中当前视图 idaq-ui-* 显示节点的画面样本（画面按 wires 绑定）；source=capture 时回读 debug 节点捕获的调试消息（可按 nodeId 过滤），与调试面板同源。host 编排，禁进 plan_apply。；sideEffect=read
- **flow_export** [网关流程] — 导出当前全部流程为网关工程落盘候选（gateway/flows.json，Flow JSON 与编辑器 store 同一份数据契约）。只算不写：真正落盘走发布链路统一冲突预检。前端同步只读，禁进 plan_apply。；sideEffect=read
- **flow_exported_read** [网关流程] — 回读网关工程盘上 gateway/flows.json（编辑器发布写入的流程镜像），供 AI 校对编辑器真源与工程镜像一致。host 编排读盘，禁进 plan_apply。；sideEffect=read
- **config_get** [网关流程] — 回读网关工程盘上 gateway/editor-config.json（视口缩放/平移、网格间距、右下角缩略图开关）。成品黑盒下第三方 AI 据此理解画布视觉状态；host 编排读盘，禁进 plan_apply。；sideEffect=read
- **config_set** [网关流程] — 写入 gateway/editor-config.json（视口 viewports 按容器 id 分键、grid.gap、ui.minimapVisible），未提供的字段保留原值；写后编辑器自动回灌画布。host 编排写盘，禁进 plan_apply。；sideEffect=write
- **flow_group_create** [网关流程] — 把同一视图、同一父组的节点打成一个视觉分组（视图内逻辑子系统，不封装接口、不同于子流程）。写入 flows.json 的 group 节点与子节点 g 归属；组框自动包围，整组可拖、可停。；sideEffect=write
- **flow_group_ungroup** [网关流程] — 解散分组：子节点上提父组或取消 g，节点与连线本身保留。；sideEffect=write
- **flow_group_layout** [网关流程] — 把组内节点按网格重排，组框按实测尺寸自动重算；不改变连线与业务配置。；sideEffect=write
- **flow_group_disable** [网关流程] — 整组启停：d 属性传播到全部后代节点，再调一次按各节点原状恢复。用于临时停用一整块业务逻辑。；sideEffect=write
- **app_get** [网关壳] — 读当前场景的网关壳草稿（与右栏「网关壳」页签回显同一来源 draftFromApp）。只读、无副作用。；sideEffect=read
- **app_update** [网关壳] — 写网关壳：与面板「应用」按钮同一物化（appFromDraft＋画布原生件权限并集）、同一校验（validateApp）、同一持久化口；写前自动检查点。发布/构建仍是用户按钮。两种形态二选一：draft:{…} 包，或把 draft 字段整份平铺在 args 顶层。；sideEffect=write
- **flow_jsonata_eval** [网关流程] — JSONata 表达式试算：对给定 msg 求值并返回结果（Rust 就地应答、引擎同一真源）。78 个函数全可用——65 个 JSONata 标准 + 4 个 Node-RED 自定义（$env/$flowContext/$globalContext/$moment）+ 9 个数采专用（$tag/$setTag/$scale/$clamp/$deadband/$duration/$toNumber/$setFlowContext/$setGlobalContext）。$set* 类会写进程内上下文（不落盘），恰好需要时可用。外部 AI 写表达式前可调此验证。；sideEffect=read
- **flow_context** [网关流程] — 运行时上下文读写：scope=global/flow/tag/env，op=list/set/delete（Rust 就地应答，走引擎 context 真源）。让外部 AI 能查/写 flow/global 上下文与环境变量——inject 的 vt=flow/global/env 与 JSONata 的 $flowContext/$globalContext/$env/$tag 都读这里。set 落进程内（不落盘，重启需重设）。；sideEffect=write

## 真源边界

- `gateway/flows.json`：流程拓扑与节点配置的唯一真源；发布由 SceneDSL.flows 写出。
- `gateway/editor-config.json`：视口/网格/缩略图开关镜像；config_get/config_set 读写。
- `gateway/screens/<id>.json`：空间大屏 profile 文件真源；screen_* 读写。
- `scenes 表`：场景与 SceneDSL 真源；scene_* / scene_patch 冷启动读写。
- `screen_scenes 表`：gateway/screens 文件库镜像副本；studio_* 只读写副本。
