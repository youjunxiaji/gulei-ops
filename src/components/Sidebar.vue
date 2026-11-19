<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { Copy, Pencil, Plus, Search, Server, Trash2, X } from '@lucide/vue';
import { workspaceStore } from '../stores/workspaceStore';
import { WorkspaceConfig } from '../types/ops';
import { formatRelativeTime } from '../utils/format';

const nowTick = ref<number>(Date.now());
let relativeTimer: ReturnType<typeof setInterval> | null = null;

const collapsed = computed(() => workspaceStore.state.sidebarCollapsed);
const hostsCount = computed(() => workspaceStore.state.hosts.length);
const sortedWorkspaces = workspaceStore.sortedWorkspaces;
const activeWorkspaceId = computed(() => workspaceStore.state.activeWorkspaceId);
const searchQuery = computed({
    get: () => workspaceStore.state.searchQuery,
    set: (value: string) => {
        workspaceStore.state.searchQuery = value;
    },
});

const getRelativeUsedLabel = (lastUsedAt: number): string => {
    void nowTick.value;
    return formatRelativeTime(lastUsedAt);
};

const handleOpenHostsDrawer = (): void => {
    workspaceStore.openHostsDrawer();
};

const handleCreateWorkspace = (): void => {
    workspaceStore.openCreateWorkspaceModal();
};

const handleOpenWorkspace = (workspaceId: string): void => {
    void workspaceStore.openWorkspace(workspaceId);
};

const handleEditWorkspace = (workspace: WorkspaceConfig): void => {
    workspaceStore.openEditWorkspaceModal(workspace);
};

const handleDuplicateWorkspace = (workspace: WorkspaceConfig): void => {
    void workspaceStore.duplicateWorkspace(workspace);
};

const handleRequestDelete = (workspace: WorkspaceConfig): void => {
    workspaceStore.requestDeleteWorkspace(workspace);
};

const handleClearSearch = (): void => {
    searchQuery.value = '';
};

onMounted(() => {
    relativeTimer = setInterval(() => {
        nowTick.value = Date.now();
    }, 30000);
});

onBeforeUnmount(() => {
    if (relativeTimer) {
        clearInterval(relativeTimer);
        relativeTimer = null;
    }
});
</script>

<template>
    <aside
        class="sidebar"
        :class="{ 'is-collapsed': collapsed }"
        :aria-hidden="collapsed"
        aria-label="工作区侧边栏"
    >
        <div class="sidebar__inner">
            <div class="sidebar__header">
                <div class="sidebar__brand">
                    <span class="sidebar__brand-prompt mono">&gt;_</span>
                    <span class="sidebar__brand-title">gulei-ops</span>
                </div>

                <button
                    type="button"
                    class="sidebar__hosts-btn"
                    title="查看 SSH 主机列表"
                    aria-label="查看 SSH 主机列表"
                    @click="handleOpenHostsDrawer"
                >
                    <Server :size="14" :stroke-width="1.8" />
                    <span class="sidebar__hosts-badge tabular-nums">{{ hostsCount }}</span>
                </button>
            </div>

            <div class="sidebar__controls">
                <div class="sidebar__search">
                    <Search class="sidebar__search-icon" :size="14" :stroke-width="1.8" />
                    <input
                        v-model="searchQuery"
                        type="text"
                        class="ops-input sidebar__search-input"
                        placeholder="搜索工作区或主机..."
                        aria-label="搜索工作区或主机"
                    />
                    <button
                        v-if="searchQuery"
                        type="button"
                        class="sidebar__search-clear"
                        aria-label="清空搜索"
                        title="清空搜索"
                        @click="handleClearSearch"
                    >
                        <X :size="12" :stroke-width="2" />
                    </button>
                </div>

                <button
                    type="button"
                    class="ops-btn ops-btn--primary sidebar__create-btn"
                    @click="handleCreateWorkspace"
                >
                    <Plus :size="15" :stroke-width="2.2" />
                    <span>新建工作区</span>
                </button>
            </div>

            <div class="sidebar__section-label">
                <span>工作区</span>
                <span class="sidebar__section-count tabular-nums">{{ sortedWorkspaces.length }}</span>
            </div>

            <div class="sidebar__list" role="list">
                <div
                    v-if="sortedWorkspaces.length === 0"
                    class="sidebar__empty"
                >
                    <p v-if="searchQuery">未找到匹配的工作区</p>
                    <p v-else>暂无工作区配置</p>
                    <span v-if="!searchQuery" class="sidebar__empty-hint">
                        点击上方按钮创建首个分屏工作区
                    </span>
                </div>

                <div
                    v-for="ws in sortedWorkspaces"
                    :key="ws.id"
                    role="listitem"
                    tabindex="0"
                    class="sidebar__item"
                    :class="{
                        'is-active': ws.id === activeWorkspaceId,
                        'is-open': workspaceStore.isWorkspaceOpen(ws.id),
                    }"
                    @click="handleOpenWorkspace(ws.id)"
                    @keydown.enter.prevent="handleOpenWorkspace(ws.id)"
                    @keydown.space.prevent="handleOpenWorkspace(ws.id)"
                >
                    <div class="sidebar__item-top">
                        <span
                            class="sidebar__item-dot"
                            :class="{ 'is-online': workspaceStore.isWorkspaceOpen(ws.id) }"
                            :title="workspaceStore.isWorkspaceOpen(ws.id) ? '已打开' : '未打开'"
                        />
                        <span class="sidebar__item-name" :title="ws.name">{{ ws.name }}</span>

                        <div class="sidebar__item-actions">
                            <button
                                type="button"
                                class="ops-icon-btn sidebar__mini-btn"
                                aria-label="编辑工作区"
                                title="编辑"
                                @click.stop="handleEditWorkspace(ws)"
                            >
                                <Pencil :size="12" :stroke-width="1.9" />
                            </button>
                            <button
                                type="button"
                                class="ops-icon-btn sidebar__mini-btn"
                                aria-label="复制工作区"
                                title="复制"
                                @click.stop="handleDuplicateWorkspace(ws)"
                            >
                                <Copy :size="12" :stroke-width="1.9" />
                            </button>
                            <button
                                type="button"
                                class="ops-icon-btn ops-icon-btn--danger sidebar__mini-btn"
                                aria-label="删除工作区"
                                title="删除"
                                @click.stop="handleRequestDelete(ws)"
                            >
                                <Trash2 :size="12" :stroke-width="1.9" />
                            </button>
                        </div>
                    </div>

                    <div class="sidebar__item-meta">
                        <span class="sidebar__item-host mono" :title="ws.hostAlias">
                            {{ ws.hostAlias }}
                        </span>
                        <span class="sidebar__item-tag tabular-nums">
                            {{ ws.panels.length }} 面板
                        </span>
                        <span class="sidebar__item-time tabular-nums">
                            {{ getRelativeUsedLabel(ws.lastUsedAt) }}
                        </span>
                    </div>
                </div>
            </div>
        </div>
    </aside>
</template>

<style scoped>
.sidebar {
    width: var(--sidebar-width);
    min-width: var(--sidebar-width);
    height: 100%;
    background-color: var(--bg-chrome);
    border-right: 1px solid var(--border-subtle);
    overflow: hidden;
    flex-shrink: 0;
    transition: width var(--transition-base), min-width var(--transition-base), border-color var(--transition-base);
}

.sidebar.is-collapsed {
    width: 0;
    min-width: 0;
    border-right-color: transparent;
}

.sidebar__inner {
    display: flex;
    flex-direction: column;
    width: var(--sidebar-width);
    height: 100%;
    padding: 12px 10px 10px;
}

.sidebar__header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 2px 12px;
    border-bottom: 1px solid var(--border-subtle);
}

.sidebar__brand {
    display: inline-flex;
    align-items: center;
    gap: 6px;
}

.sidebar__brand-prompt {
    color: var(--accent);
    font-size: 14px;
    font-weight: 700;
    letter-spacing: -0.04em;
}

.sidebar__brand-title {
    font-size: 14px;
    font-weight: 650;
    letter-spacing: -0.01em;
    color: var(--text-primary);
}

.sidebar__hosts-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast);
}

.sidebar__hosts-btn:hover {
    background-color: var(--bg-elevated);
    border-color: var(--border-strong);
    color: var(--text-primary);
}

.sidebar__hosts-badge {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent);
}

.sidebar__controls {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 0 12px;
}

.sidebar__search {
    position: relative;
    display: flex;
    align-items: center;
}

.sidebar__search-icon {
    position: absolute;
    left: 9px;
    color: var(--text-muted);
    pointer-events: none;
}

.sidebar__search-input {
    height: 30px;
    padding-left: 28px;
    padding-right: 24px;
    font-size: 12px;
}

.sidebar__search-clear {
    position: absolute;
    right: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-xs);
    color: var(--text-muted);
}

.sidebar__search-clear:hover {
    color: var(--text-primary);
    background-color: var(--bg-hover);
}

.sidebar__create-btn {
    width: 100%;
    height: 32px;
}

.sidebar__section-label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 4px 6px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    letter-spacing: 0.03em;
}

.sidebar__section-count {
    font-size: 11px;
    color: var(--text-muted);
}

.sidebar__list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding-right: 2px;
}

.sidebar__empty {
    padding: 24px 10px;
    text-align: center;
    color: var(--text-muted);
    font-size: 12px;
}

.sidebar__empty p {
    margin: 0 0 4px;
    color: var(--text-secondary);
}

.sidebar__empty-hint {
    font-size: 11.5px;
    color: var(--text-muted);
}

.sidebar__item {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background-color: transparent;
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast);
}

.sidebar__item:hover {
    background-color: rgba(148, 163, 184, 0.07);
    border-color: var(--border-subtle);
}

.sidebar__item.is-active {
    background-color: var(--bg-elevated);
    border-color: var(--accent-border);
}

.sidebar__item.is-active::before {
    content: '';
    position: absolute;
    left: 0;
    top: 7px;
    bottom: 7px;
    width: 2.5px;
    border-radius: 0 2px 2px 0;
    background-color: var(--accent);
}

.sidebar__item-top {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 20px;
}

.sidebar__item-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background-color: rgba(148, 163, 184, 0.25);
    flex-shrink: 0;
}

.sidebar__item-dot.is-online {
    background-color: var(--status-online);
    box-shadow: 0 0 6px rgba(34, 197, 94, 0.55);
}

.sidebar__item-name {
    flex: 1 1 auto;
    min-width: 0;
    font-size: 12.5px;
    font-weight: 550;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.sidebar__item-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--transition-fast);
}

.sidebar__item:hover .sidebar__item-actions,
.sidebar__item:focus-within .sidebar__item-actions {
    opacity: 1;
    pointer-events: auto;
}

.sidebar__mini-btn {
    width: 22px;
    height: 22px;
}

.sidebar__item-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-left: 13px;
    font-size: 11px;
    color: var(--text-muted);
}

.sidebar__item-host {
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 82px;
}

.sidebar__item-tag {
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background-color: rgba(148, 163, 184, 0.1);
    color: var(--text-secondary);
    font-size: 10.5px;
    flex-shrink: 0;
}

.sidebar__item-time {
    margin-left: auto;
    white-space: nowrap;
    font-size: 10.5px;
    color: var(--text-muted);
    flex-shrink: 0;
}
</style>
