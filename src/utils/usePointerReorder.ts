import { computed, onBeforeUnmount, ref, Ref } from 'vue';

const DRAG_ACTIVATION_PX = 5;
const AUTO_SCROLL_EDGE_PX = 36;
const AUTO_SCROLL_MAX_STEP_PX = 8;
const CLICK_SUPPRESS_MS = 80;

interface SlotRect {
    top: number;
    bottom: number;
}

interface PendingDrag {
    sourceId: string;
    sourceEl: HTMLElement;
    pointerId: number;
    startX: number;
    startY: number;
}

interface ActiveDrag {
    sourceId: string;
    pointerId: number;
    initialIds: string[];
    slotRects: SlotRect[];
    initialScrollTop: number;
    offsetX: number;
    offsetY: number;
    width: number;
    height: number;
    pointerY: number;
}

export interface PointerReorderOptions<T extends { id: string }> {
    getItems: () => T[];
    containerRef: Ref<HTMLElement | null>;
    itemSelector: string;
    onCommit: (orderedIds: string[]) => void;
}

const isInteractiveControl = (target: EventTarget | null): boolean => {
    if (!(target instanceof HTMLElement)) {
        return false;
    }
    return Boolean(target.closest('button, input, a, select, textarea'));
};

const findTargetIndexVertical = (slotRects: SlotRect[], pointerY: number): number => {
    if (slotRects.length === 0) {
        return -1;
    }
    if (pointerY <= slotRects[0].top) {
        return 0;
    }
    const lastIndex = slotRects.length - 1;
    if (pointerY >= slotRects[lastIndex].bottom) {
        return lastIndex;
    }

    let bestIndex = 0;
    let bestDistance = Number.POSITIVE_INFINITY;
    for (let index = 0; index < slotRects.length; index += 1) {
        const rect = slotRects[index];
        const midY = (rect.top + rect.bottom) / 2;
        const distance = Math.abs(pointerY - midY);
        if (distance < bestDistance) {
            bestDistance = distance;
            bestIndex = index;
        }
    }
    return bestIndex;
};

// 基于 Pointer Events 的纵向列表拖拽排序工具，兼容 macOS WKWebView 且避免重排闪烁
export const usePointerReorder = <T extends { id: string }>(
    options: PointerReorderOptions<T>,
) => {
    const draggingId = ref<string | null>(null);
    const previewIds = ref<string[] | null>(null);
    const floatingX = ref<number>(0);
    const floatingY = ref<number>(0);
    const floatingWidth = ref<number>(0);
    const floatingHeight = ref<number>(0);

    let pendingDrag: PendingDrag | null = null;
    let activeDrag: ActiveDrag | null = null;
    let autoScrollRaf: number | null = null;
    let suppressNextClick = false;
    let suppressClickTimer: ReturnType<typeof setTimeout> | null = null;

    const displayItems = computed<T[]>(() => {
        const items = options.getItems();
        if (!previewIds.value) {
            return items;
        }
        const byId = new Map<string, T>();
        items.forEach((item) => {
            byId.set(item.id, item);
        });
        const ordered = previewIds.value
            .map((id) => byId.get(id))
            .filter((item): item is T => item !== undefined);
        return ordered.length === items.length ? ordered : items;
    });

    const draggingItem = computed<T | null>(() => {
        if (!draggingId.value) {
            return null;
        }
        return options.getItems().find((item) => item.id === draggingId.value) ?? null;
    });

    const isDragging = computed<boolean>(() => draggingId.value !== null);

    const floatingStyle = computed<Record<string, string>>(() => ({
        width: `${floatingWidth.value}px`,
        height: `${floatingHeight.value}px`,
        transform: `translate3d(${floatingX.value}px, ${floatingY.value}px, 0)`,
    }));

    const stopAutoScroll = (): void => {
        if (autoScrollRaf !== null) {
            cancelAnimationFrame(autoScrollRaf);
            autoScrollRaf = null;
        }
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

    const updatePreviewByPointer = (): void => {
        if (!activeDrag || !previewIds.value) {
            return;
        }
        const container = options.containerRef.value;
        const scrollDeltaY = container ? container.scrollTop - activeDrag.initialScrollTop : 0;
        const adjustedY = activeDrag.pointerY + scrollDeltaY;
        const targetIndex = findTargetIndexVertical(activeDrag.slotRects, adjustedY);
        if (targetIndex < 0) {
            return;
        }

        const currentIndex = previewIds.value.indexOf(activeDrag.sourceId);
        if (currentIndex === -1 || currentIndex === targetIndex) {
            return;
        }

        const nextIds = [...previewIds.value];
        const [moved] = nextIds.splice(currentIndex, 1);
        nextIds.splice(targetIndex, 0, moved);
        previewIds.value = nextIds;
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
                updatePreviewByPointer();
                autoScrollRaf = requestAnimationFrame(tickAutoScroll);
            }
        }
    };

    const cleanupListeners = (): void => {
        stopAutoScroll();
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
        draggingId.value = null;
        previewIds.value = null;
        cleanupListeners();
    };

    const activateDrag = (pending: PendingDrag, event: PointerEvent): void => {
        const container = options.containerRef.value;
        const items = options.getItems();
        if (!container || items.length <= 1) {
            resetDragState();
            return;
        }

        const nodeList = container.querySelectorAll<HTMLElement>(options.itemSelector);
        const slotRects: SlotRect[] = Array.from(nodeList).map((el) => {
            const rect = el.getBoundingClientRect();
            return {
                top: rect.top,
                bottom: rect.bottom,
            };
        });

        if (slotRects.length !== items.length) {
            resetDragState();
            return;
        }

        const sourceRect = pending.sourceEl.getBoundingClientRect();
        const initialIds = items.map((item) => item.id);

        activeDrag = {
            sourceId: pending.sourceId,
            pointerId: pending.pointerId,
            initialIds,
            slotRects,
            initialScrollTop: container.scrollTop,
            offsetX: pending.startX - sourceRect.left,
            offsetY: pending.startY - sourceRect.top,
            width: sourceRect.width,
            height: sourceRect.height,
            pointerY: event.clientY,
        };
        pendingDrag = null;

        draggingId.value = activeDrag.sourceId;
        previewIds.value = [...initialIds];
        floatingWidth.value = activeDrag.width;
        floatingHeight.value = activeDrag.height;
        floatingX.value = event.clientX - activeDrag.offsetX;
        floatingY.value = event.clientY - activeDrag.offsetY;

        document.body.style.cursor = 'grabbing';
        document.body.style.userSelect = 'none';

        updatePreviewByPointer();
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

        updatePreviewByPointer();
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

        const committedIds = previewIds.value ? [...previewIds.value] : null;
        const initialIds = activeDrag.initialIds;
        scheduleClickSuppression();
        resetDragState();

        if (committedIds) {
            const changed = committedIds.some((id, index) => id !== initialIds[index]);
            if (changed) {
                options.onCommit(committedIds);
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

    const handleItemPointerDown = (event: PointerEvent, itemId: string): void => {
        if (event.button !== 0 || !event.isPrimary) {
            return;
        }
        if (isInteractiveControl(event.target)) {
            return;
        }
        if (options.getItems().length <= 1) {
            return;
        }
        const sourceEl = event.currentTarget;
        if (!(sourceEl instanceof HTMLElement)) {
            return;
        }

        resetDragState();
        pendingDrag = {
            sourceId: itemId,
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

    onBeforeUnmount(() => {
        if (suppressClickTimer) {
            clearTimeout(suppressClickTimer);
            suppressClickTimer = null;
        }
        resetDragState();
    });

    return {
        displayItems,
        draggingId,
        draggingItem,
        isDragging,
        floatingStyle,
        handleItemPointerDown,
        consumeSuppressedClick,
    };
};
