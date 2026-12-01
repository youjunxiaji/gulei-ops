<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { workspaceStore } from '../stores/workspaceStore';
import { PanelType, WorkspaceConfig } from '../types/ops';
import { normalizeRatioValues } from '../utils/format';
import MonitorPane from './MonitorPane.vue';
import TerminalPane from './TerminalPane.vue';

interface Props {
    workspace: WorkspaceConfig;
    isVisible: boolean;
    reconnectToken: number;
}

const props = defineProps<Props>();

const RESIZER_WIDTH_PX = 5;
const MIN_PANE_RATIO = 16;

const containerRef = ref<HTMLElement | null>(null);
const maximizedPanelId = ref<string | null>(null);
const panelRatios = ref<Record<string, number>>({});
const draggingHandleIndex = ref<number | null>(null);

interface DragState {
    leftPanelId: string;
    rightPanelId: string;
    startX: number;
    startLeftRatio: number;
    startRightRatio: number;
    availableWidth: number;
}

let activeDrag: DragState | null = null;

const hostInfo = computed(() => workspaceStore.getHostByAlias(props.workspace.hostAlias));
const activePanelId = computed(() => workspaceStore.state.activePanelId);

const syncRatiosFromWorkspace = (): void => {
    const panels = props.workspace.panels;
    const normalized = normalizeRatioValues(panels.map((panel) => panel.ratio));
    const map: Record<string, number> = {};
    panels.forEach((panel, index) => {
        map[panel.id] = normalized[index] ?? 100;
    });
    panelRatios.value = map;

    if (
        maximizedPanelId.value &&
        !panels.some((panel) => panel.id === maximizedPanelId.value)
    ) {
        maximizedPanelId.value = null;
    }
};

watch(
    () => props.workspace.panels.map((panel) => `${panel.id}:${panel.ratio}`).join('|'),
    () => {
        if (draggingHandleIndex.value === null) {
            syncRatiosFromWorkspace();
        }
    },
    { immediate: true },
);

const getPaneStyle = (panelId: string): Record<string, string> => {
    if (maximizedPanelId.value === panelId) {
        return { flex: '1 1 100%' };
    }
    const ratio = panelRatios.value[panelId] ?? 100 / Math.max(1, props.workspace.panels.length);
    return { flex: `${ratio} 1 0%` };
};

const isPanelShown = (panelId: string): boolean =>
    !maximizedPanelId.value || maximizedPanelId.value === panelId;

const handleFocusPanel = (panelId: string): void => {
    workspaceStore.setActivePanel(panelId);
};

const handleToggleMaximize = (panelId: string): void => {
    maximizedPanelId.value = maximizedPanelId.value === panelId ? null : panelId;
    workspaceStore.setActivePanel(panelId);
};

const handlePointerMove = (event: PointerEvent): void => {
    if (!activeDrag) {
        return;
    }
    const deltaPx = event.clientX - activeDrag.startX;
    const deltaRatio = (deltaPx / activeDrag.availableWidth) * 100;
    const pairTotal = activeDrag.startLeftRatio + activeDrag.startRightRatio;
    const minEach = Math.min(MIN_PANE_RATIO, pairTotal / 2);

    const nextLeft = Math.min(
        pairTotal - minEach,
        Math.max(minEach, activeDrag.startLeftRatio + deltaRatio),
    );
    const nextRight = pairTotal - nextLeft;

    const updated: Record<string, number> = {
        ...panelRatios.value,
        [activeDrag.leftPanelId]: Number(nextLeft.toFixed(2)),
        [activeDrag.rightPanelId]: Number(nextRight.toFixed(2)),
    };
    panelRatios.value = updated;
    workspaceStore.updateRatiosDebounced(props.workspace.id, updated);
};

const stopDragging = (): void => {
    activeDrag = null;
    draggingHandleIndex.value = null;
    document.body.style.cursor = '';
    document.body.style.userSelect = '';
    window.removeEventListener('pointermove', handlePointerMove);
    window.removeEventListener('pointerup', stopDragging);
    window.removeEventListener('pointercancel', stopDragging);
};

const startDragging = (event: PointerEvent, handleIndex: number): void => {
    if (maximizedPanelId.value) {
        return;
    }
    const leftPanel = props.workspace.panels[handleIndex];
    const rightPanel = props.workspace.panels[handleIndex + 1];
    const container = containerRef.value;
    if (!leftPanel || !rightPanel || !container) {
        return;
    }
    event.preventDefault();

    const handleCount = Math.max(0, props.workspace.panels.length - 1);
    const availableWidth = Math.max(
        100,
        container.clientWidth - handleCount * RESIZER_WIDTH_PX,
    );

    activeDrag = {
        leftPanelId: leftPanel.id,
        rightPanelId: rightPanel.id,
        startX: event.clientX,
        startLeftRatio: panelRatios.value[leftPanel.id] ?? leftPanel.ratio,
        startRightRatio: panelRatios.value[rightPanel.id] ?? rightPanel.ratio,
        availableWidth,
    };

    draggingHandleIndex.value = handleIndex;
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';

    window.addEventListener('pointermove', handlePointerMove);
    window.addEventListener('pointerup', stopDragging);
    window.addEventListener('pointercancel', stopDragging);
};

onBeforeUnmount(() => {
    stopDragging();
});
</script>

<template>
    <div
        ref="containerRef"
        class="split-workspace"
        :class="{ 'is-dragging': draggingHandleIndex !== null }"
    >
        <template v-for="(panel, index) in workspace.panels" :key="panel.id">
            <div
                v-show="isPanelShown(panel.id)"
                class="split-workspace__slot"
                :style="getPaneStyle(panel.id)"
            >
                <TerminalPane
                    v-if="panel.type === PanelType.Terminal"
                    :panel="panel"
                    :panel-index="index + 1"
                    :host-alias="workspace.hostAlias"
                    :is-focused="activePanelId === panel.id"
                    :is-maximized="maximizedPanelId === panel.id"
                    :is-workspace-visible="isVisible && isPanelShown(panel.id)"
                    :reconnect-token="reconnectToken"
                    @focus="handleFocusPanel(panel.id)"
                    @toggle-maximize="handleToggleMaximize(panel.id)"
                />
                <MonitorPane
                    v-else-if="panel.type === PanelType.Monitor"
                    :panel="panel"
                    :panel-index="index + 1"
                    :host-alias="workspace.hostAlias"
                    :host-info="hostInfo"
                    :is-focused="activePanelId === panel.id"
                    :is-maximized="maximizedPanelId === panel.id"
                    :is-workspace-visible="isVisible && isPanelShown(panel.id)"
                    :reconnect-token="reconnectToken"
                    @focus="handleFocusPanel(panel.id)"
                    @toggle-maximize="handleToggleMaximize(panel.id)"
                />
            </div>

            <div
                v-if="index < workspace.panels.length - 1"
                v-show="!maximizedPanelId"
                role="separator"
                aria-orientation="vertical"
                aria-label="拖动调整相邻面板宽度"
                class="split-workspace__resizer"
                :class="{ 'is-active': draggingHandleIndex === index }"
                @pointerdown="startDragging($event, index)"
            >
                <span class="split-workspace__resizer-bar" />
            </div>
        </template>
    </div>
</template>

<style scoped>
.split-workspace {
    display: flex;
    flex-direction: row;
    width: 100%;
    height: 100%;
    padding: 6px;
    background-color: var(--bg-canvas);
    overflow: hidden;
}

.split-workspace__slot {
    display: flex;
    min-width: 0;
    min-height: 0;
    height: 100%;
    overflow: hidden;
}

.split-workspace__resizer {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 5px;
    width: 5px;
    height: 100%;
    cursor: col-resize;
    touch-action: none;
}

.split-workspace__resizer-bar {
    width: 1px;
    height: 36px;
    border-radius: 999px;
    background-color: var(--border-subtle);
    transition: height var(--transition-fast), width var(--transition-fast), background-color var(--transition-fast);
}

.split-workspace__resizer:hover .split-workspace__resizer-bar {
    width: 2px;
    height: 72px;
    background-color: var(--accent-border);
}

.split-workspace__resizer.is-active .split-workspace__resizer-bar {
    width: 2px;
    height: 100%;
    background-color: var(--accent);
    box-shadow: 0 0 8px var(--accent-border);
}
</style>
