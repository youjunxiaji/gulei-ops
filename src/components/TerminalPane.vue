<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Channel } from '@tauri-apps/api/core';
import { Terminal as XTerm } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { WebglAddon } from '@xterm/addon-webgl';
import '@xterm/xterm/css/xterm.css';
import {
    AlertCircle,
    Eraser,
    FolderOpen,
    KeyRound,
    Maximize2,
    Minimize2,
    RotateCw,
    Terminal as TerminalIcon,
    WifiOff,
} from '@lucide/vue';
import {
    closeTerminal,
    openTerminal,
    resizeTerminal,
    writeTerminal,
} from '../services/tauriApi';
import { getTerminalTheme, themeStore } from '../stores/themeStore';
import { windowStateStore } from '../stores/windowStateStore';
import { workspaceStore } from '../stores/workspaceStore';
import { ConnectionStatus, ErrorCode, PanelConfig, TerminalEvent } from '../types/ops';
import { AppTheme, TerminalEventType } from '../types/ui';
import { decodeBase64ToBytes, matchErrorCode, parseErrorPayload } from '../utils/format';

interface Props {
    panel: PanelConfig;
    panelIndex: number;
    hostAlias: string;
    isFocused: boolean;
    isMaximized: boolean;
    isWorkspaceVisible: boolean;
    reconnectToken: number;
}

const props = defineProps<Props>();

const emit = defineEmits<{
    focus: [];
    'toggle-maximize': [];
}>();

const RESIZE_DEBOUNCE_MS = 75;
const DEFAULT_COLS = 80;
const DEFAULT_ROWS = 24;
const FONT_LOAD_TIMEOUT_MS = 1000;
const TERMINAL_FONT_FAMILY =
    "'GuleiNerdMono', 'Hack Nerd Font Mono', 'MesloLGS NF', 'JetBrainsMono Nerd Font Mono', 'SF Mono', Menlo, 'PingFang SC', 'Hiragino Sans GB', monospace";

const stageRef = ref<HTMLElement | null>(null);
const passphraseInputRef = ref<HTMLInputElement | null>(null);

const status = ref<ConnectionStatus>(ConnectionStatus.Idle);
const statusMessage = ref<string>('');
const passphraseValue = ref<string>('');
const passphraseError = ref<string>('');
const submittingPassphrase = ref<boolean>(false);

let terminal: XTerm | null = null;
let fitAddon: FitAddon | null = null;
let webglAddon: WebglAddon | null = null;
let resizeObserver: ResizeObserver | null = null;
let resizeTimer: ReturnType<typeof setTimeout> | null = null;

let activeSessionId: string | null = null;
let connectSequence = 0;
let lastSentCols = 0;
let lastSentRows = 0;
let isUnmounted = false;
let suppressNextPassphraseWatch = false;
let pendingThemeRefresh = false;
let webglUnsupported = false;

const statusLabel = computed<string>(() => {
    switch (status.value) {
        case ConnectionStatus.Connecting:
            return '正在连接';
        case ConnectionStatus.Connected:
            return '已连接';
        case ConnectionStatus.Disconnected:
            return '已断开';
        case ConnectionStatus.Error:
            return '连接异常';
        case ConnectionStatus.PassphraseRequired:
            return '需要密钥密码';
        default:
            return '待连接';
    }
});

const statusDotClass = computed<string>(() => {
    switch (status.value) {
        case ConnectionStatus.Connecting:
            return 'is-connecting ops-pulse';
        case ConnectionStatus.Connected:
            return 'is-connected';
        case ConnectionStatus.Error:
            return 'is-error';
        case ConnectionStatus.PassphraseRequired:
            return 'is-warn';
        default:
            return 'is-disconnected';
    }
});

const showReconnectBanner = computed<boolean>(
    () => status.value === ConnectionStatus.Error || status.value === ConnectionStatus.Disconnected,
);

const shouldCursorBlink = computed<boolean>(
    () => props.isWorkspaceVisible && props.isFocused && windowStateStore.isActive.value,
);

const isTerminalRenderActive = computed<boolean>(
    () => props.isWorkspaceVisible && windowStateStore.isActive.value,
);

const syncTerminalSize = (force = false): void => {
    if (!terminal || !fitAddon || !props.isWorkspaceVisible) {
        return;
    }
    const container = stageRef.value;
    if (!container || container.clientWidth <= 0 || container.clientHeight <= 0) {
        return;
    }
    try {
        fitAddon.fit();
    } catch {
        return;
    }

    const cols = terminal.cols;
    const rows = terminal.rows;
    if (cols <= 0 || rows <= 0) {
        return;
    }
    if (activeSessionId && (force || cols !== lastSentCols || rows !== lastSentRows)) {
        lastSentCols = cols;
        lastSentRows = rows;
        void resizeTerminal(activeSessionId, cols, rows).catch(() => {
            // 会话已关闭时忽略尺寸同步异常
        });
    }
};

const scheduleFitSync = (): void => {
    if (resizeTimer) {
        clearTimeout(resizeTimer);
    }
    resizeTimer = setTimeout(() => {
        resizeTimer = null;
        syncTerminalSize(false);
    }, RESIZE_DEBOUNCE_MS);
};

const closeActiveSession = async (): Promise<void> => {
    const targetId = activeSessionId;
    activeSessionId = null;
    lastSentCols = 0;
    lastSentRows = 0;
    if (!targetId) {
        return;
    }
    try {
        await closeTerminal(targetId);
    } catch {
        // 后端会话可能已退出，忽略重复关闭异常
    }
};

const handlePassphraseRejection = async (
    reason: string,
    usedPassphrase: boolean,
): Promise<void> => {
    status.value = ConnectionStatus.PassphraseRequired;
    statusMessage.value = '';
    if (usedPassphrase) {
        passphraseError.value = reason || '密钥密码不正确，请重新输入';
        await workspaceStore.clearPassphraseForHost(props.hostAlias);
    } else {
        passphraseError.value = '';
    }
    await nextTick();
    if (props.isWorkspaceVisible && props.isFocused) {
        passphraseInputRef.value?.focus();
    }
};

const connect = async (explicitPassphrase?: string): Promise<void> => {
    if (isUnmounted || !terminal) {
        return;
    }
    const attemptId = ++connectSequence;
    await closeActiveSession();
    if (isUnmounted || attemptId !== connectSequence) {
        return;
    }

    status.value = ConnectionStatus.Connecting;
    statusMessage.value = '';
    passphraseError.value = '';

    const cachedPassphrase = workspaceStore.getHostPassphrase(props.hostAlias);
    const passphraseToUse = explicitPassphrase !== undefined ? explicitPassphrase : cachedPassphrase;
    const usedPassphrase = passphraseToUse !== null && passphraseToUse.length > 0;

    syncTerminalSize(false);
    const cols = terminal.cols > 0 ? terminal.cols : DEFAULT_COLS;
    const rows = terminal.rows > 0 ? terminal.rows : DEFAULT_ROWS;

    let channelHandledError = false;
    const channel = new Channel<TerminalEvent>();
    channel.onmessage = (event: TerminalEvent) => {
        if (isUnmounted || attemptId !== connectSequence) {
            return;
        }
        switch (event.event) {
            case TerminalEventType.Connected:
                activeSessionId = event.data.sessionId;
                status.value = ConnectionStatus.Connected;
                statusMessage.value = '';
                passphraseError.value = '';
                syncTerminalSize(true);
                break;
            case TerminalEventType.Output:
                if (terminal && event.data.dataBase64) {
                    try {
                        const bytes = decodeBase64ToBytes(event.data.dataBase64);
                        terminal.write(bytes);
                    } catch {
                        // 忽略单帧异常解码，保持终端会话活跃
                    }
                }
                break;
            case TerminalEventType.Closed:
                activeSessionId = null;
                status.value = ConnectionStatus.Disconnected;
                statusMessage.value = event.data.reason || '远程终端会话已关闭';
                break;
            case TerminalEventType.Error: {
                channelHandledError = true;
                activeSessionId = null;
                const matchedCode = matchErrorCode(event.data.code);
                if (matchedCode === ErrorCode.PassphraseRequired) {
                    void handlePassphraseRejection(event.data.message, usedPassphrase);
                } else {
                    status.value = ConnectionStatus.Error;
                    statusMessage.value = event.data.message || '终端连接发生错误';
                }
                break;
            }
            default:
                break;
        }
    };

    try {
        const returnedSessionId = await openTerminal({
            hostAlias: props.hostAlias,
            cols,
            rows,
            startupDir: props.panel.startupDir,
            startupCmd: props.panel.startupCmd,
            passphrase: passphraseToUse,
            onEvent: channel,
        });
        if (isUnmounted || attemptId !== connectSequence) {
            if (returnedSessionId) {
                void closeTerminal(returnedSessionId).catch(() => {});
            }
            return;
        }
        if (!activeSessionId && returnedSessionId) {
            activeSessionId = returnedSessionId;
        }
        if (status.value === ConnectionStatus.Connecting && activeSessionId) {
            status.value = ConnectionStatus.Connected;
            syncTerminalSize(true);
        }
    } catch (error) {
        if (isUnmounted || attemptId !== connectSequence || channelHandledError) {
            return;
        }
        const parsed = parseErrorPayload(error);
        if (parsed.code === ErrorCode.PassphraseRequired) {
            await handlePassphraseRejection(parsed.message, usedPassphrase);
        } else {
            status.value = ConnectionStatus.Error;
            statusMessage.value = parsed.message || '无法建立 SSH 终端连接';
        }
    } finally {
        submittingPassphrase.value = false;
    }
};

const handleSubmitPassphrase = async (): Promise<void> => {
    const value = passphraseValue.value;
    if (!value || submittingPassphrase.value) {
        return;
    }
    submittingPassphrase.value = true;
    suppressNextPassphraseWatch = true;
    workspaceStore.setHostPassphrase(props.hostAlias, value);
    passphraseValue.value = '';
    await connect(value);
};

const handleClearTerminal = (): void => {
    terminal?.clear();
    terminal?.focus();
};

const handleReconnectClick = (): void => {
    void connect();
    terminal?.focus();
};

const handleToggleMaximize = (): void => {
    emit('toggle-maximize');
};

const handlePanePointerDown = (): void => {
    emit('focus');
};

const attachWebglRenderer = (): boolean => {
    if (!terminal || webglAddon || webglUnsupported || !props.isWorkspaceVisible) {
        return false;
    }
    try {
        const gl = new WebglAddon();
        gl.onContextLoss(() => {
            if (webglAddon !== gl) {
                return;
            }
            webglUnsupported = true;
            detachWebglRenderer();
        });
        terminal.loadAddon(gl);
        webglAddon = gl;
        return true;
    } catch {
        webglUnsupported = true;
        webglAddon = null;
        return false;
    }
};

const detachWebglRenderer = (): void => {
    const activeAddon = webglAddon;
    if (!activeAddon) {
        return;
    }
    const existingCanvases = stageRef.value
        ? Array.from(stageRef.value.querySelectorAll('canvas'))
        : [];
    webglAddon = null;

    try {
        activeAddon.dispose();
    } catch {
        // 忽略终端已销毁时的重复释放异常
    }

    // 显式释放已脱离 DOM 的 WebGL2 上下文与像素缓冲，确保 WKWebView 立即归还上下文槽位与显存
    existingCanvases.forEach((canvas: HTMLCanvasElement) => {
        if (canvas.isConnected) {
            return;
        }
        try {
            const glContext = canvas.getContext('webgl2');
            glContext?.getExtension('WEBGL_lose_context')?.loseContext();
        } catch {
            // 忽略非 WebGL 画布或已失效上下文的清理异常
        }
        canvas.width = 0;
        canvas.height = 0;
    });
};

const initTerminal = (): void => {
    const container = stageRef.value;
    if (!container) {
        return;
    }

    const term = new XTerm({
        cursorBlink: shouldCursorBlink.value,
        cursorStyle: 'bar',
        fontFamily: TERMINAL_FONT_FAMILY,
        fontSize: 13,
        lineHeight: 1.35,
        scrollback: 5000,
        macOptionIsMeta: true,
        allowProposedApi: true,
        theme: getTerminalTheme(themeStore.theme.value),
    });

    const fit = new FitAddon();
    const links = new WebLinksAddon();
    term.loadAddon(fit);
    term.loadAddon(links);
    term.open(container);

    // 处理 macOS 常用快捷键与全局应用快捷键穿透
    term.attachCustomKeyEventHandler((event: KeyboardEvent): boolean => {
        if (!event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) {
            return true;
        }
        const key = event.key.toLowerCase();

        if (key === 'c') {
            if (term.hasSelection()) {
                if (event.type === 'keydown') {
                    const selectedText = term.getSelection();
                    if (selectedText) {
                        void navigator.clipboard.writeText(selectedText).catch(() => {});
                    }
                }
                return false;
            }
            return true;
        }

        if (key === 'v') {
            return false;
        }

        if (key === 'k') {
            if (event.type === 'keydown') {
                event.preventDefault();
                term.clear();
            }
            return false;
        }

        if (key === 'b' || key === 'n' || key === 'w') {
            return false;
        }

        return true;
    });

    term.onData((data: string) => {
        if (activeSessionId && status.value === ConnectionStatus.Connected) {
            void writeTerminal(activeSessionId, data).catch(() => {});
        }
    });

    terminal = term;
    fitAddon = fit;
    attachWebglRenderer();

    resizeObserver = new ResizeObserver(() => {
        scheduleFitSync();
    });
    resizeObserver.observe(container);
};

const refreshTerminalDisplay = (): void => {
    if (!terminal) {
        return;
    }
    webglAddon?.clearTextureAtlas();
    if (terminal.rows > 0) {
        terminal.refresh(0, terminal.rows - 1);
    }
};

const applyTerminalTheme = (nextTheme: AppTheme): void => {
    if (!terminal) {
        return;
    }
    terminal.options.theme = getTerminalTheme(nextTheme);
    if (isTerminalRenderActive.value) {
        refreshTerminalDisplay();
        pendingThemeRefresh = false;
    } else {
        pendingThemeRefresh = true;
    }
};

// 监听系统外观切换，实时同步 xterm.js 与 WebGL 渲染器配色
watch(
    () => themeStore.theme.value,
    (nextTheme: AppTheme) => {
        applyTerminalTheme(nextTheme);
    },
);

// 仅在终端面板可见、处于聚焦状态且主窗口活跃时启用光标闪烁，避免后台唤醒 GPU 重绘
watch(shouldCursorBlink, (enabled: boolean) => {
    if (terminal && terminal.options.cursorBlink !== enabled) {
        terminal.options.cursorBlink = enabled;
    }
});

watch(isTerminalRenderActive, (active: boolean) => {
    if (!active || !pendingThemeRefresh) {
        return;
    }
    requestAnimationFrame(() => {
        if (!isTerminalRenderActive.value || !pendingThemeRefresh) {
            return;
        }
        refreshTerminalDisplay();
        pendingThemeRefresh = false;
    });
});

// 监听同主机密码更新，自动解锁同工作区其他等待密码的面板
watch(
    () => workspaceStore.getPassphraseVersion(props.hostAlias),
    () => {
        if (suppressNextPassphraseWatch) {
            suppressNextPassphraseWatch = false;
            return;
        }
        if (
            status.value === ConnectionStatus.PassphraseRequired &&
            workspaceStore.getHostPassphrase(props.hostAlias)
        ) {
            void connect();
        }
    },
);

watch(
    () => props.isWorkspaceVisible,
    async (visible: boolean) => {
        if (!visible) {
            if (terminal?.textarea && document.activeElement === terminal.textarea) {
                terminal.blur();
            }
            detachWebglRenderer();
            return;
        }
        await nextTick();
        requestAnimationFrame(() => {
            if (isUnmounted || !props.isWorkspaceVisible) {
                return;
            }
            const freshlyAttachedWebgl = attachWebglRenderer();
            if (pendingThemeRefresh && isTerminalRenderActive.value) {
                if (!freshlyAttachedWebgl) {
                    refreshTerminalDisplay();
                }
                pendingThemeRefresh = false;
            }
            syncTerminalSize(false);
            if (
                props.isFocused &&
                windowStateStore.isActive.value &&
                status.value === ConnectionStatus.Connected
            ) {
                terminal?.focus();
            }
        });
    },
);

watch(
    () => props.isMaximized,
    async () => {
        await nextTick();
        requestAnimationFrame(() => {
            syncTerminalSize(false);
        });
    },
);

watch(
    () => props.reconnectToken,
    (nextToken: number, prevToken: number) => {
        if (nextToken > 0 && nextToken !== prevToken) {
            void connect();
        }
    },
);

watch(
    () => props.hostAlias,
    (nextHost: string, prevHost: string) => {
        if (nextHost && nextHost !== prevHost) {
            void connect();
        }
    },
);

const ensureTerminalFontsLoaded = async (): Promise<void> => {
    if (typeof document === 'undefined' || !('fonts' in document)) {
        return;
    }
    const loadTasks = Promise.all([
        document.fonts.load("400 13px 'GuleiNerdMono'"),
        document.fonts.load("700 13px 'GuleiNerdMono'"),
    ]);
    const timeoutTask = new Promise<void>((resolve) => {
        setTimeout(resolve, FONT_LOAD_TIMEOUT_MS);
    });
    try {
        await Promise.race([loadTasks, timeoutTask]);
    } catch {
        // 字体预加载异常时继续使用系统回退字体初始化终端
    }
};

onMounted(async () => {
    await ensureTerminalFontsLoaded();
    if (isUnmounted) {
        return;
    }
    initTerminal();
    requestAnimationFrame(() => {
        if (isUnmounted) {
            return;
        }
        syncTerminalSize(false);
        void connect();
    });
});

onBeforeUnmount(() => {
    isUnmounted = true;
    connectSequence += 1;
    if (resizeTimer) {
        clearTimeout(resizeTimer);
        resizeTimer = null;
    }
    if (resizeObserver) {
        resizeObserver.disconnect();
        resizeObserver = null;
    }
    void closeActiveSession();
    detachWebglRenderer();
    if (terminal) {
        terminal.dispose();
        terminal = null;
    }
    fitAddon = null;
});
</script>

<template>
    <section
        class="terminal-pane"
        :class="{ 'is-focused': isFocused }"
        :aria-label="`终端面板 ${panel.title}`"
        @mousedown="handlePanePointerDown"
    >
        <header class="pane-header">
            <div class="pane-header__left">
                <span class="pane-header__index mono tabular-nums">{{ panelIndex }}</span>
                <TerminalIcon class="pane-header__icon" :size="13" :stroke-width="2" />
                <span class="pane-header__title" :title="panel.title">{{ panel.title }}</span>
                <span
                    class="pane-header__status-dot"
                    :class="statusDotClass"
                    :title="statusLabel"
                    :aria-label="statusLabel"
                />
                <span
                    v-if="panel.startupDir"
                    class="pane-header__dir mono"
                    :title="`启动目录：${panel.startupDir}`"
                >
                    <FolderOpen :size="11" :stroke-width="1.8" />
                    <span class="pane-header__dir-text">{{ panel.startupDir }}</span>
                </span>
            </div>

            <div class="pane-header__actions">
                <button
                    type="button"
                    class="ops-icon-btn pane-header__btn"
                    aria-label="清空终端内容"
                    title="清屏 (⌘K)"
                    @click.stop="handleClearTerminal"
                >
                    <Eraser :size="13" :stroke-width="1.9" />
                </button>
                <button
                    type="button"
                    class="ops-icon-btn pane-header__btn"
                    aria-label="重新连接终端"
                    title="重新连接"
                    @click.stop="handleReconnectClick"
                >
                    <RotateCw
                        :size="13"
                        :stroke-width="1.9"
                        :class="{ 'ops-spin': status === ConnectionStatus.Connecting }"
                    />
                </button>
                <button
                    type="button"
                    class="ops-icon-btn pane-header__btn"
                    :aria-label="isMaximized ? '还原面板' : '最大化面板'"
                    :title="isMaximized ? '还原分屏' : '最大化面板'"
                    @click.stop="handleToggleMaximize"
                >
                    <Minimize2 v-if="isMaximized" :size="13" :stroke-width="1.9" />
                    <Maximize2 v-else :size="13" :stroke-width="1.9" />
                </button>
            </div>
        </header>

        <div class="terminal-pane__body">
            <div ref="stageRef" class="terminal-pane__stage" />

            <!-- SSH 密钥密码解锁表单 -->
            <div
                v-if="status === ConnectionStatus.PassphraseRequired"
                class="terminal-pane__overlay"
            >
                <form class="passphrase-card" @submit.prevent="handleSubmitPassphrase">
                    <div class="passphrase-card__header">
                        <span class="passphrase-card__icon">
                            <KeyRound :size="16" :stroke-width="1.9" />
                        </span>
                        <div>
                            <h3 class="passphrase-card__title">需要 SSH 密钥密码</h3>
                            <p class="passphrase-card__sub">
                                主机 <span class="mono">{{ hostAlias }}</span> 的私钥受密码保护，解锁后同主机面板将自动复用
                            </p>
                        </div>
                    </div>

                    <div class="passphrase-card__field">
                        <label class="sr-only" :for="`passphrase-${panel.id}`">私钥密码</label>
                        <input
                            :id="`passphrase-${panel.id}`"
                            ref="passphraseInputRef"
                            v-model="passphraseValue"
                            type="password"
                            class="ops-input"
                            placeholder="请输入 SSH 私钥密码..."
                            autocomplete="off"
                            required
                        />
                        <p v-if="passphraseError" class="passphrase-card__error">
                            {{ passphraseError }}
                        </p>
                    </div>

                    <div class="passphrase-card__footer">
                        <button
                            type="submit"
                            class="ops-btn ops-btn--primary"
                            :disabled="!passphraseValue || submittingPassphrase"
                        >
                            {{ submittingPassphrase ? '验证中...' : '解锁并连接' }}
                        </button>
                    </div>
                </form>
            </div>

            <!-- 断线或错误悬浮条，保留上方终端历史输出可读 -->
            <div v-else-if="showReconnectBanner" class="terminal-pane__banner" role="status">
                <div class="terminal-pane__banner-info">
                    <AlertCircle
                        v-if="status === ConnectionStatus.Error"
                        class="terminal-pane__banner-icon is-error"
                        :size="15"
                        :stroke-width="2"
                    />
                    <WifiOff
                        v-else
                        class="terminal-pane__banner-icon is-disconnected"
                        :size="15"
                        :stroke-width="2"
                    />
                    <div class="terminal-pane__banner-text">
                        <strong>{{ status === ConnectionStatus.Error ? '连接失败' : '连接已断开' }}</strong>
                        <span>{{ statusMessage || '远程会话已终止' }}</span>
                    </div>
                </div>
                <button
                    type="button"
                    class="ops-btn ops-btn--primary ops-btn--sm"
                    @click.stop="handleReconnectClick"
                >
                    <RotateCw :size="12" :stroke-width="2.1" />
                    <span>重新连接</span>
                </button>
            </div>
        </div>
    </section>
</template>

<style scoped>
.terminal-pane {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    background-color: var(--bg-terminal);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    overflow: hidden;
    transition: border-color var(--transition-fast);
}

.terminal-pane.is-focused {
    border-color: var(--accent);
}

.pane-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    height: var(--pane-header-height);
    padding: 0 8px;
    background-color: var(--bg-panel);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
}

.pane-header__left {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1 1 auto;
}

.pane-header__index {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 17px;
    height: 17px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 600;
    flex-shrink: 0;
}

.terminal-pane.is-focused .pane-header__index {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
}

.pane-header__icon {
    color: var(--text-secondary);
    flex-shrink: 0;
}

.pane-header__title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.pane-header__status-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
}

.pane-header__status-dot.is-connected {
    background-color: var(--status-online);
    box-shadow: 0 0 6px var(--status-online-glow);
}

.pane-header__status-dot.is-connecting,
.pane-header__status-dot.is-warn {
    background-color: var(--status-warn);
}

.pane-header__status-dot.is-error {
    background-color: var(--status-danger);
}

.pane-header__status-dot.is-disconnected {
    background-color: var(--text-muted);
}

.pane-header__dir {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    max-width: 200px;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-subtle);
    color: var(--text-muted);
    font-size: 10.5px;
}

.pane-header__dir-text {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.pane-header__actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
}

.pane-header__btn {
    width: 24px;
    height: 24px;
}

.terminal-pane__body {
    position: relative;
    flex: 1 1 auto;
    min-height: 0;
    min-width: 0;
    padding: 6px 6px 4px 8px;
    background-color: var(--bg-terminal);
    overflow: hidden;
}

.terminal-pane__stage {
    width: 100%;
    height: 100%;
    overflow: hidden;
}

.terminal-pane__stage :deep(.xterm) {
    height: 100%;
}

.terminal-pane__stage :deep(.xterm-viewport) {
    background-color: var(--bg-terminal) !important;
}

.terminal-pane__overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
    background-color: var(--bg-pane-overlay);
    backdrop-filter: blur(4px);
    z-index: 6;
}

.passphrase-card {
    width: 100%;
    max-width: 340px;
    padding: 16px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-overlay);
    display: flex;
    flex-direction: column;
    gap: 12px;
}

.passphrase-card__header {
    display: flex;
    align-items: flex-start;
    gap: 10px;
}

.passphrase-card__icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-sm);
    background-color: var(--accent-soft);
    color: var(--accent);
    flex-shrink: 0;
}

.passphrase-card__title {
    margin: 0 0 3px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
}

.passphrase-card__sub {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.45;
}

.passphrase-card__field {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.passphrase-card__error {
    margin: 0;
    font-size: 11.5px;
    color: var(--status-danger);
}

.passphrase-card__footer {
    display: flex;
    justify-content: flex-end;
}

.terminal-pane__banner {
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 9px 12px;
    border-radius: var(--radius-md);
    background-color: var(--bg-floating);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-card);
    backdrop-filter: blur(6px);
    z-index: 5;
}

.terminal-pane__banner-info {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
}

.terminal-pane__banner-icon {
    flex-shrink: 0;
}

.terminal-pane__banner-icon.is-error {
    color: var(--status-danger);
}

.terminal-pane__banner-icon.is-disconnected {
    color: var(--text-secondary);
}

.terminal-pane__banner-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
}

.terminal-pane__banner-text strong {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
}

.terminal-pane__banner-text span {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}
</style>
