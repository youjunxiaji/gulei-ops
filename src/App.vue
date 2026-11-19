<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Channel } from '@tauri-apps/api/core';
import {
    AlertCircle,
    GripVertical,
    Layers,
    LogOut,
    Plus,
    Power,
    Server,
    Terminal as TerminalIcon,
    Trash2,
    X,
} from '@lucide/vue';
import HostsDrawer from './components/HostsDrawer.vue';
import Sidebar from './components/Sidebar.vue';
import SplitWorkspace from './components/SplitWorkspace.vue';
import TopTabBar from './components/TopTabBar.vue';
import WorkspaceModal from './components/WorkspaceModal.vue';
import { registerCloseGuard } from './services/tauriApi';
import { themeStore } from './stores/themeStore';
import { workspaceStore } from './stores/workspaceStore';
import { CloseRequestEvent, CloseRequestKind } from './types/ops';
import { ReorderAxis } from './types/ui';
import { formatRelativeTime } from './utils/format';
import { usePointerReorder } from './utils/usePointerReorder';

const welcomeScrollRef = ref<HTMLElement | null>(null);
const welcomeGridRef = ref<HTMLElement | null>(null);
const closeTabConfirmBtnRef = ref<HTMLButtonElement | null>(null);
const closeAppConfirmBtnRef = ref<HTMLButtonElement | null>(null);

const openWorkspaces = workspaceStore.openWorkspaces;
const orderedWorkspaces = workspaceStore.orderedWorkspaces;
const activeWorkspaceId = computed(() => workspaceStore.state.activeWorkspaceId);
const errorBanner = computed(() => workspaceStore.state.errorBanner);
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

const {
    displayItems: displayWelcomeWorkspaces,
    draggingId: draggingWelcomeId,
    draggingItem: draggingWelcomeItem,
    isDragging: isWelcomeReordering,
    floatingStyle: welcomeFloatingStyle,
    handleItemPointerDown: handleWelcomeCardPointerDown,
    consumeSuppressedClick: consumeWelcomeSuppressedClick,
} = usePointerReorder({
    getItems: () => orderedWorkspaces.value,
    containerRef: welcomeGridRef,
    scrollContainerRef: welcomeScrollRef,
    itemSelector: '.welcome-card',
    axis: ReorderAxis.Grid,
    onCommit: (orderedIds: string[]) => {
        void workspaceStore.reorderWorkspaces(orderedIds);
    },
});

const handleOpenWorkspace = (workspaceId: string): void => {
    if (consumeWelcomeSuppressedClick()) {
        return;
    }
    void workspaceStore.openWorkspace(workspaceId);
};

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
    void workspaceStore.init();
    initCloseGuard();
    window.addEventListener('keydown', handleGlobalKeyDown);
});

onBeforeUnmount(() => {
    window.removeEventListener('keydown', handleGlobalKeyDown);
});
</script>

<template>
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
                <div
                    v-if="openWorkspaces.length === 0"
                    ref="welcomeScrollRef"
                    class="welcome"
                >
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
                                    <span>{{ orderedWorkspaces.length === 0 ? '新建第一个工作区' : '新建工作区' }}</span>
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

                        <section v-if="orderedWorkspaces.length > 0" class="welcome__recent">
                            <div class="welcome__section-head">
                                <span>快速打开工作区</span>
                                <span class="welcome__section-meta tabular-nums">
                                    <template v-if="orderedWorkspaces.length > 1">
                                        拖拽可排序 ·
                                    </template>
                                    {{ orderedWorkspaces.length }} 个已保存
                                </span>
                            </div>

                            <div
                                ref="welcomeGridRef"
                                class="welcome__grid-wrap"
                                :class="{ 'is-reordering': isWelcomeReordering }"
                            >
                                <TransitionGroup
                                    name="welcome-reorder"
                                    tag="div"
                                    class="welcome__grid"
                                >
                                    <div
                                        v-for="ws in displayWelcomeWorkspaces"
                                        :key="ws.id"
                                        role="button"
                                        tabindex="0"
                                        class="welcome-card"
                                        :class="{ 'is-drag-source': draggingWelcomeId === ws.id }"
                                        @pointerdown="handleWelcomeCardPointerDown($event, ws.id)"
                                        @click="handleOpenWorkspace(ws.id)"
                                        @keydown.enter.prevent="handleOpenWorkspace(ws.id)"
                                        @keydown.space.prevent="handleOpenWorkspace(ws.id)"
                                    >
                                        <div class="welcome-card__top">
                                            <div class="welcome-card__title-group">
                                                <span
                                                    v-if="orderedWorkspaces.length > 1"
                                                    class="welcome-card__drag-handle"
                                                    aria-hidden="true"
                                                >
                                                    <GripVertical :size="13" :stroke-width="1.9" />
                                                </span>
                                                <span class="welcome-card__name" :title="ws.name">
                                                    {{ ws.name }}
                                                </span>
                                            </div>
                                            <span class="welcome-card__panels tabular-nums">
                                                <Layers :size="11" :stroke-width="2" />
                                                {{ ws.panels.length }} 面板
                                            </span>
                                        </div>
                                        <div class="welcome-card__bottom">
                                            <span class="welcome-card__host mono">
                                                <TerminalIcon :size="12" :stroke-width="1.9" />
                                                {{ ws.hostAlias }}
                                            </span>
                                            <span class="welcome-card__time tabular-nums">
                                                {{ formatRelativeTime(ws.lastUsedAt) }}
                                            </span>
                                        </div>
                                    </div>
                                </TransitionGroup>
                            </div>
                        </section>

                        <div class="welcome__shortcuts">
                            <span><kbd class="mono">⌘B</kbd> 切换侧边栏</span>
                            <span><kbd class="mono">⌘N</kbd> 新建工作区</span>
                            <span><kbd class="mono">⌘W</kbd> 关闭当前标签</span>
                            <span><kbd class="mono">⌘K</kbd> 清空当前终端</span>
                        </div>
                    </div>
                </div>
            </main>
        </div>

        <WorkspaceModal />
        <HostsDrawer />

        <!-- 拖拽欢迎页工作区卡片时的悬浮跟手预览 -->
        <Teleport to="body">
            <div
                v-if="draggingWelcomeItem"
                class="welcome-card-ghost"
                :style="welcomeFloatingStyle"
                aria-hidden="true"
            >
                <div class="welcome-card__top">
                    <div class="welcome-card__title-group">
                        <span class="welcome-card__drag-handle is-visible">
                            <GripVertical :size="13" :stroke-width="1.9" />
                        </span>
                        <span class="welcome-card__name">{{ draggingWelcomeItem.name }}</span>
                    </div>
                    <span class="welcome-card__panels tabular-nums">
                        <Layers :size="11" :stroke-width="2" />
                        {{ draggingWelcomeItem.panels.length }} 面板
                    </span>
                </div>
                <div class="welcome-card__bottom">
                    <span class="welcome-card__host mono">
                        <TerminalIcon :size="12" :stroke-width="1.9" />
                        {{ draggingWelcomeItem.hostAlias }}
                    </span>
                    <span class="welcome-card__time tabular-nums">
                        {{ formatRelativeTime(draggingWelcomeItem.lastUsedAt) }}
                    </span>
                </div>
            </div>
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
    max-width: 720px;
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

.welcome__recent {
    display: flex;
    flex-direction: column;
    gap: 10px;
}

.welcome__section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
}

.welcome__section-meta {
    font-weight: 500;
}

.welcome__grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 10px;
}

.welcome-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    text-align: left;
    cursor: pointer;
    transition: border-color var(--transition-fast), background-color var(--transition-fast), opacity var(--transition-fast);
}

.welcome__grid-wrap:not(.is-reordering) .welcome-card:hover {
    background-color: var(--bg-elevated);
    border-color: var(--accent-border);
}

.welcome-card.is-drag-source {
    border-style: dashed;
    border-color: var(--accent-border);
    background-color: var(--accent-soft);
    opacity: 0.42;
}

.welcome-reorder-move {
    transition: transform var(--transition-fast);
}

.welcome-card.is-drag-source.welcome-reorder-move {
    transition: none;
}

.welcome-card__top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.welcome-card__title-group {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
}

.welcome-card__drag-handle {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    margin-left: -4px;
    color: var(--text-muted);
    opacity: 0.35;
    cursor: grab;
    flex-shrink: 0;
    transition: opacity var(--transition-fast), color var(--transition-fast);
}

.welcome-card:hover .welcome-card__drag-handle,
.welcome-card:focus-visible .welcome-card__drag-handle,
.welcome-card__drag-handle.is-visible {
    opacity: 0.9;
}

.welcome-card__name {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.welcome-card-ghost {
    position: fixed;
    top: 0;
    left: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-radius: var(--radius-md);
    background-color: var(--bg-elevated);
    border: 1px solid var(--accent);
    box-shadow: var(--shadow-overlay);
    opacity: 0.96;
    pointer-events: none;
    z-index: 90;
    will-change: transform;
}

.welcome-card__panels {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: 10.5px;
    flex-shrink: 0;
}

.welcome-card__bottom {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-muted);
}

.welcome-card__host {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.welcome-card__time {
    flex-shrink: 0;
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

.welcome__shortcuts kbd {
    display: inline-block;
    padding: 1px 6px;
    margin-right: 4px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11px;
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
</style>
