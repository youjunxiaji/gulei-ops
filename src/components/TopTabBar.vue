<script setup lang="ts">
import { computed } from 'vue';
import { NTab, NTabs, NTooltip } from 'naive-ui';
import { PanelLeft, RefreshCw, SlidersHorizontal } from '@lucide/vue';
import { workspaceStore } from '../stores/workspaceStore';

const openWorkspaces = workspaceStore.openWorkspaces;
const activeWorkspace = workspaceStore.activeWorkspace;
const activeWorkspaceId = computed(() => workspaceStore.state.activeWorkspaceId);
const sidebarCollapsed = computed(() => workspaceStore.state.sidebarCollapsed);

const getWorkspaceHostTooltip = (hostAlias: string): string => {
    const host = workspaceStore.getHostByAlias(hostAlias);
    if (!host) {
        return hostAlias;
    }
    const userPrefix = host.user ? `${host.user}@` : '';
    const portSuffix = host.port && host.port !== 22 ? `:${host.port}` : '';
    const endpoint = `${userPrefix}${host.hostname}${portSuffix}`;
    if (host.alias === host.hostname) {
        return endpoint;
    }
    return `${host.alias} · ${endpoint}`;
};

const handleToggleSidebar = (): void => {
    workspaceStore.toggleSidebar();
};

const handleSelectTab = (workspaceId: string | number): void => {
    void workspaceStore.openWorkspace(String(workspaceId));
};

const handleCloseTab = (workspaceId: string | number): void => {
    workspaceStore.requestCloseWorkspaceTab(String(workspaceId));
};

const handleTabAuxClick = (event: MouseEvent, workspaceId: string): void => {
    if (event.button === 1) {
        event.preventDefault();
        workspaceStore.requestCloseWorkspaceTab(workspaceId);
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

        <div class="topbar__tabs-area">
            <div v-if="openWorkspaces.length > 0" class="topbar__tabs">
                <NTabs
                    class="topbar__naive-tabs"
                    type="card"
                    size="small"
                    closable
                    :value="activeWorkspaceId ?? undefined"
                    @update:value="handleSelectTab"
                    @close="handleCloseTab"
                >
                    <NTab
                        v-for="ws in openWorkspaces"
                        :key="ws.id"
                        :name="ws.id"
                        tabindex="0"
                        @auxclick="handleTabAuxClick($event, ws.id)"
                        @keydown.enter.self.prevent="handleSelectTab(ws.id)"
                        @keydown.space.self.prevent="handleSelectTab(ws.id)"
                    >
                        <NTooltip placement="bottom" :delay="350">
                            <template #trigger>
                                <span class="topbar__tab-label">
                                    <span class="topbar__tab-dot" aria-hidden="true" />
                                    <span class="topbar__tab-name">{{ ws.name }}</span>
                                </span>
                            </template>
                            <div class="topbar__tooltip">
                                <div class="topbar__tooltip-title-row">
                                    <span class="topbar__tooltip-title">{{ ws.name }}</span>
                                    <span v-if="ws.group" class="topbar__tooltip-group">
                                        {{ ws.group }}
                                    </span>
                                </div>
                                <div class="topbar__tooltip-host mono">
                                    {{ getWorkspaceHostTooltip(ws.hostAlias) }}
                                </div>
                            </div>
                        </NTooltip>
                    </NTab>
                </NTabs>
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
    position: relative;
    display: flex;
    align-items: center;
    padding-right: 10px;
    margin-right: 8px;
    flex-shrink: 0;
}

.topbar__left::after {
    content: '';
    position: absolute;
    right: 0;
    top: 50%;
    width: 1px;
    height: 16px;
    transform: translateY(-50%);
    background-color: var(--border-subtle);
}

.topbar__toggle-btn.is-collapsed {
    color: var(--accent);
    background-color: var(--accent-soft);
}

.topbar__tabs-area {
    display: flex;
    align-items: flex-end;
    flex: 1 1 auto;
    min-width: 0;
    height: 100%;
}

.topbar__tabs {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 100%;
    margin-bottom: -1px;
}

.topbar__naive-tabs {
    width: auto;
    max-width: 100%;
}

.topbar__naive-tabs :deep(.n-tabs-nav-scroll-content) {
    min-width: 0;
}

.topbar__naive-tabs :deep(.n-tabs-pad),
.topbar__naive-tabs :deep(.n-tabs-scroll-padding) {
    display: none;
}

.topbar__naive-tabs :deep(.n-tabs-tab) {
    max-width: 200px;
    user-select: none;
}

.topbar__naive-tabs :deep(.n-tabs-tab:not(.n-tabs-tab--active):hover) {
    background-color: var(--bg-hover);
}

.topbar__naive-tabs :deep(.n-tabs-tab.n-tabs-tab--active) {
    background-color: var(--bg-card);
    border-bottom-color: var(--bg-card);
}

.topbar__naive-tabs :deep(.n-tabs-tab:focus-visible) {
    outline: 2px solid var(--accent-border);
    outline-offset: -2px;
}

.topbar__naive-tabs :deep(.n-tabs-tab__label) {
    min-width: 0;
    overflow: hidden;
}

.topbar__tab-label {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    max-width: 100%;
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
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.topbar__tooltip {
    display: flex;
    flex-direction: column;
    gap: 2px;
}

.topbar__tooltip-title-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
}

.topbar__tooltip-title {
    font-size: 12px;
    font-weight: 600;
    line-height: 1.35;
}

.topbar__tooltip-group {
    padding: 0 5px;
    border-radius: var(--radius-xs);
    background-color: var(--accent-soft);
    color: var(--accent);
    font-size: 10.5px;
    font-weight: 600;
    line-height: 1.5;
}

.topbar__tooltip-host {
    font-size: 11px;
    opacity: 0.82;
    line-height: 1.35;
}

.topbar__drag-spacer {
    flex: 1 0 36px;
    min-width: 36px;
    height: 100%;
}

.topbar__actions {
    position: relative;
    display: flex;
    align-items: center;
    gap: 4px;
    padding-left: 10px;
    margin-left: 4px;
    flex-shrink: 0;
}

.topbar__actions::before {
    content: '';
    position: absolute;
    left: 0;
    top: 50%;
    width: 1px;
    height: 16px;
    transform: translateY(-50%);
    background-color: var(--border-subtle);
}

.topbar__action-btn {
    color: var(--text-secondary);
}
</style>
