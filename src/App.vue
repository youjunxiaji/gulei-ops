<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Channel } from '@tauri-apps/api/core';
import { dateZhCN, NConfigProvider, zhCN } from 'naive-ui';
import {
    AlertCircle,
    CheckCircle2,
    Command,
    Info,
    LogOut,
    Plus,
    Power,
    Server,
    Trash2,
    X,
} from '@lucide/vue';
import HostsDrawer from './components/HostsDrawer.vue';
import Sidebar from './components/Sidebar.vue';
import SplitWorkspace from './components/SplitWorkspace.vue';
import TopTabBar from './components/TopTabBar.vue';
import WorkspaceModal from './components/WorkspaceModal.vue';
import { registerCloseGuard } from './services/tauriApi';
import { getNaiveTheme, getNaiveThemeOverrides, themeStore } from './stores/themeStore';
import { windowStateStore } from './stores/windowStateStore';
import { workspaceStore } from './stores/workspaceStore';
import { CloseRequestEvent, CloseRequestKind } from './types/ops';
import { ToastTone } from './types/ui';

const naiveTheme = computed(() => getNaiveTheme(themeStore.theme.value));
const naiveThemeOverrides = computed(() => getNaiveThemeOverrides(themeStore.theme.value));

const closeTabConfirmBtnRef = ref<HTMLButtonElement | null>(null);
const closeAppConfirmBtnRef = ref<HTMLButtonElement | null>(null);

const openWorkspaces = workspaceStore.openWorkspaces;
const workspacesCount = computed(() => workspaceStore.state.workspaces.length);
const activeWorkspaceId = computed(() => workspaceStore.state.activeWorkspaceId);
const errorBanner = computed(() => workspaceStore.state.errorBanner);
const toastNotice = computed(() => workspaceStore.state.toastNotice);
const deleteCandidate = computed(() => workspaceStore.state.deleteCandidate);
const deletingWorkspace = computed(() => workspaceStore.state.deletingWorkspace);
const closeTabCandidate = computed(() => workspaceStore.state.closeTabCandidate);
const closeAppCandidate = computed(() => workspaceStore.state.closeAppCandidate);
const closingApp = computed(() => workspaceStore.state.closingApp);
const hostsCount = computed(() => workspaceStore.state.hosts.length);

const hasBlockingDialog = computed<boolean>(
    () =>
        workspaceStore.state.workspaceModalOpen ||
        Boolean(deleteCandidate.value) ||
        Boolean(closeTabCandidate.value) ||
        Boolean(closeAppCandidate.value),
);

const handleCreateWorkspace = (): void => {
    workspaceStore.openCreateWorkspaceModal();
};

const handleOpenHostsDrawer = (): void => {
    workspaceStore.openHostsDrawer();
};

const handleDismissError = (): void => {
    workspaceStore.dismissErrorBanner();
};

const handleCancelDelete = (): void => {
    if (!deletingWorkspace.value) {
        workspaceStore.cancelDeleteWorkspace();
    }
};

const handleConfirmDelete = (): void => {
    void workspaceStore.confirmDeleteWorkspace();
};

const handleCancelCloseTab = (): void => {
    workspaceStore.cancelCloseWorkspaceTab();
};

const handleConfirmCloseTab = (): void => {
    workspaceStore.confirmCloseWorkspaceTab();
};

const handleCancelCloseApp = (): void => {
    workspaceStore.cancelCloseApp();
};

const handleConfirmCloseApp = (): void => {
    void workspaceStore.confirmCloseApp();
};

const handleGlobalKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'Escape') {
        if (closeAppCandidate.value && !closingApp.value) {
            event.preventDefault();
            event.stopImmediatePropagation();
            workspaceStore.cancelCloseApp();
            return;
        }
        if (closeTabCandidate.value) {
            event.preventDefault();
            event.stopImmediatePropagation();
            workspaceStore.cancelCloseWorkspaceTab();
            return;
        }
        if (deleteCandidate.value && !deletingWorkspace.value) {
            event.preventDefault();
            event.stopImmediatePropagation();
            workspaceStore.cancelDeleteWorkspace();
            return;
        }
    }

    if (!event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) {
        return;
    }
    const key = event.key.toLowerCase();

    if (key === 'b') {
        event.preventDefault();
        workspaceStore.toggleSidebar();
    } else if (key === 'n') {
        if (!hasBlockingDialog.value) {
            event.preventDefault();
            workspaceStore.openCreateWorkspaceModal();
        }
    } else if (key === 'w') {
        event.preventDefault();
        if (!hasBlockingDialog.value && activeWorkspaceId.value) {
            workspaceStore.requestCloseWorkspaceTab(activeWorkspaceId.value);
        }
    }
};

watch(closeTabCandidate, async (candidate) => {
    if (candidate) {
        await nextTick();
        closeTabConfirmBtnRef.value?.focus();
    }
});

watch(closeAppCandidate, async (candidate) => {
    if (candidate) {
        await nextTick();
        closeAppConfirmBtnRef.value?.focus();
    }
});

const initCloseGuard = (): void => {
    const channel = new Channel<CloseRequestEvent>();
    channel.onmessage = (event: CloseRequestEvent) => {
        workspaceStore.requestCloseApp(event.kind);
    };
    void registerCloseGuard(channel).catch(() => {
        // 忽略非 Tauri 预览环境下的关闭守卫注册失败
    });
};

onMounted(() => {
    themeStore.init();
    windowStateStore.init();
    void workspaceStore.init();
    initCloseGuard();
    window.addEventListener('keydown', handleGlobalKeyDown);
});

onBeforeUnmount(() => {
    window.removeEventListener('keydown', handleGlobalKeyDown);
});
</script>

<template>
    <NConfigProvider
        abstract
        :theme="naiveTheme"
        :theme-overrides="naiveThemeOverrides"
        :locale="zhCN"
        :date-locale="dateZhCN"
    >
        <div class="ops-shell">
        <TopTabBar />

        <div v-if="errorBanner" class="global-error" role="alert">
            <div class="global-error__content">
                <AlertCircle :size="15" :stroke-width="2" />
                <span>{{ errorBanner }}</span>
            </div>
            <button
                type="button"
                class="ops-icon-btn"
                aria-label="关闭错误提示"
                @click="handleDismissError"
            >
                <X :size="14" :stroke-width="2" />
            </button>
        </div>

        <div class="ops-main">
            <Sidebar />

            <main class="ops-stage">
                <!-- 已打开的工作区常驻挂载，切换标签保持终端与构建进程不断线 -->
                <SplitWorkspace
                    v-for="ws in openWorkspaces"
                    :key="ws.id"
                    v-show="ws.id === activeWorkspaceId"
                    :workspace="ws"
                    :is-visible="ws.id === activeWorkspaceId"
                    :reconnect-token="workspaceStore.getReconnectToken(ws.id)"
                />

                <!-- 无已打开工作区时的欢迎与快速入口 -->
                <div v-if="openWorkspaces.length === 0" class="welcome">
                    <div class="welcome__container">
                        <div class="welcome__hero">
                            <div class="welcome__badge mono">&gt;_ gulei-ops</div>
                            <h1 class="welcome__title">多终端 SSH 与主机监控工作台</h1>
                            <p class="welcome__desc">
                                为每台服务器保存专属分屏布局，一键并发打开多个终端会话与实时系统指标。
                            </p>
                            <div class="welcome__cta-row">
                                <button
                                    type="button"
                                    class="ops-btn ops-btn--primary"
                                    @click="handleCreateWorkspace"
                                >
                                    <Plus :size="15" :stroke-width="2.2" />
                                    <span>{{ workspacesCount === 0 ? '新建第一个工作区' : '新建工作区' }}</span>
                                </button>
                                <button
                                    type="button"
                                    class="ops-btn ops-btn--secondary"
                                    @click="handleOpenHostsDrawer"
                                >
                                    <Server :size="14" :stroke-width="1.9" />
                                    <span>SSH 主机列表（{{ hostsCount }}）</span>
                                </button>
                            </div>
                        </div>

                        <div class="welcome__shortcuts">
                            <span class="welcome__shortcut-item">
                                <kbd class="welcome__kbd">
                                    <Command :size="11" :stroke-width="2" />
                                    <span>B</span>
                                </kbd>
                                <span>切换侧边栏</span>
                            </span>
                            <span class="welcome__shortcut-item">
                                <kbd class="welcome__kbd">
                                    <Command :size="11" :stroke-width="2" />
                                    <span>N</span>
                                </kbd>
                                <span>新建工作区</span>
                            </span>
                            <span class="welcome__shortcut-item">
                                <kbd class="welcome__kbd">
                                    <Command :size="11" :stroke-width="2" />
                                    <span>W</span>
                                </kbd>
                                <span>关闭当前标签</span>
                            </span>
                            <span class="welcome__shortcut-item">
                                <kbd class="welcome__kbd">
                                    <Command :size="11" :stroke-width="2" />
                                    <span>K</span>
                                </kbd>
                                <span>清空当前终端</span>
                            </span>
                        </div>
                    </div>
                </div>
            </main>
        </div>

        <WorkspaceModal />
        <HostsDrawer />

        <!-- 全局轻量操作反馈提示 -->
        <Teleport to="body">
            <Transition name="ops-toast">
                <div
                    v-if="toastNotice"
                    class="ops-toast"
                    :class="`ops-toast--${toastNotice.tone}`"
                    role="status"
                    aria-live="polite"
                >
                    <CheckCircle2
                        v-if="toastNotice.tone === ToastTone.Success"
                        class="ops-toast__icon"
                        :size="14"
                        :stroke-width="2.1"
                    />
                    <Info
                        v-else
                        class="ops-toast__icon"
                        :size="14"
                        :stroke-width="2.1"
                    />
                    <span class="ops-toast__text tabular-nums">{{ toastNotice.message }}</span>
                </div>
            </Transition>
        </Teleport>

        <!-- 关闭工作区标签二次确认弹窗 -->
        <Teleport to="body">
            <div
                v-if="closeTabCandidate"
                class="confirm-backdrop"
                role="presentation"
                @mousedown.self="handleCancelCloseTab"
            >
                <div
                    class="confirm-dialog"
                    role="alertdialog"
                    aria-modal="true"
                    aria-labelledby="close-tab-dialog-title"
                >
                    <div class="confirm-dialog__head">
                        <span class="confirm-dialog__icon confirm-dialog__icon--warn">
                            <Power :size="16" :stroke-width="2" />
                        </span>
                        <div>
                            <h2 id="close-tab-dialog-title" class="confirm-dialog__title">
                                确认关闭工作区标签
                            </h2>
                            <p class="confirm-dialog__desc">
                                将关闭工作区 <strong>{{ closeTabCandidate.name }}</strong>（主机
                                <span class="mono">{{ closeTabCandidate.hostAlias }}</span>）并断开当前终端与监控会话，工作区配置不会被删除。
                            </p>
                        </div>
                    </div>

                    <div class="confirm-dialog__actions">
                        <button
                            type="button"
                            class="ops-btn ops-btn--ghost"
                            @click="handleCancelCloseTab"
                        >
                            取消
                        </button>
                        <button
                            ref="closeTabConfirmBtnRef"
                            type="button"
                            class="ops-btn ops-btn--primary"
                            @click="handleConfirmCloseTab"
                        >
                            确认关闭
                        </button>
                    </div>
                </div>
            </div>
        </Teleport>

        <!-- 关闭窗口 / 退出应用二次确认弹窗 -->
        <Teleport to="body">
            <div
                v-if="closeAppCandidate"
                class="confirm-backdrop confirm-backdrop--top"
                role="presentation"
                @mousedown.self="handleCancelCloseApp"
            >
                <div
                    class="confirm-dialog"
                    role="alertdialog"
                    aria-modal="true"
                    aria-labelledby="close-app-dialog-title"
                >
                    <div class="confirm-dialog__head">
                        <span class="confirm-dialog__icon confirm-dialog__icon--warn">
                            <LogOut :size="16" :stroke-width="2" />
                        </span>
                        <div>
                            <h2 id="close-app-dialog-title" class="confirm-dialog__title">
                                {{ closeAppCandidate === CloseRequestKind.Quit ? '确认退出 gulei-ops' : '确认关闭窗口' }}
                            </h2>
                            <p class="confirm-dialog__desc">
                                当前仍有 <strong>{{ openWorkspaces.length }}</strong> 个已打开的工作区标签，{{ closeAppCandidate === CloseRequestKind.Quit ? '退出' : '关闭' }}后将断开以下会话：
                            </p>
                            <div class="confirm-dialog__tags">
                                <span
                                    v-for="ws in openWorkspaces"
                                    :key="ws.id"
                                    class="confirm-dialog__tag"
                                >
                                    {{ ws.name }}
                                </span>
                            </div>
                        </div>
                    </div>

                    <div class="confirm-dialog__actions">
                        <button
                            type="button"
                            class="ops-btn ops-btn--ghost"
                            :disabled="closingApp"
                            @click="handleCancelCloseApp"
                        >
                            取消
                        </button>
                        <button
                            ref="closeAppConfirmBtnRef"
                            type="button"
                            class="ops-btn ops-btn--danger"
                            :disabled="closingApp"
                            @click="handleConfirmCloseApp"
                        >
                            {{
                                closingApp
                                    ? '正在关闭...'
                                    : closeAppCandidate === CloseRequestKind.Quit
                                      ? '确认退出'
                                      : '确认关闭'
                            }}
                        </button>
                    </div>
                </div>
            </div>
        </Teleport>

        <!-- 删除工作区二次确认弹窗 -->
        <Teleport to="body">
            <div
                v-if="deleteCandidate"
                class="confirm-backdrop"
                role="presentation"
                @mousedown.self="handleCancelDelete"
            >
                <div
                    class="confirm-dialog"
                    role="alertdialog"
                    aria-modal="true"
                    aria-labelledby="delete-dialog-title"
                >
                    <div class="confirm-dialog__head">
                        <span class="confirm-dialog__icon">
                            <Trash2 :size="16" :stroke-width="2" />
                        </span>
                        <div>
                            <h2 id="delete-dialog-title" class="confirm-dialog__title">
                                确认删除工作区
                            </h2>
                            <p class="confirm-dialog__desc">
                                将永久移除工作区 <strong>{{ deleteCandidate.name }}</strong>（主机
                                <span class="mono">{{ deleteCandidate.hostAlias }}</span>），如果该工作区已打开将同时断开会话。
                            </p>
                        </div>
                    </div>

                    <div class="confirm-dialog__actions">
                        <button
                            type="button"
                            class="ops-btn ops-btn--ghost"
                            :disabled="deletingWorkspace"
                            @click="handleCancelDelete"
                        >
                            取消
                        </button>
                        <button
                            type="button"
                            class="ops-btn ops-btn--danger"
                            :disabled="deletingWorkspace"
                            @click="handleConfirmDelete"
                        >
                            {{ deletingWorkspace ? '删除中...' : '确认删除' }}
                        </button>
                    </div>
                </div>
            </div>
        </Teleport>
        </div>
    </NConfigProvider>
</template>

<style scoped>
.ops-shell {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    background-color: var(--bg-canvas);
    overflow: hidden;
}

.global-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 6px 12px;
    background-color: var(--status-danger-soft);
    border-bottom: 1px solid var(--status-danger-border);
    color: var(--text-danger-soft);
    font-size: 12px;
    flex-shrink: 0;
}

.global-error__content {
    display: inline-flex;
    align-items: center;
    gap: 8px;
}

.ops-main {
    display: flex;
    flex: 1 1 auto;
    min-height: 0;
    width: 100%;
    overflow: hidden;
}

.ops-stage {
    position: relative;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 0;
    height: 100%;
    background-color: var(--bg-canvas);
    overflow: hidden;
}

.welcome {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 100%;
    padding: 32px;
    overflow-y: auto;
    background:
        radial-gradient(620px circle at 50% 18%, var(--bg-accent-glow), transparent 70%),
        var(--bg-canvas);
}

.welcome__container {
    display: flex;
    flex-direction: column;
    gap: 28px;
    width: 100%;
    max-width: 560px;
}

.welcome__hero {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
}

.welcome__badge {
    display: inline-flex;
    align-items: center;
    padding: 3px 10px;
    border-radius: 999px;
    background-color: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent);
    font-size: 12px;
    font-weight: 700;
}

.welcome__title {
    margin: 0;
    font-size: 24px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text-primary);
}

.welcome__desc {
    margin: 0;
    max-width: 540px;
    font-size: 13.5px;
    color: var(--text-secondary);
}

.welcome__cta-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 6px;
}

.welcome__shortcuts {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--text-muted);
}

.welcome__shortcut-item {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    line-height: 1;
}

.welcome__kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 2px;
    height: 22px;
    padding: 0 6px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: 11px;
    font-weight: 600;
    line-height: 1;
}

.welcome__kbd svg {
    flex-shrink: 0;
}

.confirm-backdrop {
    position: fixed;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background-color: var(--bg-backdrop);
    backdrop-filter: blur(4px);
    z-index: 70;
}

.confirm-backdrop--top {
    z-index: 80;
}

.confirm-dialog {
    display: flex;
    flex-direction: column;
    gap: 16px;
    width: 100%;
    max-width: 400px;
    padding: 18px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-panel);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-overlay);
}

.confirm-dialog__head {
    display: flex;
    align-items: flex-start;
    gap: 12px;
}

.confirm-dialog__icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    border-radius: var(--radius-sm);
    background-color: var(--status-danger-soft);
    color: var(--status-danger);
    flex-shrink: 0;
}

.confirm-dialog__icon--warn {
    background-color: var(--status-warn-soft);
    color: var(--status-warn);
}

.confirm-dialog__title {
    margin: 0 0 4px;
    font-size: 14.5px;
    font-weight: 650;
    color: var(--text-primary);
}

.confirm-dialog__desc {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.5;
}

.confirm-dialog__desc strong {
    color: var(--text-primary);
}

.confirm-dialog__tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
}

.confirm-dialog__tag {
    display: inline-flex;
    align-items: center;
    padding: 2px 7px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
}

.confirm-dialog__actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
}

.ops-toast {
    position: fixed;
    top: calc(var(--topbar-height) + 12px);
    left: 50%;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    gap: 7px;
    max-width: min(440px, calc(100vw - 32px));
    padding: 7px 13px;
    border-radius: 999px;
    background-color: var(--bg-floating);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-card);
    backdrop-filter: blur(8px);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    line-height: 1.3;
    pointer-events: none;
    z-index: 65;
}

.ops-toast__icon {
    flex-shrink: 0;
}

.ops-toast--success .ops-toast__icon {
    color: var(--status-online);
}

.ops-toast--info .ops-toast__icon {
    color: var(--status-info);
}

.ops-toast__text {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.ops-toast-enter-active,
.ops-toast-leave-active {
    transition: opacity var(--transition-base), transform var(--transition-base);
}

.ops-toast-enter-from,
.ops-toast-leave-to {
    opacity: 0;
    transform: translate(-50%, -6px);
}
</style>
