<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
    ChevronRight,
    ChevronsDownUp,
    ChevronsUpDown,
    Copy,
    Folder,
    FolderMinus,
    FolderOpen,
    FolderPlus,
    GripVertical,
    Inbox,
    Pencil,
    Plus,
    RefreshCw,
    Search,
    Server,
    Trash2,
    X,
} from '@lucide/vue';
import {
    SIDEBAR_MAX_WIDTH,
    SIDEBAR_MIN_WIDTH,
    workspaceStore,
} from '../stores/workspaceStore';
import { windowStateStore } from '../stores/windowStateStore';
import { WorkspaceConfig } from '../types/ops';
import {
    DropInsertEdge,
    SidebarDragKind,
    SidebarDropTargetKind,
    WorkspaceGroupSection,
} from '../types/ui';
import { formatRelativeTime } from '../utils/format';
import { useGroupedSidebarDrag } from '../utils/useGroupedSidebarDrag';
import { usePointerReorder } from '../utils/usePointerReorder';

const RESIZE_KEYBOARD_STEP_PX = 12;
const REFRESH_MIN_SPIN_MS = 450;

const nowTick = ref<number>(Date.now());
const sidebarListRef = ref<HTMLElement | null>(null);
const resizingSidebar = ref<boolean>(false);
const refreshAnimating = ref<boolean>(false);

let relativeTimer: ReturnType<typeof setInterval> | null = null;
let refreshSpinTimer: ReturnType<typeof setTimeout> | null = null;
let resizeStartX = 0;
let resizeStartWidth = 0;

const collapsed = computed(() => workspaceStore.state.sidebarCollapsed);
const sidebarWidth = computed(() => workspaceStore.state.sidebarWidth);
const hostsCount = computed(() => workspaceStore.state.hosts.length);
const refreshing = computed(() => workspaceStore.state.refreshing);
const isRefreshingIcon = computed(() => refreshing.value || refreshAnimating.value);
const filteredWorkspaces = workspaceStore.filteredWorkspaces;
const hasGroups = workspaceStore.hasGroups;
const groupedSections = workspaceStore.groupedSections;
const allGroupsCollapsed = workspaceStore.allGroupsCollapsed;
const activeWorkspaceId = computed(() => workspaceStore.state.activeWorkspaceId);
const searchQuery = computed({
    get: () => workspaceStore.state.searchQuery,
    set: (value: string) => {
        workspaceStore.state.searchQuery = value;
    },
});
const isSearching = computed<boolean>(() => searchQuery.value.trim().length > 0);
const namedGroupsCount = computed<number>(
    () => groupedSections.value.filter((section) => !section.isUngrouped).length,
);
const canDragGroup = computed<boolean>(() => !isSearching.value && namedGroupsCount.value > 1);
const canDragGroupedWorkspace = computed<boolean>(
    () => !isSearching.value && workspaceStore.state.workspaces.length > 0,
);

// 无分组时沿用平铺列表实时重排
const {
    displayItems: flatDisplayWorkspaces,
    draggingId: flatDraggingId,
    draggingItem: flatDraggingItem,
    isDragging: isFlatReordering,
    floatingStyle: flatFloatingStyle,
    handleItemPointerDown: handleFlatItemPointerDown,
    consumeSuppressedClick: consumeFlatSuppressedClick,
} = usePointerReorder({
    getItems: () => filteredWorkspaces.value,
    containerRef: sidebarListRef,
    itemSelector: '.sidebar__item--flat',
    onCommit: (orderedIds: string[]) => {
        void workspaceStore.reorderWorkspaces(orderedIds);
    },
});

// 有分组时使用支持组内排序、跨组移动、拖入折叠组、移出分组与整组排序的拖拽器
const {
    dragKind: groupedDragKind,
    isDragging: isGroupedDragging,
    draggingWorkspaceId: groupedDraggingWorkspaceId,
    draggingWorkspace: groupedDraggingWorkspace,
    draggingGroupKey,
    draggingGroupSection,
    dropTarget,
    showUngroupDropZone,
    floatingStyle: groupedFloatingStyle,
    floatingTargetLabel,
    handleWorkspacePointerDown: handleGroupedWorkspacePointerDown,
    handleGroupPointerDown,
    consumeSuppressedClick: consumeGroupedSuppressedClick,
} = useGroupedSidebarDrag({
    containerRef: sidebarListRef,
    getSections: () => groupedSections.value,
    getWorkspaces: () => workspaceStore.state.workspaces,
    isDisabled: () => isSearching.value || !hasGroups.value,
    isGroupCollapsed: (groupKey: string) => workspaceStore.isGroupCollapsed(groupKey),
    onAutoExpandGroup: (groupKey: string) => {
        workspaceStore.setGroupCollapsed(groupKey, false);
    },
    onCommitWorkspaceMove: (workspaceId: string, targetGroup: string, orderedIds: string[]) => {
        void workspaceStore.moveWorkspaceAndReorder(workspaceId, targetGroup, orderedIds);
    },
    onCommitGroupReorder: (orderedGroupNames: string[]) => {
        void workspaceStore.reorderGroups(orderedGroupNames);
    },
});

const isReordering = computed<boolean>(() => isFlatReordering.value || isGroupedDragging.value);
const visibleWorkspaceCount = computed<number>(() =>
    hasGroups.value ? filteredWorkspaces.value.length : flatDisplayWorkspaces.value.length,
);

const isSectionCollapsed = (groupKey: string): boolean =>
    workspaceStore.isGroupCollapsed(groupKey);

const isItemDropEdge = (workspaceId: string, edge: DropInsertEdge): boolean => {
    const target = dropTarget.value;
    return (
        target?.kind === SidebarDropTargetKind.Item &&
        target.targetWorkspaceId === workspaceId &&
        target.edge === edge
    );
};

const isGroupHeaderDropTarget = (groupKey: string): boolean => {
    const target = dropTarget.value;
    return target?.kind === SidebarDropTargetKind.GroupHeader && target.groupKey === groupKey;
};

const isGroupSlotDropEdge = (groupKey: string, edge: DropInsertEdge): boolean => {
    const target = dropTarget.value;
    return (
        target?.kind === SidebarDropTargetKind.GroupSlot &&
        target.targetGroupKey === groupKey &&
        target.edge === edge
    );
};

const isUngroupZoneActive = computed<boolean>(
    () => dropTarget.value?.kind === SidebarDropTargetKind.UngroupedZone,
);

const getRelativeUsedLabel = (lastUsedAt: number): string => {
    void nowTick.value;
    return formatRelativeTime(lastUsedAt);
};

const handleOpenHostsDrawer = (): void => {
    workspaceStore.openHostsDrawer();
};

const handleCreateWorkspace = (group = ''): void => {
    workspaceStore.openCreateWorkspaceModal(null, group);
};

const handleOpenCreateGroupModal = (): void => {
    workspaceStore.openCreateGroupModal();
};

const handleOpenWorkspace = (workspaceId: string): void => {
    if (consumeFlatSuppressedClick() || consumeGroupedSuppressedClick()) {
        return;
    }
    void workspaceStore.openWorkspace(workspaceId);
};

const handleToggleGroup = (groupKey: string): void => {
    if (consumeGroupedSuppressedClick() || isSearching.value) {
        return;
    }
    workspaceStore.toggleGroupCollapsed(groupKey);
};

const handleToggleAllGroups = (): void => {
    workspaceStore.setAllGroupsCollapsed(!allGroupsCollapsed.value);
};

const handleCreateInSection = (section: WorkspaceGroupSection): void => {
    handleCreateWorkspace(section.isUngrouped ? '' : section.name);
};

const handleRenameGroup = (groupName: string): void => {
    workspaceStore.requestRenameGroup(groupName);
};

const handleRequestUngroup = (groupName: string): void => {
    workspaceStore.requestUngroup(groupName);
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

const handleRefreshWorkspaces = (): void => {
    if (refreshing.value) {
        return;
    }
    refreshAnimating.value = true;
    if (refreshSpinTimer) {
        clearTimeout(refreshSpinTimer);
    }
    refreshSpinTimer = setTimeout(() => {
        refreshAnimating.value = false;
        refreshSpinTimer = null;
    }, REFRESH_MIN_SPIN_MS);
    void workspaceStore.refreshAll();
};

const handleSidebarResizeMove = (event: PointerEvent): void => {
    if (!resizingSidebar.value) {
        return;
    }
    const deltaX = event.clientX - resizeStartX;
    workspaceStore.setSidebarWidth(resizeStartWidth + deltaX, false);
};

const stopSidebarResize = (persist: boolean): void => {
    if (!resizingSidebar.value) {
        return;
    }
    resizingSidebar.value = false;
    if (persist) {
        workspaceStore.setSidebarWidth(sidebarWidth.value, true);
    }
    document.body.style.cursor = '';
    document.body.style.userSelect = '';
    window.removeEventListener('pointermove', handleSidebarResizeMove);
    window.removeEventListener('pointerup', handleSidebarResizeEnd);
    window.removeEventListener('pointercancel', handleSidebarResizeCancel);
};

const handleSidebarResizeEnd = (): void => {
    stopSidebarResize(true);
};

const handleSidebarResizeCancel = (): void => {
    stopSidebarResize(true);
};

const startSidebarResize = (event: PointerEvent): void => {
    if (event.button !== 0 || collapsed.value) {
        return;
    }
    event.preventDefault();
    resizeStartX = event.clientX;
    resizeStartWidth = sidebarWidth.value;
    resizingSidebar.value = true;
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';

    window.addEventListener('pointermove', handleSidebarResizeMove);
    window.addEventListener('pointerup', handleSidebarResizeEnd);
    window.addEventListener('pointercancel', handleSidebarResizeCancel);
};

const handleResetSidebarWidth = (): void => {
    workspaceStore.resetSidebarWidth();
};

const handleResizerKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'ArrowLeft') {
        event.preventDefault();
        workspaceStore.setSidebarWidth(sidebarWidth.value - RESIZE_KEYBOARD_STEP_PX, true);
    } else if (event.key === 'ArrowRight') {
        event.preventDefault();
        workspaceStore.setSidebarWidth(sidebarWidth.value + RESIZE_KEYBOARD_STEP_PX, true);
    } else if (event.key === 'Home') {
        event.preventDefault();
        workspaceStore.resetSidebarWidth();
    }
};

const handleWindowResize = (): void => {
    workspaceStore.setSidebarWidth(sidebarWidth.value, false);
};

const isRelativeClockActive = computed<boolean>(
    () => windowStateStore.isActive.value && !collapsed.value,
);

const stopRelativeTimer = (): void => {
    if (relativeTimer) {
        clearInterval(relativeTimer);
        relativeTimer = null;
    }
};

const syncRelativeTimer = (): void => {
    if (!isRelativeClockActive.value) {
        stopRelativeTimer();
        return;
    }
    nowTick.value = Date.now();
    if (!relativeTimer) {
        relativeTimer = setInterval(() => {
            nowTick.value = Date.now();
        }, 30000);
    }
};

watch(isRelativeClockActive, () => {
    syncRelativeTimer();
});

onMounted(() => {
    syncRelativeTimer();
    window.addEventListener('resize', handleWindowResize);
});

onBeforeUnmount(() => {
    stopSidebarResize(false);
    window.removeEventListener('resize', handleWindowResize);
    stopRelativeTimer();
    if (refreshSpinTimer) {
        clearTimeout(refreshSpinTimer);
        refreshSpinTimer = null;
    }
});
</script>

<template>
    <aside
        class="sidebar"
        :class="{
            'is-collapsed': collapsed,
            'is-resizing': resizingSidebar,
        }"
        :style="{ '--sidebar-current-width': `${sidebarWidth}px` }"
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
                        placeholder="搜索工作区、分组或主机..."
                        aria-label="搜索工作区、分组或主机"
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

                <div class="sidebar__action-row">
                    <button
                        type="button"
                        class="ops-btn ops-btn--primary sidebar__create-btn"
                        @click="handleCreateWorkspace()"
                    >
                        <Plus :size="15" :stroke-width="2.2" />
                        <span>新建工作区</span>
                    </button>
                    <button
                        type="button"
                        class="ops-btn ops-btn--secondary sidebar__group-create-btn"
                        title="新建分组并批量分配工作区"
                        aria-label="新建分组"
                        @click="handleOpenCreateGroupModal"
                    >
                        <FolderPlus :size="14" :stroke-width="1.9" />
                        <span>分组</span>
                    </button>
                </div>
            </div>

            <div class="sidebar__section-label">
                <span>工作区</span>
                <div class="sidebar__section-meta">
                    <span class="sidebar__section-count tabular-nums">{{ visibleWorkspaceCount }}</span>
                    <button
                        v-if="hasGroups && !isSearching"
                        type="button"
                        class="ops-icon-btn sidebar__refresh-btn"
                        :title="allGroupsCollapsed ? '展开全部分组' : '折叠全部分组'"
                        :aria-label="allGroupsCollapsed ? '展开全部分组' : '折叠全部分组'"
                        @click="handleToggleAllGroups"
                    >
                        <ChevronsUpDown v-if="allGroupsCollapsed" :size="12" :stroke-width="2" />
                        <ChevronsDownUp v-else :size="12" :stroke-width="2" />
                    </button>
                    <button
                        type="button"
                        class="ops-icon-btn sidebar__refresh-btn"
                        :disabled="refreshing"
                        title="刷新工作区与 SSH 主机列表"
                        aria-label="刷新工作区与 SSH 主机列表"
                        @click="handleRefreshWorkspaces"
                    >
                        <RefreshCw
                            :size="12"
                            :stroke-width="2"
                            :class="{ 'ops-spin': isRefreshingIcon }"
                        />
                    </button>
                </div>
            </div>

            <div
                ref="sidebarListRef"
                class="sidebar__list"
                :class="{ 'is-reordering': isReordering }"
                role="list"
            >
                <div v-if="visibleWorkspaceCount === 0" class="sidebar__empty">
                    <p v-if="searchQuery">未找到匹配的工作区</p>
                    <p v-else>暂无工作区配置</p>
                    <span v-if="!searchQuery" class="sidebar__empty-hint">
                        点击上方按钮创建首个分屏工作区
                    </span>
                </div>

                <!-- 分组模式：至少存在 1 个命名分组时按折叠分组渲染 -->
                <div v-else-if="hasGroups" class="sidebar__groups">
                    <section
                        v-for="section in groupedSections"
                        :key="section.key"
                        class="sidebar__group"
                        :class="{
                            'is-ungrouped': section.isUngrouped,
                            'is-group-drag-source': draggingGroupKey === section.key,
                            'is-group-drop-before': isGroupSlotDropEdge(
                                section.key,
                                DropInsertEdge.Before,
                            ),
                            'is-group-drop-after': isGroupSlotDropEdge(
                                section.key,
                                DropInsertEdge.After,
                            ),
                        }"
                        :data-drag-group-section="section.isUngrouped ? undefined : section.key"
                    >
                        <div
                            role="button"
                            tabindex="0"
                            class="sidebar__group-header"
                            :class="{
                                'is-collapsed': isSectionCollapsed(section.key),
                                'is-drop-target': isGroupHeaderDropTarget(section.key),
                                'is-draggable': !section.isUngrouped && canDragGroup,
                            }"
                            :aria-expanded="!isSectionCollapsed(section.key)"
                            :data-drag-group-header="section.key"
                            @pointerdown="handleGroupPointerDown($event, section.key)"
                            @click="handleToggleGroup(section.key)"
                            @keydown.enter.prevent="handleToggleGroup(section.key)"
                            @keydown.space.prevent="handleToggleGroup(section.key)"
                        >
                            <span
                                v-if="!section.isUngrouped && canDragGroup"
                                class="sidebar__group-drag"
                                aria-hidden="true"
                            >
                                <GripVertical :size="11" :stroke-width="1.9" />
                            </span>

                            <ChevronRight
                                class="sidebar__group-chevron"
                                :class="{ 'is-expanded': !isSectionCollapsed(section.key) }"
                                :size="13"
                                :stroke-width="2"
                            />

                            <Inbox
                                v-if="section.isUngrouped"
                                class="sidebar__group-icon is-ungrouped"
                                :size="13"
                                :stroke-width="1.85"
                            />
                            <Folder
                                v-else-if="isSectionCollapsed(section.key)"
                                class="sidebar__group-icon"
                                :size="13"
                                :stroke-width="1.85"
                            />
                            <FolderOpen
                                v-else
                                class="sidebar__group-icon is-open"
                                :size="13"
                                :stroke-width="1.85"
                            />

                            <span class="sidebar__group-name" :title="section.name">
                                {{ section.name }}
                            </span>

                            <span
                                v-if="isSectionCollapsed(section.key) && section.openCount > 0"
                                class="sidebar__group-open-dot"
                                :title="`该分组有 ${section.openCount} 个已打开的工作区`"
                            />

                            <span class="sidebar__group-count tabular-nums">
                                {{
                                    isSearching
                                        ? `${section.workspaces.length}/${section.totalCount}`
                                        : section.totalCount
                                }}
                            </span>

                            <div class="sidebar__group-actions">
                                <button
                                    type="button"
                                    class="ops-icon-btn sidebar__group-btn"
                                    :aria-label="
                                        section.isUngrouped
                                            ? '新建未分组工作区'
                                            : `在分组「${section.name}」下新建工作区`
                                    "
                                    :title="
                                        section.isUngrouped
                                            ? '新建未分组工作区'
                                            : `在「${section.name}」下新建`
                                    "
                                    @click.stop="handleCreateInSection(section)"
                                >
                                    <Plus :size="12" :stroke-width="2" />
                                </button>
                                <button
                                    v-if="!section.isUngrouped"
                                    type="button"
                                    class="ops-icon-btn sidebar__group-btn"
                                    :aria-label="`重命名分组「${section.name}」`"
                                    title="重命名分组"
                                    @click.stop="handleRenameGroup(section.name)"
                                >
                                    <Pencil :size="11.5" :stroke-width="1.9" />
                                </button>
                                <button
                                    v-if="!section.isUngrouped"
                                    type="button"
                                    class="ops-icon-btn ops-icon-btn--danger sidebar__group-btn"
                                    :aria-label="`解散分组「${section.name}」`"
                                    title="解散分组（成员移至未分组）"
                                    @click.stop="handleRequestUngroup(section.name)"
                                >
                                    <FolderMinus :size="12" :stroke-width="1.9" />
                                </button>
                            </div>
                        </div>

                        <div v-show="!isSectionCollapsed(section.key)" class="sidebar__group-items">
                            <div
                                v-for="ws in section.workspaces"
                                :key="ws.id"
                                role="listitem"
                                tabindex="0"
                                class="sidebar__item sidebar__item--grouped"
                                :class="{
                                    'is-active': ws.id === activeWorkspaceId,
                                    'is-open': workspaceStore.isWorkspaceOpen(ws.id),
                                    'is-drag-source': groupedDraggingWorkspaceId === ws.id,
                                    'is-drop-before': isItemDropEdge(ws.id, DropInsertEdge.Before),
                                    'is-drop-after': isItemDropEdge(ws.id, DropInsertEdge.After),
                                }"
                                :data-drag-workspace-id="ws.id"
                                :data-drag-workspace-group="section.key"
                                @pointerdown="handleGroupedWorkspacePointerDown($event, ws.id)"
                                @click="handleOpenWorkspace(ws.id)"
                                @keydown.enter.prevent="handleOpenWorkspace(ws.id)"
                                @keydown.space.prevent="handleOpenWorkspace(ws.id)"
                            >
                                <div class="sidebar__item-top">
                                    <span
                                        v-if="canDragGroupedWorkspace"
                                        class="sidebar__drag-handle"
                                        aria-hidden="true"
                                    >
                                        <GripVertical :size="12" :stroke-width="1.9" />
                                    </span>
                                    <span
                                        class="sidebar__item-dot"
                                        :class="{ 'is-online': workspaceStore.isWorkspaceOpen(ws.id) }"
                                        :title="workspaceStore.isWorkspaceOpen(ws.id) ? '已打开' : '未打开'"
                                    />
                                    <span class="sidebar__item-name" :title="ws.name">
                                        {{ ws.name }}
                                    </span>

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
                    </section>

                    <!-- 当所有工作区均已分组且正在拖拽某个分组内工作区时，展示底部移出分组投放区 -->
                    <div
                        v-if="showUngroupDropZone"
                        data-drop-ungroup-zone="true"
                        class="sidebar__ungroup-zone"
                        :class="{ 'is-active': isUngroupZoneActive }"
                    >
                        <Inbox :size="13" :stroke-width="1.9" />
                        <span>拖至此处移出分组（未分组）</span>
                    </div>
                </div>

                <!-- 平铺模式：尚未配置任何分组时保持简洁单层列表 -->
                <TransitionGroup
                    v-else
                    name="sidebar-reorder"
                    tag="div"
                    class="sidebar__list-inner"
                >
                    <div
                        v-for="ws in flatDisplayWorkspaces"
                        :key="ws.id"
                        role="listitem"
                        tabindex="0"
                        class="sidebar__item sidebar__item--flat"
                        :class="{
                            'is-active': ws.id === activeWorkspaceId,
                            'is-open': workspaceStore.isWorkspaceOpen(ws.id),
                            'is-drag-source': flatDraggingId === ws.id,
                        }"
                        @pointerdown="handleFlatItemPointerDown($event, ws.id)"
                        @click="handleOpenWorkspace(ws.id)"
                        @keydown.enter.prevent="handleOpenWorkspace(ws.id)"
                        @keydown.space.prevent="handleOpenWorkspace(ws.id)"
                    >
                        <div class="sidebar__item-top">
                            <span
                                v-if="flatDisplayWorkspaces.length > 1"
                                class="sidebar__drag-handle"
                                aria-hidden="true"
                            >
                                <GripVertical :size="12" :stroke-width="1.9" />
                            </span>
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
                </TransitionGroup>
            </div>
        </div>
    </aside>

    <!-- 左侧导航栏右缘拖拽调宽手柄 -->
    <div
        v-show="!collapsed"
        role="separator"
        aria-orientation="vertical"
        aria-label="拖动调整导航栏宽度"
        :aria-valuemin="SIDEBAR_MIN_WIDTH"
        :aria-valuemax="SIDEBAR_MAX_WIDTH"
        :aria-valuenow="sidebarWidth"
        tabindex="0"
        title="拖动调整宽度，双击恢复默认"
        class="sidebar-resizer"
        :class="{ 'is-active': resizingSidebar }"
        @pointerdown="startSidebarResize"
        @dblclick="handleResetSidebarWidth"
        @keydown="handleResizerKeyDown"
    >
        <span class="sidebar-resizer__bar" />
    </div>

    <!-- 平铺模式拖拽工作区条目时的悬浮跟手预览 -->
    <Teleport to="body">
        <div
            v-if="flatDraggingItem"
            class="sidebar-item-ghost"
            :style="flatFloatingStyle"
            aria-hidden="true"
        >
            <div class="sidebar__item-top">
                <span class="sidebar__drag-handle is-visible">
                    <GripVertical :size="12" :stroke-width="1.9" />
                </span>
                <span
                    class="sidebar__item-dot"
                    :class="{ 'is-online': workspaceStore.isWorkspaceOpen(flatDraggingItem.id) }"
                />
                <span class="sidebar__item-name">{{ flatDraggingItem.name }}</span>
            </div>
            <div class="sidebar__item-meta">
                <span class="sidebar__item-host mono">{{ flatDraggingItem.hostAlias }}</span>
                <span class="sidebar__item-tag tabular-nums">
                    {{ flatDraggingItem.panels.length }} 面板
                </span>
                <span class="sidebar__item-time tabular-nums">
                    {{ getRelativeUsedLabel(flatDraggingItem.lastUsedAt) }}
                </span>
            </div>
        </div>
    </Teleport>

    <!-- 分组模式拖拽工作区条目时的悬浮跟手预览 -->
    <Teleport to="body">
        <div
            v-if="groupedDragKind === SidebarDragKind.Workspace && groupedDraggingWorkspace"
            class="sidebar-item-ghost"
            :style="groupedFloatingStyle"
            aria-hidden="true"
        >
            <div class="sidebar__item-top">
                <span class="sidebar__drag-handle is-visible">
                    <GripVertical :size="12" :stroke-width="1.9" />
                </span>
                <span
                    class="sidebar__item-dot"
                    :class="{
                        'is-online': workspaceStore.isWorkspaceOpen(groupedDraggingWorkspace.id),
                    }"
                />
                <span class="sidebar__item-name">{{ groupedDraggingWorkspace.name }}</span>
                <span v-if="floatingTargetLabel" class="sidebar-item-ghost__target">
                    移至 {{ floatingTargetLabel }}
                </span>
            </div>
            <div class="sidebar__item-meta">
                <span class="sidebar__item-host mono">{{ groupedDraggingWorkspace.hostAlias }}</span>
                <span class="sidebar__item-tag tabular-nums">
                    {{ groupedDraggingWorkspace.panels.length }} 面板
                </span>
                <span class="sidebar__item-time tabular-nums">
                    {{ getRelativeUsedLabel(groupedDraggingWorkspace.lastUsedAt) }}
                </span>
            </div>
        </div>
    </Teleport>

    <!-- 分组模式整组拖拽排序时的悬浮跟手预览 -->
    <Teleport to="body">
        <div
            v-if="groupedDragKind === SidebarDragKind.Group && draggingGroupSection"
            class="sidebar-group-ghost"
            :style="groupedFloatingStyle"
            aria-hidden="true"
        >
            <span class="sidebar__group-drag is-visible">
                <GripVertical :size="11" :stroke-width="1.9" />
            </span>
            <FolderOpen class="sidebar__group-icon is-open" :size="13" :stroke-width="1.9" />
            <span class="sidebar__group-name">{{ draggingGroupSection.name }}</span>
            <span class="sidebar__group-count tabular-nums">
                {{ draggingGroupSection.totalCount }} 项
            </span>
        </div>
    </Teleport>
</template>

<style scoped>
.sidebar {
    width: var(--sidebar-current-width, var(--sidebar-width));
    min-width: var(--sidebar-current-width, var(--sidebar-width));
    height: 100%;
    background-color: var(--bg-chrome);
    border-right: 1px solid var(--border-subtle);
    overflow: hidden;
    flex-shrink: 0;
    transition: width var(--transition-base), min-width var(--transition-base), border-color var(--transition-base);
}

.sidebar.is-resizing {
    transition: none;
}

.sidebar.is-collapsed {
    width: 0;
    min-width: 0;
    border-right-color: transparent;
}

.sidebar__inner {
    display: flex;
    flex-direction: column;
    width: var(--sidebar-current-width, var(--sidebar-width));
    height: 100%;
    padding: 12px 10px 10px;
}

.sidebar-resizer {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 6px;
    width: 6px;
    height: 100%;
    margin-left: -3px;
    margin-right: -3px;
    cursor: col-resize;
    touch-action: none;
    z-index: 15;
}

.sidebar-resizer__bar {
    width: 2px;
    height: 36px;
    border-radius: 999px;
    background-color: transparent;
    transition: height var(--transition-fast), background-color var(--transition-fast), box-shadow var(--transition-fast);
}

.sidebar-resizer:hover .sidebar-resizer__bar,
.sidebar-resizer:focus-visible .sidebar-resizer__bar {
    height: 72px;
    background-color: var(--accent-border);
}

.sidebar-resizer.is-active .sidebar-resizer__bar {
    height: 100%;
    background-color: var(--accent);
    box-shadow: 0 0 8px var(--accent-border);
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

.sidebar__action-row {
    display: flex;
    align-items: center;
    gap: 6px;
}

.sidebar__create-btn {
    flex: 1 1 auto;
    min-width: 0;
    height: 32px;
    padding: 0 10px;
}

.sidebar__group-create-btn {
    flex: 0 0 auto;
    height: 32px;
    padding: 0 9px;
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

.sidebar__section-meta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
}

.sidebar__section-count {
    font-size: 11px;
    color: var(--text-muted);
}

.sidebar__refresh-btn {
    width: 20px;
    height: 20px;
    color: var(--text-muted);
}

.sidebar__list {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding-right: 2px;
}

.sidebar__list-inner {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.sidebar__groups {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-bottom: 6px;
}

.sidebar__group {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 3px;
}

.sidebar__group.is-group-drag-source {
    opacity: 0.42;
}

.sidebar__group.is-group-drop-before::before,
.sidebar__group.is-group-drop-after::after {
    content: '';
    position: absolute;
    left: 4px;
    right: 4px;
    height: 2px;
    border-radius: 999px;
    background-color: var(--accent);
    box-shadow: 0 0 6px var(--accent-border);
    pointer-events: none;
    z-index: 6;
}

.sidebar__group.is-group-drop-before::before {
    top: -5px;
}

.sidebar__group.is-group-drop-after::after {
    bottom: -5px;
}

.sidebar__group-header {
    position: relative;
    display: flex;
    align-items: center;
    gap: 5px;
    min-height: 28px;
    padding: 3px 6px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast);
}

.sidebar__list:not(.is-reordering) .sidebar__group-header:hover {
    background-color: var(--bg-hover);
    border-color: var(--border-subtle);
    color: var(--text-primary);
}

.sidebar__group-header.is-drop-target {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--text-primary);
}

.sidebar__group-drag {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 10px;
    margin-left: -2px;
    color: var(--text-muted);
    opacity: 0.3;
    cursor: grab;
    flex-shrink: 0;
    transition: opacity var(--transition-fast), color var(--transition-fast);
}

.sidebar__group-header:hover .sidebar__group-drag,
.sidebar__group-header:focus-within .sidebar__group-drag,
.sidebar__group-drag.is-visible {
    opacity: 0.85;
}

.sidebar__group-chevron {
    color: var(--text-muted);
    flex-shrink: 0;
    transition: transform var(--transition-fast), color var(--transition-fast);
}

.sidebar__group-chevron.is-expanded {
    transform: rotate(90deg);
}

.sidebar__group-icon {
    color: var(--accent);
    flex-shrink: 0;
    opacity: 0.88;
}

.sidebar__group-icon.is-open {
    opacity: 1;
}

.sidebar__group-icon.is-ungrouped {
    color: var(--text-muted);
    opacity: 0.9;
}

.sidebar__group-name {
    flex: 1 1 auto;
    min-width: 0;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.sidebar__list:not(.is-reordering) .sidebar__group:not(.is-ungrouped) .sidebar__group-header:hover .sidebar__group-name,
.sidebar__list:not(.is-reordering) .sidebar__group:not(.is-ungrouped) .sidebar__group-header:focus-within .sidebar__group-name {
    padding-right: 46px;
}

.sidebar__list:not(.is-reordering) .sidebar__group.is-ungrouped .sidebar__group-header:hover .sidebar__group-name,
.sidebar__list:not(.is-reordering) .sidebar__group.is-ungrouped .sidebar__group-header:focus-within .sidebar__group-name {
    padding-right: 12px;
}

.sidebar__group.is-ungrouped .sidebar__group-name {
    color: var(--text-secondary);
}

.sidebar__group-open-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background-color: var(--status-online);
    box-shadow: 0 0 5px var(--status-online-glow);
    flex-shrink: 0;
    transition: opacity var(--transition-fast);
}

.sidebar__group-count {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
    flex-shrink: 0;
    transition: opacity var(--transition-fast);
}

.sidebar__list:not(.is-reordering) .sidebar__group-header:hover .sidebar__group-open-dot,
.sidebar__list:not(.is-reordering) .sidebar__group-header:focus-within .sidebar__group-open-dot,
.sidebar__list:not(.is-reordering) .sidebar__group-header:hover .sidebar__group-count,
.sidebar__list:not(.is-reordering) .sidebar__group-header:focus-within .sidebar__group-count {
    opacity: 0;
}

.sidebar__group-actions {
    position: absolute;
    right: 4px;
    top: 50%;
    transform: translateY(-50%);
    display: inline-flex;
    align-items: center;
    gap: 1px;
    opacity: 0;
    pointer-events: none;
    flex-shrink: 0;
    transition: opacity var(--transition-fast);
}

.sidebar__list:not(.is-reordering) .sidebar__group-header:hover .sidebar__group-actions,
.sidebar__list:not(.is-reordering) .sidebar__group-header:focus-within .sidebar__group-actions {
    opacity: 1;
    pointer-events: auto;
}

.sidebar__group-btn {
    width: 20px;
    height: 20px;
}

.sidebar__group-items {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin-left: 8px;
    padding-left: 6px;
    border-left: 1px solid var(--border-faint);
}

.sidebar__ungroup-zone {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 36px;
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    border: 1px dashed var(--border-strong);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast);
}

.sidebar__ungroup-zone.is-active {
    border-color: var(--accent);
    background-color: var(--accent-soft);
    color: var(--accent);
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
    transition: background-color var(--transition-fast), border-color var(--transition-fast), opacity var(--transition-fast);
}

.sidebar__list:not(.is-reordering) .sidebar__item:hover {
    background-color: var(--bg-hover);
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

.sidebar__item.is-drag-source {
    border-style: dashed;
    border-color: var(--accent-border);
    background-color: var(--accent-soft);
    opacity: 0.42;
}

.sidebar__item--grouped.is-drop-before::after,
.sidebar__item--grouped.is-drop-after::after {
    content: '';
    position: absolute;
    left: 6px;
    right: 6px;
    height: 2px;
    border-radius: 999px;
    background-color: var(--accent);
    box-shadow: 0 0 6px var(--accent-border);
    pointer-events: none;
    z-index: 6;
}

.sidebar__item--grouped.is-drop-before::after {
    top: -3px;
}

.sidebar__item--grouped.is-drop-after::after {
    bottom: -3px;
}

.sidebar-reorder-move {
    transition: transform var(--transition-fast);
}

.sidebar__item.is-drag-source.sidebar-reorder-move {
    transition: none;
}

.sidebar__item-top {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 20px;
}

.sidebar__drag-handle {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 12px;
    margin-left: -3px;
    color: var(--text-muted);
    opacity: 0.32;
    cursor: grab;
    flex-shrink: 0;
    transition: opacity var(--transition-fast), color var(--transition-fast);
}

.sidebar__item:hover .sidebar__drag-handle,
.sidebar__item:focus-within .sidebar__drag-handle,
.sidebar__drag-handle.is-visible {
    opacity: 0.85;
}

.sidebar__item-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background-color: var(--dot-idle);
    flex-shrink: 0;
}

.sidebar__item-dot.is-online {
    background-color: var(--status-online);
    box-shadow: 0 0 6px var(--status-online-glow);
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

.sidebar__list:not(.is-reordering) .sidebar__item:hover .sidebar__item-actions,
.sidebar__list:not(.is-reordering) .sidebar__item:focus-within .sidebar__item-actions {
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
    min-width: 0;
}

.sidebar__item-host {
    flex: 0 1 auto;
    min-width: 0;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.sidebar__item-tag {
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-subtle);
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

.sidebar-item-ghost {
    position: fixed;
    top: 0;
    left: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 9px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-elevated);
    border: 1px solid var(--accent);
    box-shadow: var(--shadow-overlay);
    opacity: 0.96;
    pointer-events: none;
    z-index: 90;
    will-change: transform;
}

.sidebar-item-ghost__target {
    padding: 1px 6px;
    border-radius: 999px;
    background-color: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent);
    font-size: 10.5px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
}

.sidebar-group-ghost {
    position: fixed;
    top: 0;
    left: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-elevated);
    border: 1px solid var(--accent);
    box-shadow: var(--shadow-overlay);
    opacity: 0.96;
    pointer-events: none;
    z-index: 90;
    will-change: transform;
}
</style>
