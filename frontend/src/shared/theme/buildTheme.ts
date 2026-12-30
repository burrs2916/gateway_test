/**
 * theme/buildTheme.ts — 应用主题（暗/亮）单一真源（2026-12-29）。
 *
 * 从 AppTheme.tsx 抽出的纯函数：只依赖 brand 调色板，不依赖任何 store。
 * 编辑器窗口与网关运行时控制台（runtime/console）共用同一个 buildTheme，
 * 保证画布节点选中的 primary 描边、分组标题底色、阴影层级、字体在两边完全一致。
 */
import { createTheme } from '@mui/material/styles';
import { brand } from './brand';

const darkPalette = {
  mode: 'dark' as const,
  primary: {
    main: brand.dark.primary,
    light: brand.dark.primaryLight,
    dark: brand.dark.primaryDark,
    contrastText: brand.dark.onPrimary,
  },
  secondary: {
    main: brand.dark.secondary,
    light: brand.brass400,
    dark: brand.brass600,
    contrastText: '#FFFFFF',
  },
  success: { main: brand.dark.success },
  warning: { main: brand.dark.warning },
  error: { main: brand.dark.error },
  info: { main: brand.dark.info },
  background: { default: brand.dark.background, paper: brand.dark.paper },
  text: { primary: brand.dark.text, secondary: brand.dark.textSecondary },
  divider: brand.dark.divider,
};

const lightPalette = {
  mode: 'light' as const,
  primary: {
    main: brand.light.primary,
    light: brand.light.primaryLight,
    dark: brand.light.primaryDark,
    contrastText: brand.light.onPrimary,
  },
  secondary: {
    main: brand.light.secondary,
    light: brand.brass500,
    dark: brand.brass700,
    contrastText: '#FFFFFF',
  },
  success: { main: brand.light.success },
  warning: { main: brand.light.warning },
  error: { main: brand.light.error },
  info: { main: brand.light.info },
  background: { default: brand.light.background, paper: brand.light.paper },
  text: { primary: brand.light.text, secondary: brand.light.textSecondary },
  divider: brand.light.divider,
};

export function buildTheme(mode: 'dark' | 'light') {
  const palette = mode === 'dark' ? darkPalette : lightPalette;
  const isDark = mode === 'dark';
  const t = isDark ? brand.dark : brand.light;

  return createTheme({
    palette,
    typography: {
      fontFamily: '"Inter", "SF Pro Display", "PingFang SC", "Microsoft YaHei", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
      h6: { fontWeight: 600, letterSpacing: '0.02em' },
      subtitle2: { fontWeight: 600 },
      button: { letterSpacing: '0.01em' },
    },
    // 网关工作台是密集界面，圆角收一档，读起来更「设备化」
    shape: { borderRadius: 8 },
    components: {
      MuiCssBaseline: {
        styleOverrides: {
          body: {
            // 工作台环境光：左侧数据汇聚青 + 右下北向接口蓝
            background: isDark
              ? `radial-gradient(1100px 560px at 18% -8%, rgba(91,141,239,0.12), transparent 60%),
                 radial-gradient(900px 480px at 92% 108%, rgba(56,189,248,0.08), transparent 60%),
                 ${t.background}`
              : `radial-gradient(1100px 560px at 18% -8%, rgba(91,141,239,0.07), transparent 60%),
                 radial-gradient(900px 480px at 92% 108%, rgba(2,132,199,0.05), transparent 60%),
                 ${t.background}`,
            backgroundAttachment: 'fixed',
          },
          '*::-webkit-scrollbar': { width: 10, height: 10 },
          '*::-webkit-scrollbar-track': { background: 'transparent' },
          '*::-webkit-scrollbar-thumb': {
            background: isDark ? 'rgba(91,141,239,0.30)' : 'rgba(44,85,171,0.24)',
            borderRadius: 6,
            border: '2px solid transparent',
            backgroundClip: 'content-box',
          },
          '*::-webkit-scrollbar-thumb:hover': {
            background: isDark ? 'rgba(147,180,248,0.5)' : 'rgba(44,85,171,0.44)',
            border: '2px solid transparent',
            backgroundClip: 'content-box',
          },
          '*::-webkit-scrollbar-corner': { background: 'transparent' },
          '::selection': {
            background: isDark ? 'rgba(91,141,239,0.36)' : 'rgba(91,141,239,0.24)',
          },
          ':focus-visible': {
            outline: isDark ? '2px solid rgba(147,180,248,0.62)' : '2px solid rgba(44,85,171,0.58)',
            outlineOffset: 1,
          },
        },
      },
      MuiAppBar: {
        styleOverrides: {
          root: {
            backgroundImage: isDark
              ? 'linear-gradient(135deg, #1C2230 0%, #0B0D12 100%)'
              : 'linear-gradient(135deg, #ffffff 0%, #F4F8F8 100%)',
            borderBottom: isDark
              ? '1px solid rgba(20, 184, 166, 0.18)'
              : '1px solid rgba(15, 118, 110, 0.14)',
            boxShadow: isDark
              ? '0 1px 4px rgba(0,0,0,0.55)'
              : '0 1px 4px rgba(11,31,36,0.10)',
            color: t.text,
          },
        },
      },
      MuiDrawer: {
        styleOverrides: {
          paper: {
            backgroundColor: isDark ? brand.steel900 : palette.background.default,
            borderRight: isDark
              ? '1px solid rgba(20, 184, 166, 0.12)'
              : '1px solid rgba(15, 118, 110, 0.10)',
          },
        },
      },
      MuiListItemButton: {
        styleOverrides: {
          root: {
            borderRadius: 8,
            mx: 1,
            mb: 0.25,
            '&.Mui-selected': {
              backgroundColor: t.selectedBg,
              boxShadow: isDark
                ? 'inset 0 0 0 1px rgba(147,180,248,0.28)'
                : 'inset 0 0 0 1px rgba(44,85,171,0.20)',
              '&:hover': {
                backgroundColor: isDark ? 'rgba(91,141,239,0.22)' : 'rgba(44,85,171,0.14)',
              },
            },
            '&:hover': { backgroundColor: t.hoverBg },
          },
        },
      },
      MuiButton: {
        styleOverrides: {
          root: {
            textTransform: 'none',
            fontWeight: 500,
            // 主行动按钮 = 边缘青渐变：亮面渐变配深墨字，是全站最强的「采集通道」信号。
            // MUI v9 不再生成 containedPrimary 类，改为 contained + colorPrimary 组合。
            '&.MuiButton-contained.MuiButton-colorPrimary, &.MuiButton-containedPrimary': {
              background: brand.gradient,
              color: brand.onPrimary,
              boxShadow: 'none',
              '&:hover': {
                background: brand.gradientHover,
                boxShadow: isDark
                  ? '0 2px 10px rgba(91,141,239,0.34)'
                  : '0 2px 10px rgba(44,85,171,0.26)',
              },
              // 禁用态必须真的灰：上面用 background 简写写死了渐变，会盖掉 MUI 的 disabled 底色，
              // 结果按钮 disabled 了却还是亮蓝，用户以为能点（如缺 token 的「拉取」）。
              '&.Mui-disabled': {
                background: isDark ? 'rgba(255,255,255,0.12)' : 'rgba(0,0,0,0.12)',
                color: isDark ? 'rgba(255,255,255,0.38)' : 'rgba(0,0,0,0.26)',
                boxShadow: 'none',
              },
            },
          },
        },
      },
      MuiChip: {
        styleOverrides: {
          root: { fontWeight: 500 },
        },
      },
      MuiFormLabel: {
        styleOverrides: {
          asterisk: { color: brand.ember400, fontSize: '0.85em' },
        },
      },
      MuiPaper: {
        styleOverrides: {
          root: { backgroundImage: 'none' },
        },
      },
      MuiDialog: {
        styleOverrides: {
          paper: {
            backgroundColor: palette.background.paper,
            border: isDark
              ? '1px solid rgba(91,141,239,0.22)'
              : '1px solid rgba(44,85,171,0.17)',
          },
        },
      },
      MuiDivider: {
        styleOverrides: {
          root: {
            borderColor: palette.divider,
          },
        },
      },
      MuiTooltip: {
        styleOverrides: {
          tooltip: {
            backgroundColor: isDark ? t.elevated : brand.steel600,
            border: isDark ? '1px solid rgba(91,141,239,0.20)' : 'none',
            fontSize: 12,
            color: brand.steel50,
          },
        },
      },
      MuiMenu: {
        styleOverrides: {
          paper: {
            backgroundColor: palette.background.paper,
            border: isDark
              ? '1px solid rgba(91,141,239,0.20)'
              : '1px solid rgba(44,85,171,0.12)',
            boxShadow: isDark ? '0 8px 24px rgba(0,0,0,0.55)' : '0 8px 24px rgba(11,31,36,0.12)',
          },
        },
      },
      MuiTab: {
        styleOverrides: {
          root: { textTransform: 'none' },
        },
      },
    },
  });
}

export { darkPalette, lightPalette };
