import { computed, ref } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { ITheme } from '@xterm/xterm';
import { darkTheme, type GlobalTheme, type GlobalThemeOverrides } from 'naive-ui';
import { AppTheme } from '../types/ui';

const DARK_MEDIA_QUERY = '(prefers-color-scheme: dark)';

const TERMINAL_THEMES: Record<AppTheme, ITheme> = {
    [AppTheme.Dark]: {
        background: '#0F141F',
        foreground: '#E2E8F0',
        cursor: '#F59E0B',
        cursorAccent: '#0B0F17',
        selectionBackground: 'rgba(245, 158, 11, 0.28)',
        selectionInactiveBackground: 'rgba(148, 163, 184, 0.18)',
        black: '#0B0F17',
        red: '#F87171',
        green: '#4ADE80',
        yellow: '#FBBF24',
        blue: '#60A5FA',
        magenta: '#C084FC',
        cyan: '#22D3EE',
        white: '#E2E8F0',
        brightBlack: '#64748B',
        brightRed: '#FCA5A5',
        brightGreen: '#86EFAC',
        brightYellow: '#FDE68A',
        brightBlue: '#93C5FD',
        brightMagenta: '#D8B4FE',
        brightCyan: '#67E8F9',
        brightWhite: '#F8FAFC',
    },
    [AppTheme.Light]: {
        background: '#FCFDFE',
        foreground: '#1E293B',
        cursor: '#D97706',
        cursorAccent: '#FFFFFF',
        selectionBackground: 'rgba(217, 119, 6, 0.22)',
        selectionInactiveBackground: 'rgba(15, 23, 42, 0.12)',
        black: '#1E293B',
        red: '#DC2626',
        green: '#15803D',
        yellow: '#B45309',
        blue: '#1D4ED8',
        magenta: '#7E22CE',
        cyan: '#0E7490',
        white: '#64748B',
        brightBlack: '#64748B',
        brightRed: '#B91C1C',
        brightGreen: '#16A34A',
        brightYellow: '#A16207',
        brightBlue: '#2563EB',
        brightMagenta: '#9333EA',
        brightCyan: '#0891B2',
        brightWhite: '#0F172A',
    },
};

const detectSystemTheme = (): AppTheme => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
        return AppTheme.Dark;
    }
    return window.matchMedia(DARK_MEDIA_QUERY).matches ? AppTheme.Dark : AppTheme.Light;
};

const normalizeNativeTheme = (value: string | null | undefined): AppTheme | null => {
    if (value === AppTheme.Light) {
        return AppTheme.Light;
    }
    if (value === AppTheme.Dark) {
        return AppTheme.Dark;
    }
    return null;
};

const currentTheme = ref<AppTheme>(detectSystemTheme());
let initialized = false;

const applyTheme = (next: AppTheme): void => {
    if (currentTheme.value !== next) {
        currentTheme.value = next;
    }
};

// 初始化系统外观监听，同时兼容 WebView matchMedia 与 Tauri 原生窗口主题事件
const init = (): void => {
    if (initialized || typeof window === 'undefined') {
        return;
    }
    initialized = true;

    if (typeof window.matchMedia === 'function') {
        const mediaQuery = window.matchMedia(DARK_MEDIA_QUERY);
        applyTheme(mediaQuery.matches ? AppTheme.Dark : AppTheme.Light);
        const handleMediaChange = (event: MediaQueryListEvent): void => {
            applyTheme(event.matches ? AppTheme.Dark : AppTheme.Light);
        };
        mediaQuery.addEventListener('change', handleMediaChange);
    }

    try {
        const appWindow = getCurrentWindow();
        void appWindow
            .theme()
            .then((nativeTheme) => {
                const resolved = normalizeNativeTheme(nativeTheme);
                if (resolved) {
                    applyTheme(resolved);
                }
            })
            .catch(() => {});

        void appWindow
            .onThemeChanged(({ payload }) => {
                const resolved = normalizeNativeTheme(payload);
                if (resolved) {
                    applyTheme(resolved);
                }
            })
            .catch(() => {});
    } catch {
        // 非 Tauri 运行环境仅依赖 matchMedia 同步系统外观
    }
};

const FONT_SANS = "-apple-system, BlinkMacSystemFont, 'SF Pro Text', 'PingFang SC', sans-serif";
const FONT_MONO =
    "'GuleiNerdMono', 'JetBrainsMono Nerd Font Mono', 'JetBrains Mono', 'SF Mono', Menlo, 'PingFang SC', monospace";

const NAIVE_THEME_OVERRIDES: Record<AppTheme, GlobalThemeOverrides> = {
    [AppTheme.Dark]: {
        common: {
            primaryColor: '#F59E0B',
            primaryColorHover: '#FBBF24',
            primaryColorPressed: '#D97706',
            primaryColorSuppl: '#F59E0B',
            infoColor: '#38BDF8',
            infoColorHover: '#7DD3FC',
            successColor: '#22C55E',
            successColorHover: '#4ADE80',
            warningColor: '#F59E0B',
            warningColorHover: '#FBBF24',
            errorColor: '#EF4444',
            errorColorHover: '#F87171',
            bodyColor: '#0B0F17',
            cardColor: '#182030',
            modalColor: '#141A26',
            popoverColor: '#1E283B',
            tableColor: '#182030',
            inputColor: '#0B0F17',
            textColorBase: '#F1F5F9',
            textColor1: '#F1F5F9',
            textColor2: '#CBD5E1',
            textColor3: '#64748B',
            borderColor: 'rgba(148, 163, 184, 0.16)',
            dividerColor: 'rgba(148, 163, 184, 0.14)',
            borderRadius: '6px',
            borderRadiusSmall: '4px',
            fontFamily: FONT_SANS,
            fontFamilyMono: FONT_MONO,
            fontSize: '13px',
            fontSizeSmall: '12px',
            fontSizeMini: '11px',
        },
        Drawer: {
            color: '#141A26',
            headerBorderBottom: '1px solid rgba(148, 163, 184, 0.14)',
            headerPadding: '12px 16px',
            bodyPadding: '12px 14px 18px',
        },
        Tooltip: {
            color: '#1E283B',
            textColor: '#F1F5F9',
            padding: '5px 9px',
            borderRadius: '6px',
        },
        Descriptions: {
            thColor: 'rgba(11, 15, 23, 0.52)',
            tdColor: '#182030',
            borderColor: 'rgba(148, 163, 184, 0.12)',
            thTextColor: '#94A3B8',
            tdTextColor: '#F1F5F9',
            fontSizeSmall: '11.5px',
            tdPaddingSmall: '6px 10px',
            thPaddingSmall: '6px 10px',
        },
        Tabs: {
            tabFontSizeSmall: '12.5px',
            tabPaddingSmallCard: '5px 12px',
            tabGapSmallCard: '4px',
            tabBorderRadius: '6px',
            tabFontWeight: '500',
            tabFontWeightActive: '600',
            tabColor: 'rgba(148, 163, 184, 0.07)',
            tabBorderColor: 'rgba(148, 163, 184, 0.14)',
            tabTextColorCard: '#94A3B8',
            tabTextColorHoverCard: '#F1F5F9',
            tabTextColorActiveCard: '#F59E0B',
            closeSize: '16px',
            closeIconSize: '12px',
            closeBorderRadius: '4px',
            closeIconColor: '#64748B',
            closeIconColorHover: '#F1F5F9',
            closeIconColorPressed: '#F1F5F9',
            closeColorHover: 'rgba(148, 163, 184, 0.18)',
            closeColorPressed: 'rgba(148, 163, 184, 0.26)',
        },
    },
    [AppTheme.Light]: {
        common: {
            primaryColor: '#D97706',
            primaryColorHover: '#B45309',
            primaryColorPressed: '#92400E',
            primaryColorSuppl: '#D97706',
            infoColor: '#0284C7',
            infoColorHover: '#0369A1',
            successColor: '#16A34A',
            successColorHover: '#15803D',
            warningColor: '#D97706',
            warningColorHover: '#B45309',
            errorColor: '#DC2626',
            errorColorHover: '#B91C1C',
            bodyColor: '#E9EEF5',
            cardColor: '#FFFFFF',
            modalColor: '#F8FAFC',
            popoverColor: '#FFFFFF',
            tableColor: '#FFFFFF',
            inputColor: '#FFFFFF',
            textColorBase: '#0F172A',
            textColor1: '#0F172A',
            textColor2: '#475569',
            textColor3: '#64748B',
            borderColor: 'rgba(15, 23, 42, 0.12)',
            dividerColor: 'rgba(15, 23, 42, 0.1)',
            borderRadius: '6px',
            borderRadiusSmall: '4px',
            fontFamily: FONT_SANS,
            fontFamilyMono: FONT_MONO,
            fontSize: '13px',
            fontSizeSmall: '12px',
            fontSizeMini: '11px',
        },
        Drawer: {
            color: '#F8FAFC',
            headerBorderBottom: '1px solid rgba(15, 23, 42, 0.1)',
            headerPadding: '12px 16px',
            bodyPadding: '12px 14px 18px',
        },
        Tooltip: {
            color: '#0F172A',
            textColor: '#F8FAFC',
            padding: '5px 9px',
            borderRadius: '6px',
        },
        Descriptions: {
            thColor: '#F1F5F9',
            tdColor: '#FFFFFF',
            borderColor: 'rgba(15, 23, 42, 0.08)',
            thTextColor: '#64748B',
            tdTextColor: '#0F172A',
            fontSizeSmall: '11.5px',
            tdPaddingSmall: '6px 10px',
            thPaddingSmall: '6px 10px',
        },
        Tabs: {
            tabFontSizeSmall: '12.5px',
            tabPaddingSmallCard: '5px 12px',
            tabGapSmallCard: '4px',
            tabBorderRadius: '6px',
            tabFontWeight: '500',
            tabFontWeightActive: '600',
            tabColor: 'rgba(15, 23, 42, 0.045)',
            tabBorderColor: 'rgba(15, 23, 42, 0.1)',
            tabTextColorCard: '#475569',
            tabTextColorHoverCard: '#0F172A',
            tabTextColorActiveCard: '#B45309',
            closeSize: '16px',
            closeIconSize: '12px',
            closeBorderRadius: '4px',
            closeIconColor: '#64748B',
            closeIconColorHover: '#0F172A',
            closeIconColorPressed: '#0F172A',
            closeColorHover: 'rgba(15, 23, 42, 0.1)',
            closeColorPressed: 'rgba(15, 23, 42, 0.16)',
        },
    },
};

export const getTerminalTheme = (theme: AppTheme): ITheme => TERMINAL_THEMES[theme];

export const getNaiveTheme = (theme: AppTheme): GlobalTheme | null =>
    theme === AppTheme.Dark ? darkTheme : null;

export const getNaiveThemeOverrides = (theme: AppTheme): GlobalThemeOverrides =>
    NAIVE_THEME_OVERRIDES[theme];

export const themeStore = {
    theme: computed<AppTheme>(() => currentTheme.value),
    init,
};
