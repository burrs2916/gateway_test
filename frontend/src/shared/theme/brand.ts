/**
 * idaq-craft 品牌设计令牌 —— 全站唯一权威来源。
 * 品牌叙事：idaq-craft = 把协议文档、采集能力与边缘运行时装配成可确权、可部署的智能数采网关。
 * 视觉取「石墨工作台 + 冷蓝数据流」意象（2026-12-12 改版，用户拍板 A 石墨冷蓝方向）：
 *   - 石墨 slate = 中性、克制的工作台底色（去掉旧版偏绿的冷味）
 *   - 冷蓝 blue   = 南向汇聚 / 网关通道 / 北向上报的数据流主色
 *   - 紫 violet   = 智能体协作者的强调色，与主色区分
 *   - 信号琥珀 amber = AI 候选、确权闸门与关键动作
 *
 * 兼容说明：属性名沿用旧底座的 ember / ice / brass / steel 以杜绝引用面改动；
 * 取值已整体切换为石墨冷蓝主题，禁止再把它们读成旧语义（青绿/锻造炉火）。
 *
 * 注意：本文件只承载「应用自身」的品牌令牌。
 * SceneDSL 生成站点所用的主题令牌（themeComplete / themeVars 的 brand.primary 家族）
 * 属于用户内容，不得从这里取值，也不得反向覆盖。
 */
export const brand = {
  /** 品牌渐变：冷蓝由亮到深（用于主按钮、关键动作、Pro 标记） */
  gradient: 'linear-gradient(135deg, #7EA6F5 0%, #4F7FE0 100%)',
  gradientHover: 'linear-gradient(135deg, #9DBDF8 0%, #5B8DEF 100%)',
  /** 辉光：用于高亮/选中/关键行动 */
  glow: '0 0 24px rgba(91, 141, 239, 0.35)',
  /** 落在冷蓝渐变面上的文字颜色（渐变偏深，白字对比度足够） */
  onPrimary: '#FFFFFF',

  /**
   * 冷蓝（主色阶）：数据汇聚 → 网关核心 → 北向出口。
   * 400 是暗色主题的主色，700 是亮色主题的主色。
   */
  ember50: '#EEF3FF',
  ember100: '#DCE7FE',
  ember200: '#BFD3FC',
  ember300: '#93B4F8',
  ember400: '#5B8DEF',
  ember500: '#4F7FE0',
  ember600: '#3B6FD4',
  ember700: '#2C55AB',
  ember800: '#24458A',
  ember900: '#1E3A6E',

  /** 智能紫（北向连接 / 强调）：比中性阶更亮，才读得出「强调」 */
  ice300: '#C4B5FD',
  ice400: '#A78BFA',
  ice500: '#8B5CF6',
  ice600: '#7C3AED',
  ice700: '#6D28D9',

  /** 智能体（AI 协作者）子品牌靛 —— 与主色区分，标识"AI 赋能"，全站统一引用避免散写 */
  agent: '#A78BFA',
  agentHover: '#C4B5FD',
  agentSoft: 'rgba(167, 139, 250, 0.14)',

  /** 信号琥珀（AI 候选 / 确权闸门 / 完成里程碑强调） */
  brass200: '#FDE68A',
  brass300: '#FCD34D',
  brass400: '#FBBF24',
  brass500: '#F59E0B',
  brass600: '#D97706',
  brass700: '#B45309',

  /** 石墨中性阶（50 最亮 → 900 最暗），UI 面板与文字层级的基础台阶 */
  steel50: '#E7EAF0',
  steel100: '#C7CCD8',
  steel200: '#9AA2B1',
  steel300: '#727C8E',
  steel400: '#525C6E',
  steel500: '#363F50',
  steel600: '#242B39',
  steel700: '#1C2230',
  steel800: '#151922',
  steel900: '#0B0D12',

  /** 暗色 / 亮色语义角色 */
  dark: {
    primary: '#5B8DEF',
    primaryLight: '#93B4F8',
    primaryDark: '#3B6FD4',
    /** 冷蓝主色面上的文字：白字 */
    onPrimary: '#FFFFFF',
    accent: '#A78BFA',
    secondary: '#F59E0B',
    success: '#4ADE80',
    warning: '#FBBF24',
    error: '#F87171',
    info: '#60A5FA',
    /** 工作台最外层底色（石墨暗场） */
    background: '#0B0D12',
    /** 面板/卡片底色 */
    paper: '#151922',
    elevated: '#1C2230',
    text: '#E7EAF0',
    textSecondary: '#8B93A5',
    divider: 'rgba(231, 234, 240, 0.09)',
    border: 'rgba(91, 141, 239, 0.20)',
    selectionBg: 'rgba(91, 141, 239, 0.24)',
    hoverBg: 'rgba(231, 234, 240, 0.05)',
    selectedBg: 'rgba(91, 141, 239, 0.14)',
  },
  light: {
    primary: '#2C55AB',
    primaryLight: '#3B6FD4',
    primaryDark: '#24458A',
    /** 亮色主题主色偏深，按钮上的文字用白 */
    onPrimary: '#FFFFFF',
    accent: '#6D28D9',
    secondary: '#B45309',
    success: '#15803D',
    warning: '#B45309',
    error: '#BE123C',
    info: '#1D4ED8',
    /** 偏冷的石墨雾白，避免暖白与冷蓝打架 */
    background: '#F5F7FB',
    paper: '#FFFFFF',
    elevated: '#FFFFFF',
    text: '#141824',
    textSecondary: '#525C6E',
    divider: 'rgba(20, 24, 36, 0.10)',
    border: 'rgba(44, 85, 171, 0.18)',
    selectionBg: 'rgba(91, 141, 239, 0.20)',
    hoverBg: 'rgba(44, 85, 171, 0.06)',
    selectedBg: 'rgba(91, 141, 239, 0.12)',
  },
};
