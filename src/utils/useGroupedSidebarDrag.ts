import { computed, onBeforeUnmount, ref, Ref } from 'vue';
import { WorkspaceConfig } from '../types/ops';
import {
    DropInsertEdge,
    SidebarDragKind,
    SidebarDropTargetKind,
    UNGROUPED_GROUP_KEY,
    WorkspaceGroupSection,
} from '../types/ui';

const DRAG_ACTIVATION_PX = 5;
const AUTO_SCROLL_EDGE_PX = 36;
const AUTO_SCROLL_MAX_STEP_PX = 8;
const CLICK_SUPPRESS_MS = 80;
const COLLAPSED_GROUP_HOVER_EXPAND_MS = 450;

export type SidebarDropTarget =
    | {
          kind: SidebarDropTargetKind.Item;
          groupKey: string;
          groupName: string;
          targetWorkspaceId: string;
          edge: DropInsertEdge;
      }
    | {
          kind: SidebarDropTargetKind.GroupHeader;
          groupKey: string;
          groupName: string;
          insertAtStart: boolean;
      }
    | {
          kind: SidebarDropTargetKind.UngroupedZone;
          groupKey: typeof UNGROUPED_GROUP_KEY;
          groupName: string;
      }
    | {
          kind: SidebarDropTargetKind.GroupSlot;
          targetGroupKey: string;
          edge: DropInsertEdge;
      };

interface PendingDrag {
    kind: SidebarDragKind;
    sourceId: string;
    sourceEl: HTMLElement;
    pointerId: number;
    startX: number;
    startY: number;
}

interface ActiveDrag {
    kind: SidebarDragKind;
    sourceId: string;
    pointerId: number;
    offsetX: number;
    offsetY: number;
    width: number;
    height: number;
    pointerY: number;
}

export interface GroupedSidebarDragOptions {
    containerRef: Ref<HTMLElement | null>;
    getSections: () => WorkspaceGroupSection[];
    getWorkspaces: () => WorkspaceConfig[];
    isDisabled: () => boolean;
    isGroupCollapsed: (groupKey: string) => boolean;
    onAutoExpandGroup: (groupKey: string) => void;
    onCommitWorkspaceMove: (workspaceId: string, targetGroup: string, orderedIds: string[]) => void;
    onCommitGroupReorder: (orderedGroupNames: string[]) => void;
}

const isInteractiveControl = (target: EventTarget | null): boolean => {
    if (!(target instanceof HTMLElement)) {
        return false;
    }
    return Boolean(target.closest('button, input, a, select, textarea'));
};

const getWorkspaceGroupKey = (workspace: WorkspaceConfig): string =>
    workspace.group.trim() || UNGROUPED_GROUP_KEY;

// 按拖拽落点计算工作区移动后的目标分组与完整工作区 ID 顺序
const computeNextWorkspaceLayout = (
    sections: WorkspaceGroupSection[],
    sourceWorkspaceId: string,
    target: SidebarDropTarget,
): { targetGroup: string; orderedIds: string[] } | null => {
    if (target.kind === SidebarDropTargetKind.GroupSlot) {
        return null;
    }

    const groupKeys: string[] = [];
    const buckets = new Map<string, string[]>();

    sections.forEach((section) => {
        groupKeys.push(section.key);
        buckets.set(
            section.key,
            section.workspaces
                .map((ws) => ws.id)
                .filter((id) => id !== sourceWorkspaceId),
        );
    });

    if (!buckets.has(UNGROUPED_GROUP_KEY)) {
        groupKeys.push(UNGROUPED_GROUP_KEY);
        buckets.set(UNGROUPED_GROUP_KEY, []);
    }

    const targetGroupKey = target.groupKey;
    const targetBucket = buckets.get(targetGroupKey);
    if (!targetBucket) {
        return null;
    }

    if (target.kind === SidebarDropTargetKind.Item) {
        const targetIndex = targetBucket.indexOf(target.targetWorkspaceId);
        if (targetIndex === -1) {
            // 若命中元素本身为被拖动项，还原到原位置附近
            const sourceSection = sections.find((sec) => sec.key === targetGroupKey);
            const originalIndex =
                sourceSection?.workspaces.findIndex((ws) => ws.id === sourceWorkspaceId) ??
                targetBucket.length;
            const clampedIndex = Math.min(Math.max(0, originalIndex), targetBucket.length);
            targetBucket.splice(clampedIndex, 0, sourceWorkspaceId);
        } else {
            const insertIndex = target.edge === DropInsertEdge.Before ? targetIndex : targetIndex + 1;
            targetBucket.splice(insertIndex, 0, sourceWorkspaceId);
        }
    } else if (target.kind === SidebarDropTargetKind.GroupHeader) {
        if (target.insertAtStart) {
            targetBucket.unshift(sourceWorkspaceId);
        } else {
            targetBucket.push(sourceWorkspaceId);
        }
    } else {
        targetBucket.push(sourceWorkspaceId);
    }

    const orderedIds: string[] = [];
    groupKeys.forEach((key) => {
        const list = buckets.get(key);
        if (list && list.length > 0) {
            orderedIds.push(...list);
        }
    });

    const targetGroup = targetGroupKey === UNGROUPED_GROUP_KEY ? '' : targetGroupKey;
    return { targetGroup, orderedIds };
};

// 计算拖拽分组标题后的新命名分组顺序
const computeNextGroupOrder = (
    sections: WorkspaceGroupSection[],
    sourceGroupKey: string,
    targetGroupKey: string,
    edge: DropInsertEdge,
): string[] | null => {
    const namedGroups = sections
        .filter((section) => !section.isUngrouped)
        .map((section) => section.key);

    if (!namedGroups.includes(sourceGroupKey) || !namedGroups.includes(targetGroupKey)) {
        return null;
    }
    if (sourceGroupKey === targetGroupKey) {
        return null;
    }

    const remaining = namedGroups.filter((key) => key !== sourceGroupKey);
    const targetIndex = remaining.indexOf(targetGroupKey);
    if (targetIndex === -1) {
        return null;
    }

    const insertIndex = edge === DropInsertEdge.Before ? targetIndex : targetIndex + 1;
    remaining.splice(insertIndex, 0, sourceGroupKey);

    const changed = remaining.some((key, index) => key !== namedGroups[index]);
    return changed ? remaining : null;
};

// 判断工作区落点是否会产生真实的分组或排序变化（用于过滤无效视觉提示线）
const willWorkspaceLayoutChange = (
    sections: WorkspaceGroupSection[],
    workspaces: WorkspaceConfig[],
    sourceWorkspaceId: string,
    target: SidebarDropTarget,
): boolean => {
    const sourceWorkspace = workspaces.find((ws) => ws.id === sourceWorkspaceId);
    if (!sourceWorkspace) {
        return false;
    }
    const next = computeNextWorkspaceLayout(sections, sourceWorkspaceId, target);
    if (!next) {
        return false;
    }
    if (sourceWorkspace.group.trim() !== next.targetGroup) {
        return true;
    }

    const currentOrderedIds: string[] = [];
    sections.forEach((section) => {
        section.workspaces.forEach((ws) => {
            currentOrderedIds.push(ws.id);
        });
    });

    return next.orderedIds.some((id, index) => id !== currentOrderedIds[index]);
};

// 分组侧边栏专用 Pointer Events 拖拽工具：支持同组排序、跨组移动、拖入折叠组、移出分组与整组调序
export const useGroupedSidebarDrag = (options: GroupedSidebarDragOptions) => {
    const dragKind = ref<SidebarDragKind | null>(null);
    const draggingWorkspaceId = ref<string | null>(null);
    const draggingGroupKey = ref<string | null>(null);
    const dropTarget = ref<SidebarDropTarget | null>(null);

    const floatingX = ref<number>(0);
    const floatingY = ref<number>(0);
    const floatingWidth = ref<number>(0);
    const floatingHeight = ref<number>(0);

    let pendingDrag: PendingDrag | null = null;
    let activeDrag: ActiveDrag | null = null;
    let autoScrollRaf: number | null = null;
    let suppressNextClick = false;
    let suppressClickTimer: ReturnType<typeof setTimeout> | null = null;
    let hoverExpandGroupKey: string | null = null;
    let hoverExpandTimer: ReturnType<typeof setTimeout> | null = null;

    const isDragging = computed<boolean>(() => dragKind.value !== null);

    const draggingWorkspace = computed<WorkspaceConfig | null>(() => {
        if (dragKind.value !== SidebarDragKind.Workspace || !draggingWorkspaceId.value) {
            return null;
        }
        return options.getWorkspaces().find((ws) => ws.id === draggingWorkspaceId.value) ?? null;
    });

    const draggingGroupSection = computed<WorkspaceGroupSection | null>(() => {
        if (dragKind.value !== SidebarDragKind.Group || !draggingGroupKey.value) {
            return null;
        }
        return (
            options.getSections().find((section) => section.key === draggingGroupKey.value) ?? null
        );
    });

    const showUngroupDropZone = computed<boolean>(() => {
        if (dragKind.value !== SidebarDragKind.Workspace || !draggingWorkspace.value) {
            return false;
        }
        if (!draggingWorkspace.value.group.trim()) {
            return false;
        }
        return !options.getSections().some((section) => section.isUngrouped);
    });

    const floatingStyle = computed<Record<string, string>>(() => ({
        width: `${floatingWidth.value}px`,
        height: `${floatingHeight.value}px`,
        transform: `translate3d(${floatingX.value}px, ${floatingY.value}px, 0)`,
    }));

    const floatingTargetLabel = computed<string | null>(() => {
        if (dragKind.value !== SidebarDragKind.Workspace || !draggingWorkspace.value) {
            return null;
        }
        const target = dropTarget.value;
        if (!target || target.kind === SidebarDropTargetKind.GroupSlot) {
            return null;
        }
        const sourceGroupKey = getWorkspaceGroupKey(draggingWorkspace.value);
        if (target.groupKey === sourceGroupKey) {
            return null;
        }
        return target.groupName;
    });

    const stopAutoScroll = (): void => {
        if (autoScrollRaf !== null) {
            cancelAnimationFrame(autoScrollRaf);
            autoScrollRaf = null;
        }
    };

    const clearHoverExpandTimer = (): void => {
        if (hoverExpandTimer) {
            clearTimeout(hoverExpandTimer);
            hoverExpandTimer = null;
        }
        hoverExpandGroupKey = null;
    };

    const scheduleHoverExpand = (groupKey: string | null): void => {
        if (!groupKey || !options.isGroupCollapsed(groupKey)) {
            clearHoverExpandTimer();
            return;
        }
        if (hoverExpandGroupKey === groupKey && hoverExpandTimer) {
            return;
        }
        clearHoverExpandTimer();
        hoverExpandGroupKey = groupKey;
        hoverExpandTimer = setTimeout(() => {
            const keyToExpand = hoverExpandGroupKey;
            clearHoverExpandTimer();
            if (keyToExpand && activeDrag?.kind === SidebarDragKind.Workspace) {
                options.onAutoExpandGroup(keyToExpand);
            }
        }, COLLAPSED_GROUP_HOVER_EXPAND_MS);
    };

    const scheduleClickSuppression = (): void => {
        suppressNextClick = true;
        if (suppressClickTimer) {
            clearTimeout(suppressClickTimer);
        }
        suppressClickTimer = setTimeout(() => {
            suppressNextClick = false;
            suppressClickTimer = null;
        }, CLICK_SUPPRESS_MS);
    };

    const consumeSuppressedClick = (): boolean => {
        if (!suppressNextClick) {
            return false;
        }
        suppressNextClick = false;
        if (suppressClickTimer) {
            clearTimeout(suppressClickTimer);
            suppressClickTimer = null;
        }
        return true;
    };

    const resolveWorkspaceDropTarget = (pointerY: number): SidebarDropTarget | null => {
        const container = options.containerRef.value;
        if (!container || !activeDrag) {
            return null;
        }

        const sections = options.getSections();
        const sectionByKey = new Map<string, WorkspaceGroupSection>();
        sections.forEach((section) => {
            sectionByKey.set(section.key, section);
        });

        // 优先检测底部的「移出分组（未分组）」虚线投放区
        const ungroupZoneEl = container.querySelector<HTMLElement>('[data-drop-ungroup-zone="true"]');
        if (ungroupZoneEl) {
            const zoneRect = ungroupZoneEl.getBoundingClientRect();
            if (pointerY >= zoneRect.top - 4) {
                return {
                    kind: SidebarDropTargetKind.UngroupedZone,
                    groupKey: UNGROUPED_GROUP_KEY,
                    groupName: '未分组',
                };
            }
        }

        const candidates: {
            kind: 'item' | 'header';
            groupKey: string;
            workspaceId?: string;
            top: number;
            bottom: number;
            midY: number;
        }[] = [];

        const headerEls = container.querySelectorAll<HTMLElement>('[data-drag-group-header]');
        headerEls.forEach((el) => {
            const groupKey = el.dataset.dragGroupHeader;
            if (!groupKey) {
                return;
            }
            const rect = el.getBoundingClientRect();
            if (rect.height <= 0) {
                return;
            }
            candidates.push({
                kind: 'header',
                groupKey,
                top: rect.top,
                bottom: rect.bottom,
                midY: (rect.top + rect.bottom) / 2,
            });
        });

        const itemEls = container.querySelectorAll<HTMLElement>('[data-drag-workspace-id]');
        itemEls.forEach((el) => {
            const workspaceId = el.dataset.dragWorkspaceId;
            const groupKey = el.dataset.dragWorkspaceGroup;
            if (!workspaceId || !groupKey) {
                return;
            }
            const rect = el.getBoundingClientRect();
            if (rect.height <= 0) {
                return;
            }
            candidates.push({
                kind: 'item',
                groupKey,
                workspaceId,
                top: rect.top,
                bottom: rect.bottom,
                midY: (rect.top + rect.bottom) / 2,
            });
        });

        if (candidates.length === 0) {
            return null;
        }

        // 先匹配指针直接命中的元素，再回退到中心点距离最近的元素
        let matched = candidates.find(
            (candidate) => pointerY >= candidate.top - 2 && pointerY <= candidate.bottom + 2,
        );
        if (!matched) {
            let bestDistance = Number.POSITIVE_INFINITY;
            candidates.forEach((candidate) => {
                const distance = Math.abs(pointerY - candidate.midY);
                if (distance < bestDistance) {
                    bestDistance = distance;
                    matched = candidate;
                }
            });
        }

        if (!matched) {
            return null;
        }

        const groupSection = sectionByKey.get(matched.groupKey);
        const groupName =
            groupSection?.name ?? (matched.groupKey === UNGROUPED_GROUP_KEY ? '未分组' : matched.groupKey);

        if (matched.kind === 'header') {
            const collapsed = options.isGroupCollapsed(matched.groupKey);
            return {
                kind: SidebarDropTargetKind.GroupHeader,
                groupKey: matched.groupKey,
                groupName,
                insertAtStart: !collapsed,
            };
        }

        const edge = pointerY < matched.midY ? DropInsertEdge.Before : DropInsertEdge.After;
        return {
            kind: SidebarDropTargetKind.Item,
            groupKey: matched.groupKey,
            groupName,
            targetWorkspaceId: matched.workspaceId ?? '',
            edge,
        };
    };

    const resolveGroupDropTarget = (pointerY: number): SidebarDropTarget | null => {
        const container = options.containerRef.value;
        if (!container || !activeDrag) {
            return null;
        }

        const sectionEls = Array.from(
            container.querySelectorAll<HTMLElement>('[data-drag-group-section]'),
        );
        if (sectionEls.length <= 1) {
            return null;
        }

        let bestEl: HTMLElement | null = null;
        let bestRect: DOMRect | null = null;
        let bestDistance = Number.POSITIVE_INFINITY;

        sectionEls.forEach((el) => {
            const rect = el.getBoundingClientRect();
            if (rect.height <= 0) {
                return;
            }
            if (pointerY >= rect.top && pointerY <= rect.bottom) {
                bestEl = el;
                bestRect = rect;
                bestDistance = -1;
                return;
            }
            const midY = (rect.top + rect.bottom) / 2;
            const distance = Math.abs(pointerY - midY);
            if (distance < bestDistance) {
                bestDistance = distance;
                bestEl = el;
                bestRect = rect;
            }
        });

        if (!bestEl || !bestRect) {
            return null;
        }

        const targetGroupKey = (bestEl as HTMLElement).dataset.dragGroupSection ?? '';
        if (!targetGroupKey) {
            return null;
        }

        const rect = bestRect as DOMRect;
        const midY = (rect.top + rect.bottom) / 2;
        const edge = pointerY < midY ? DropInsertEdge.Before : DropInsertEdge.After;

        const nextOrder = computeNextGroupOrder(
            options.getSections(),
            activeDrag.sourceId,
            targetGroupKey,
            edge,
        );
        if (!nextOrder) {
            return null;
        }

        return {
            kind: SidebarDropTargetKind.GroupSlot,
            targetGroupKey,
            edge,
        };
    };

    const updateDropTargetByPointer = (): void => {
        if (!activeDrag) {
            return;
        }

        if (activeDrag.kind === SidebarDragKind.Workspace) {
            const rawTarget = resolveWorkspaceDropTarget(activeDrag.pointerY);
            if (rawTarget?.kind === SidebarDropTargetKind.GroupHeader) {
                scheduleHoverExpand(rawTarget.groupKey);
            } else {
                clearHoverExpandTimer();
            }

            if (
                rawTarget &&
                willWorkspaceLayoutChange(
                    options.getSections(),
                    options.getWorkspaces(),
                    activeDrag.sourceId,
                    rawTarget,
                )
            ) {
                dropTarget.value = rawTarget;
            } else {
                dropTarget.value = null;
            }
            return;
        }

        clearHoverExpandTimer();
        dropTarget.value = resolveGroupDropTarget(activeDrag.pointerY);
    };

    const tickAutoScroll = (): void => {
        autoScrollRaf = null;
        if (!activeDrag) {
            return;
        }
        const container = options.containerRef.value;
        if (!container || container.scrollHeight <= container.clientHeight) {
            return;
        }

        const bounds = container.getBoundingClientRect();
        let step = 0;

        if (activeDrag.pointerY < bounds.top + AUTO_SCROLL_EDGE_PX) {
            const ratio = Math.min(
                1,
                Math.max(
                    0,
                    (bounds.top + AUTO_SCROLL_EDGE_PX - activeDrag.pointerY) / AUTO_SCROLL_EDGE_PX,
                ),
            );
            step = -Math.ceil(ratio * AUTO_SCROLL_MAX_STEP_PX);
        } else if (activeDrag.pointerY > bounds.bottom - AUTO_SCROLL_EDGE_PX) {
            const ratio = Math.min(
                1,
                Math.max(
                    0,
                    (activeDrag.pointerY - (bounds.bottom - AUTO_SCROLL_EDGE_PX)) /
                        AUTO_SCROLL_EDGE_PX,
                ),
            );
            step = Math.ceil(ratio * AUTO_SCROLL_MAX_STEP_PX);
        }

        if (step !== 0) {
            const prevScrollTop = container.scrollTop;
            container.scrollTop = prevScrollTop + step;
            if (container.scrollTop !== prevScrollTop) {
                updateDropTargetByPointer();
                autoScrollRaf = requestAnimationFrame(tickAutoScroll);
            }
        }
    };

    const cleanupListeners = (): void => {
        stopAutoScroll();
        clearHoverExpandTimer();
        window.removeEventListener('pointermove', handlePointerMove);
        window.removeEventListener('pointerup', handlePointerUp);
        window.removeEventListener('pointercancel', handlePointerCancel);
        window.removeEventListener('keydown', handleKeyDown);
        window.removeEventListener('blur', handlePointerCancel);
        document.body.style.cursor = '';
        document.body.style.userSelect = '';
    };

    const resetDragState = (): void => {
        pendingDrag = null;
        activeDrag = null;
        dragKind.value = null;
        draggingWorkspaceId.value = null;
        draggingGroupKey.value = null;
        dropTarget.value = null;
        cleanupListeners();
    };

    const activateDrag = (pending: PendingDrag, event: PointerEvent): void => {
        if (options.isDisabled()) {
            resetDragState();
            return;
        }

        const sourceRect = pending.sourceEl.getBoundingClientRect();
        activeDrag = {
            kind: pending.kind,
            sourceId: pending.sourceId,
            pointerId: pending.pointerId,
            offsetX: pending.startX - sourceRect.left,
            offsetY: pending.startY - sourceRect.top,
            width: sourceRect.width,
            height: sourceRect.height,
            pointerY: event.clientY,
        };
        pendingDrag = null;

        dragKind.value = activeDrag.kind;
        if (activeDrag.kind === SidebarDragKind.Workspace) {
            draggingWorkspaceId.value = activeDrag.sourceId;
            draggingGroupKey.value = null;
        } else {
            draggingGroupKey.value = activeDrag.sourceId;
            draggingWorkspaceId.value = null;
        }

        floatingWidth.value = activeDrag.width;
        floatingHeight.value = activeDrag.height;
        floatingX.value = event.clientX - activeDrag.offsetX;
        floatingY.value = event.clientY - activeDrag.offsetY;

        document.body.style.cursor = 'grabbing';
        document.body.style.userSelect = 'none';

        updateDropTargetByPointer();
    };

    const handlePointerMove = (event: PointerEvent): void => {
        if (pendingDrag && event.pointerId === pendingDrag.pointerId) {
            const movedDist = Math.hypot(
                event.clientX - pendingDrag.startX,
                event.clientY - pendingDrag.startY,
            );
            if (movedDist >= DRAG_ACTIVATION_PX) {
                activateDrag(pendingDrag, event);
            }
            return;
        }

        if (!activeDrag || event.pointerId !== activeDrag.pointerId) {
            return;
        }

        event.preventDefault();
        activeDrag.pointerY = event.clientY;
        floatingX.value = event.clientX - activeDrag.offsetX;
        floatingY.value = event.clientY - activeDrag.offsetY;

        updateDropTargetByPointer();
        if (autoScrollRaf === null) {
            autoScrollRaf = requestAnimationFrame(tickAutoScroll);
        }
    };

    const handlePointerUp = (event: PointerEvent): void => {
        if (pendingDrag && event.pointerId === pendingDrag.pointerId) {
            resetDragState();
            return;
        }

        if (!activeDrag || event.pointerId !== activeDrag.pointerId) {
            return;
        }

        const currentDrag = activeDrag;
        const currentTarget = dropTarget.value;
        const currentSections = options.getSections();

        scheduleClickSuppression();
        resetDragState();

        if (!currentTarget) {
            return;
        }

        if (currentDrag.kind === SidebarDragKind.Workspace) {
            const nextLayout = computeNextWorkspaceLayout(
                currentSections,
                currentDrag.sourceId,
                currentTarget,
            );
            if (nextLayout) {
                options.onCommitWorkspaceMove(
                    currentDrag.sourceId,
                    nextLayout.targetGroup,
                    nextLayout.orderedIds,
                );
            }
            return;
        }

        if (currentTarget.kind === SidebarDropTargetKind.GroupSlot) {
            const nextGroupOrder = computeNextGroupOrder(
                currentSections,
                currentDrag.sourceId,
                currentTarget.targetGroupKey,
                currentTarget.edge,
            );
            if (nextGroupOrder) {
                options.onCommitGroupReorder(nextGroupOrder);
            }
        }
    };

    const handlePointerCancel = (): void => {
        if (activeDrag) {
            scheduleClickSuppression();
        }
        resetDragState();
    };

    const handleKeyDown = (event: KeyboardEvent): void => {
        if (event.key === 'Escape' && (activeDrag || pendingDrag)) {
            event.preventDefault();
            handlePointerCancel();
        }
    };

    const beginPendingDrag = (
        event: PointerEvent,
        kind: SidebarDragKind,
        sourceId: string,
    ): void => {
        if (event.button !== 0 || !event.isPrimary) {
            return;
        }
        if (options.isDisabled() || isInteractiveControl(event.target)) {
            return;
        }
        const sourceEl = event.currentTarget;
        if (!(sourceEl instanceof HTMLElement)) {
            return;
        }

        resetDragState();
        pendingDrag = {
            kind,
            sourceId,
            sourceEl,
            pointerId: event.pointerId,
            startX: event.clientX,
            startY: event.clientY,
        };

        window.addEventListener('pointermove', handlePointerMove, { passive: false });
        window.addEventListener('pointerup', handlePointerUp);
        window.addEventListener('pointercancel', handlePointerCancel);
        window.addEventListener('keydown', handleKeyDown);
        window.addEventListener('blur', handlePointerCancel);
    };

    const handleWorkspacePointerDown = (event: PointerEvent, workspaceId: string): void => {
        beginPendingDrag(event, SidebarDragKind.Workspace, workspaceId);
    };

    const handleGroupPointerDown = (event: PointerEvent, groupKey: string): void => {
        if (groupKey === UNGROUPED_GROUP_KEY) {
            return;
        }
        const namedGroupCount = options
            .getSections()
            .filter((section) => !section.isUngrouped).length;
        if (namedGroupCount <= 1) {
            return;
        }
        beginPendingDrag(event, SidebarDragKind.Group, groupKey);
    };

    onBeforeUnmount(() => {
        if (suppressClickTimer) {
            clearTimeout(suppressClickTimer);
            suppressClickTimer = null;
        }
        resetDragState();
    });

    return {
        dragKind,
        isDragging,
        draggingWorkspaceId,
        draggingWorkspace,
        draggingGroupKey,
        draggingGroupSection,
        dropTarget,
        showUngroupDropZone,
        floatingStyle,
        floatingTargetLabel,
        handleWorkspacePointerDown,
        handleGroupPointerDown,
        consumeSuppressedClick,
    };
};
