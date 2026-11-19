<script setup lang="ts">
import { computed, ref } from 'vue';
import { PanelLeft, RefreshCw, SlidersHorizontal, X } from '@lucide/vue';
import { workspaceStore } from '../stores/workspaceStore';

const tabsScrollRef = ref<HTMLElement | null>(null);

const openWorkspaces = workspaceStore.openWorkspaces;
const activeWorkspace = workspaceStore.activeWorkspace;
const activeWorkspaceId = computed(() => workspaceStore.state.activeWorkspaceId);
const sidebarCollapsed = computed(() => workspaceStore.state.sidebarCollapsed);

const handleToggleSidebar = (): void => {
    workspaceStore.toggleSidebar();
};

const handleSelectTab = (workspaceId: string): void => {
    void workspaceStore.openWorkspace(workspaceId);
};

const handleCloseTab = (workspaceId: string): void => {
    workspaceStore.requestCloseWorkspaceTab(workspaceId);
};

const handleTabAuxClick = (event: MouseEvent, workspaceId: string): void => {
    if (event.button === 1) {
        event.preventDefault();
        workspaceStore.requestCloseWorkspaceTab(workspaceId);
    }
};

const handleTabWheel = (event: WheelEvent): void => {
    const container = tabsScrollRef.value;
    if (!container) {
        return;
    }
    if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
        container.scrollLeft += event.deltaY;
    }
};

const handleEditActiveWorkspace = (): void => {
    if (!activeWorkspace.value) {
        return;
    }
    workspaceStore.openEditWorkspaceModal(activeWorkspace.value);
};

const handleReconnectAll = (): void => {
    if (!activeWorkspace.value) {
        return;
    }
    workspaceStore.triggerWorkspaceReconnect(activeWorkspace.value.id);
};
</script>

<template>
    <header class="topbar" role="banner">
        <!-- macOS 交通灯避让拖拽区 -->
        <div class="topbar__traffic-drag" data-tauri-drag-region />

        <div class="topbar__left">
            <button
                type="button"
                class="ops-icon-btn topbar__toggle-btn"
                :class="{ 'is-collapsed': sidebarCollapsed }"
                :aria-label="sidebarCollapsed ? '展开侧边栏' : '收起侧边栏'"
                :title="sidebarCollapsed ? '展开侧边栏 (⌘B)' : '收起侧边栏 (⌘B)'"
                @click="handleToggleSidebar"
            >
                <PanelLeft :size="16" :stroke-width="1.8" />
            </button>
        </div>

        <div
            ref="tabsScrollRef"
            class="topbar__tabs"
            role="tablist"
            aria-label="已打开的工作区标签"
            @wheel.passive="handleTabWheel"
        >
            <div
                v-for="ws in openWorkspaces"
                :key="ws.id"
                role="tab"
                tabindex="0"
                class="topbar__tab"
                :class="{ 'is-active': ws.id === activeWorkspaceId }"
                :aria-selected="ws.id === activeWorkspaceId"
                :title="`${ws.name} (${ws.hostAlias})`"
                @click="handleSelectTab(ws.id)"
                @keydown.enter.prevent="handleSelectTab(ws.id)"
                @keydown.space.prevent="handleSelectTab(ws.id)"
                @auxclick="handleTabAuxClick($event, ws.id)"
            >
                <span class="topbar__tab-dot" aria-hidden="true" />
                <span class="topbar__tab-name">{{ ws.name }}</span>
                <span class="topbar__tab-host mono">{{ ws.hostAlias }}</span>
                <button
                    type="button"
                    class="topbar__tab-close"
                    :aria-label="`关闭工作区 ${ws.name}`"
                    title="关闭标签页 (⌘W)"
                    @click.stop="handleCloseTab(ws.id)"
                >
                    <X :size="12" :stroke-width="2" />
                </button>
            </div>

            <!-- 标签栏尾部可拖拽空白区 -->
            <div class="topbar__drag-spacer" data-tauri-drag-region />
        </div>

        <div v-if="activeWorkspace" class="topbar__actions">
            <button
                type="button"
                class="ops-btn ops-btn--ghost ops-btn--sm topbar__action-btn"
                title="编辑当前工作区"
                aria-label="编辑当前工作区"
                @click="handleEditActiveWorkspace"
            >
                <SlidersHorizontal :size="14" :stroke-width="1.8" />
                <span>编辑</span>
            </button>
            <button
                type="button"
                class="ops-btn ops-btn--ghost ops-btn--sm topbar__action-btn"
                title="重连当前工作区全部面板"
                aria-label="重连全部面板"
                @click="handleReconnectAll"
            >
                <RefreshCw :size="14" :stroke-width="1.8" />
                <span>重连全部</span>
            </button>
        </div>
    </header>
</template>

<style scoped>
.topbar {
    position: relative;
    display: flex;
    align-items: center;
    height: var(--topbar-height);
    padding-left: 78px;
    padding-right: 10px;
    background-color: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
    z-index: 20;
}

.topbar__traffic-drag {
    position: absolute;
    top: 0;
    left: 0;
    width: 78px;
    height: 100%;
}

.topbar__left {
    display: flex;
    align-items: center;
    padding-right: 8px;
    margin-right: 4px;
    border-right: 1px solid var(--border-subtle);
    flex-shrink: 0;
}

.topbar__toggle-btn.is-collapsed {
    color: var(--accent);
    background-color: var(--accent-soft);
}

.topbar__tabs {
    display: flex;
    align-items: stretch;
    flex: 1 1 auto;
    min-width: 0;
    height: 100%;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
}

.topbar__tabs::-webkit-scrollbar {
    display: none;
}

.topbar__tab {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 100%;
    max-width: 220px;
    min-width: 112px;
    padding: 0 8px 0 12px;
    color: var(--text-secondary);
    border-right: 1px solid var(--border-subtle);
    cursor: pointer;
    flex-shrink: 0;
    transition: background-color var(--transition-fast), color var(--transition-fast);
}

.topbar__tab:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
}

.topbar__tab.is-active {
    background-color: var(--bg-panel);
    color: var(--text-primary);
}

.topbar__tab.is-active::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 2px;
    background-color: var(--accent);
}

.topbar__tab-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background-color: var(--status-online);
    box-shadow: 0 0 6px var(--status-online-glow);
    flex-shrink: 0;
}

.topbar__tab-name {
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.topbar__tab-host {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 72px;
}

.topbar__tab.is-active .topbar__tab-host {
    color: var(--text-secondary);
}

.topbar__tab-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    margin-left: auto;
    border-radius: var(--radius-xs);
    color: var(--text-muted);
    opacity: 0.72;
    flex-shrink: 0;
    transition: background-color var(--transition-fast), color var(--transition-fast), opacity var(--transition-fast);
}

.topbar__tab:hover .topbar__tab-close,
.topbar__tab.is-active .topbar__tab-close {
    opacity: 1;
}

.topbar__tab-close:hover {
    background-color: var(--bg-hover-strong);
    color: var(--text-primary);
}

.topbar__drag-spacer {
    flex: 1 1 36px;
    min-width: 24px;
    height: 100%;
}

.topbar__actions {
    display: flex;
    align-items: center;
    gap: 4px;
    padding-left: 8px;
    border-left: 1px solid var(--border-subtle);
    flex-shrink: 0;
}

.topbar__action-btn {
    color: var(--text-secondary);
}
</style>
