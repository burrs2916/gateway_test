/** 公开出口（src/entities/node）：节点实体：能力目录 / 家族 / 图标 / 尺寸 / 节点外观 / 属性视图。外部只从切片根导入，不深挖 model/ 与 ui/。 */
export * from "./model/catalog";
export * from "./model/families";
export * from "./model/icons";
export * from "./model/sizing";
export * from "./ui/CapabilityNode";
export * from "./ui/PropertyView";
