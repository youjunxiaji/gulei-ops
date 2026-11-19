import { computed, ref } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { ITheme } from '@xterm/xterm';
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

export const getTerminalTheme = (theme: AppTheme): ITheme => TERMINAL_THEMES[theme];

export const themeStore = {
    theme: computed<AppTheme>(() => currentTheme.value),
    init,
};
