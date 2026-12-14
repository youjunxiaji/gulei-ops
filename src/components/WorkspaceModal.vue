<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import {
    Activity,
    AlertCircle,
    ArrowDown,
    ArrowUp,
    Layers,
    Plus,
    Terminal as TerminalIcon,
    Trash2,
    X,
} from '@lucide/vue';
import { workspaceStore } from '../stores/workspaceStore';
import { PanelConfig, PanelType, WorkspaceConfig } from '../types/ops';
import { MonitorRefreshOption, WorkspaceModalMode } from '../types/ui';
import {
    createThreePaneTemplate,
    createUniqueId,
    normalizePanelsRatios,
    normalizeRatioValues,
    normalizeRefreshOption,
} from '../utils/format';

const REFRESH_OPTIONS: { value: MonitorRefreshOption; label: string }[] = [
    { value: MonitorRefreshOption.Fast, label: '1 秒（高频）' },
    { value: MonitorRefreshOption.Standard, label: '2 秒（推荐）' },
    { value: MonitorRefreshOption.Relaxed, label: '5 秒（低开销）' },
];

const nameInputRef = ref<HTMLInputElement | null>(null);
const formId = ref<string>('');
const formName = ref<string>('');
const formGroup = ref<string>('');
const formHostAlias = ref<string>('');
const formLastUsedAt = ref<number>(0);
const formPanels = ref<PanelConfig[]>([]);
const validationErrors = ref<string[]>([]);

const isOpen = computed(() => workspaceStore.state.workspaceModalOpen);
const mode = computed(() => workspaceStore.state.workspaceModalMode);
const hosts = computed(() => workspaceStore.state.hosts);
const existingGroups = workspaceStore.groupNames;
const saving = computed(() => workspaceStore.state.savingWorkspace);

const modalTitle = computed(() =>
    mode.value === WorkspaceModalMode.Edit ? '编辑工作区' : '新建工作区',
);

const submitLabel = computed(() => {
    if (saving.value) {
        return '保存中...';
    }
    return mode.value === WorkspaceModalMode.Edit ? '保存更改' : '创建并打开';
});

const hasMissingHost = computed(
    () =>
        Boolean(formHostAlias.value) &&
        !hosts.value.some((host) => host.alias === formHostAlias.value),
);

const normalizedPercentages = computed<number[]>(() =>
    normalizeRatioValues(formPanels.value.map((panel) => panel.ratio)),
);

const initializeForm = async (): Promise<void> => {
    validationErrors.value = [];
    const editing = workspaceStore.state.editingWorkspace;

    if (mode.value === WorkspaceModalMode.Edit && editing) {
        formId.value = editing.id;
        formName.value = editing.name;
        formGroup.value = editing.group;
        formHostAlias.value = editing.hostAlias;
        formLastUsedAt.value = editing.lastUsedAt;
        formPanels.value = normalizePanelsRatios(
            editing.panels.map((panel) => ({
                ...panel,
                refreshIntervalMs: normalizeRefreshOption(panel.refreshIntervalMs),
            })),
        );
    } else {
        const presetHost = workspaceStore.state.presetHostAlias;
        const defaultHost = presetHost || hosts.value[0]?.alias || '';
        formId.value = createUniqueId('ws');
        formName.value = presetHost ?? '';
        formGroup.value = workspaceStore.state.presetGroup;
        formHostAlias.value = defaultHost;
        formLastUsedAt.value = 0;
        formPanels.value = createThreePaneTemplate();
    }

    await nextTick();
    nameInputRef.value?.focus();
};

const handleSelectGroupChip = (groupName: string): void => {
    formGroup.value = formGroup.value.trim() === groupName ? '' : groupName;
};

const handleClearGroup = (): void => {
    formGroup.value = '';
};

const handleApplyThreePaneTemplate = (): void => {
    formPanels.value = createThreePaneTemplate();
    validationErrors.value = [];
};

const handleAddTerminalPanel = (): void => {
    const terminalCount = formPanels.value.filter(
        (panel) => panel.type === PanelType.Terminal,
    ).length;
    const nextList: PanelConfig[] = [
        ...formPanels.value,
        {
            id: createUniqueId('pane'),
            type: PanelType.Terminal,
            title: `终端 ${terminalCount + 1}`,
            ratio: 30,
            startupDir: '',
            startupCmd: '',
            refreshIntervalMs: MonitorRefreshOption.Standard,
        },
    ];
    formPanels.value = normalizePanelsRatios(nextList);
};

const handleAddMonitorPanel = (): void => {
    const nextList: PanelConfig[] = [
        ...formPanels.value,
        {
            id: createUniqueId('pane'),
            type: PanelType.Monitor,
            title: '状态',
            ratio: 30,
            startupDir: '',
            startupCmd: '',
            refreshIntervalMs: MonitorRefreshOption.Standard,
        },
    ];
    formPanels.value = normalizePanelsRatios(nextList);
};

const handleEqualizeRatios = (): void => {
    const equalList = formPanels.value.map((panel) => ({
        ...panel,
        ratio: 1,
    }));
    formPanels.value = normalizePanelsRatios(equalList);
};

const handleMovePanel = (index: number, direction: -1 | 1): void => {
    const targetIndex = index + direction;
    if (targetIndex < 0 || targetIndex >= formPanels.value.length) {
        return;
    }
    const nextList = [...formPanels.value];
    const [moved] = nextList.splice(index, 1);
    nextList.splice(targetIndex, 0, moved);
    formPanels.value = nextList;
};

const handleRemovePanel = (index: number): void => {
    if (formPanels.value.length <= 1) {
        return;
    }
    const nextList = formPanels.value.filter((_, idx) => idx !== index);
    formPanels.value = normalizePanelsRatios(nextList);
};

const validateForm = (): boolean => {
    const errors: string[] = [];
    if (!formName.value.trim()) {
        errors.push('请输入工作区名称。');
    }
    if (!formHostAlias.value.trim()) {
        errors.push('请选择目标 SSH 主机。');
    }
    if (formPanels.value.length === 0) {
        errors.push('工作区至少需要包含 1 个面板。');
    }
    const emptyTitleIndex = formPanels.value.findIndex((panel) => !panel.title.trim());
    if (emptyTitleIndex >= 0) {
        errors.push(`第 ${emptyTitleIndex + 1} 个面板的标题不能为空。`);
    }
    validationErrors.value = errors;
    return errors.length === 0;
};

const handleClose = (): void => {
    if (saving.value) {
        return;
    }
    workspaceStore.closeWorkspaceModal();
};

const handleSubmit = async (): Promise<void> => {
    if (!validateForm() || saving.value) {
        return;
    }
    const normalizedPanels = normalizePanelsRatios(
        formPanels.value.map((panel) => ({
            ...panel,
            title: panel.title.trim(),
            startupDir: panel.startupDir.trim(),
            startupCmd: panel.startupCmd.trim(),
            refreshIntervalMs: normalizeRefreshOption(panel.refreshIntervalMs),
        })),
    );

    const payload: WorkspaceConfig = {
        id: formId.value || createUniqueId('ws'),
        name: formName.value.trim(),
        group: formGroup.value.trim(),
        hostAlias: formHostAlias.value.trim(),
        lastUsedAt: formLastUsedAt.value,
        panels: normalizedPanels,
    };

    const saved = await workspaceStore.saveWorkspace(payload);
    if (saved) {
        workspaceStore.closeWorkspaceModal();
    }
};

const handleWindowKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'Escape' && isOpen.value) {
        event.preventDefault();
        handleClose();
    }
};

watch(isOpen, (open: boolean) => {
    if (open) {
        void initializeForm();
        window.addEventListener('keydown', handleWindowKeyDown);
    } else {
        window.removeEventListener('keydown', handleWindowKeyDown);
    }
});

onBeforeUnmount(() => {
    window.removeEventListener('keydown', handleWindowKeyDown);
});
</script>

<template>
    <Teleport to="body">
        <div
            v-if="isOpen"
            class="modal-backdrop"
            role="presentation"
            @mousedown.self="handleClose"
        >
            <div
                class="modal-dialog"
                role="dialog"
                aria-modal="true"
                aria-labelledby="workspace-modal-title"
            >
                <header class="modal-header">
                    <div>
                        <h2 id="workspace-modal-title" class="modal-title">{{ modalTitle }}</h2>
                        <p class="modal-subtitle">
                            配置 SSH 目标主机与横向分屏面板，打开工作区后所有面板将并发建立连接
                        </p>
                    </div>
                    <button
                        type="button"
                        class="ops-icon-btn"
                        aria-label="关闭弹窗"
                        @click="handleClose"
                    >
                        <X :size="16" :stroke-width="2" />
                    </button>
                </header>

                <form class="modal-body" @submit.prevent="handleSubmit">
                    <div v-if="validationErrors.length > 0" class="form-errors" role="alert">
                        <AlertCircle class="form-errors__icon" :size="15" :stroke-width="2" />
                        <ul class="form-errors__list">
                            <li v-for="msg in validationErrors" :key="msg">{{ msg }}</li>
                        </ul>
                    </div>

                    <div class="form-grid">
                        <div class="form-field">
                            <label class="form-label" for="ws-name-input">工作区名称</label>
                            <input
                                id="ws-name-input"
                                ref="nameInputRef"
                                v-model="formName"
                                type="text"
                                class="ops-input"
                                placeholder="例如：198 或 199 · v3"
                                autocomplete="off"
                            />
                        </div>

                        <div class="form-field">
                            <label class="form-label" for="ws-group-input">
                                所属分组（可选）
                            </label>
                            <div class="group-input-wrap">
                                <input
                                    id="ws-group-input"
                                    v-model="formGroup"
                                    type="text"
                                    class="ops-input group-input"
                                    placeholder="留空为未分组，可输入新分组名"
                                    autocomplete="off"
                                />
                                <button
                                    v-if="formGroup"
                                    type="button"
                                    class="group-input-clear"
                                    aria-label="清空分组"
                                    title="清空分组（归入未分组）"
                                    @click="handleClearGroup"
                                >
                                    <X :size="12" :stroke-width="2" />
                                </button>
                            </div>
                        </div>
                    </div>

                    <div v-if="existingGroups.length > 0" class="group-chips" aria-label="已有分组快捷选择">
                        <span class="group-chips__label">已有分组</span>
                        <div class="group-chips__list">
                            <button
                                v-for="groupName in existingGroups"
                                :key="groupName"
                                type="button"
                                class="group-chip"
                                :class="{ 'is-selected': formGroup.trim() === groupName }"
                                @click="handleSelectGroupChip(groupName)"
                            >
                                {{ groupName }}
                            </button>
                        </div>
                    </div>

                    <div class="form-field">
                        <label class="form-label" for="ws-host-select">SSH 主机</label>
                        <select
                            id="ws-host-select"
                            v-model="formHostAlias"
                            class="ops-select mono"
                        >
                            <option value="" disabled>
                                {{ hosts.length === 0 ? '未在 ~/.ssh/config 中解析到主机' : '请选择 SSH 主机' }}
                            </option>
                            <option v-if="hasMissingHost" :value="formHostAlias">
                                {{ formHostAlias }}（未在 ~/.ssh/config 中找到）
                            </option>
                            <option
                                v-for="host in hosts"
                                :key="host.alias"
                                :value="host.alias"
                            >
                                {{ host.alias }} ({{ host.user }}@{{ host.hostname }}:{{ host.port }})
                            </option>
                        </select>
                    </div>

                    <div class="panels-toolbar">
                        <div class="panels-toolbar__title">
                            <span>分屏面板配置</span>
                            <span class="panels-toolbar__count tabular-nums">
                                {{ formPanels.length }} 栏 · 总宽 100%
                            </span>
                        </div>
                        <div class="panels-toolbar__actions">
                            <button
                                type="button"
                                class="ops-btn ops-btn--secondary ops-btn--sm"
                                @click="handleApplyThreePaneTemplate"
                            >
                                <Layers :size="13" :stroke-width="1.9" />
                                <span>套用 3 栏模板（前端 + 后端 + 状态）</span>
                            </button>
                            <button
                                type="button"
                                class="ops-btn ops-btn--ghost ops-btn--sm"
                                @click="handleEqualizeRatios"
                            >
                                均分比例
                            </button>
                        </div>
                    </div>

                    <!-- 宽度比例预览条 -->
                    <div v-if="formPanels.length > 0" class="ratio-preview" aria-hidden="true">
                        <div
                            v-for="(panel, idx) in formPanels"
                            :key="`bar-${panel.id}`"
                            class="ratio-preview__seg"
                            :class="{
                                'is-monitor': panel.type === PanelType.Monitor,
                            }"
                            :style="{ flex: `${normalizedPercentages[idx] ?? 1} 1 0%` }"
                        >
                            <span class="ratio-preview__label">
                                {{ panel.title || `面板 ${idx + 1}` }}
                            </span>
                            <span class="ratio-preview__pct tabular-nums mono">
                                {{ Math.round(normalizedPercentages[idx] ?? 0) }}%
                            </span>
                        </div>
                    </div>

                    <div class="panel-editor-list">
                        <div
                            v-for="(panel, index) in formPanels"
                            :key="panel.id"
                            class="panel-row"
                        >
                            <div class="panel-row__head">
                                <span
                                    class="panel-type-badge"
                                    :class="panel.type === PanelType.Monitor ? 'is-monitor' : 'is-terminal'"
                                >
                                    <Activity
                                        v-if="panel.type === PanelType.Monitor"
                                        :size="12"
                                        :stroke-width="2"
                                    />
                                    <TerminalIcon v-else :size="12" :stroke-width="2" />
                                    <span>{{ panel.type === PanelType.Monitor ? '状态监控' : 'SSH 终端' }}</span>
                                </span>

                                <input
                                    v-model="panel.title"
                                    type="text"
                                    class="ops-input panel-row__title-input"
                                    :aria-label="`第 ${index + 1} 个面板标题`"
                                    placeholder="面板标题"
                                />

                                <span class="panel-row__ratio mono tabular-nums" title="归一化宽度占比">
                                    {{ Math.round(normalizedPercentages[index] ?? 0) }}%
                                </span>

                                <div class="panel-row__controls">
                                    <button
                                        type="button"
                                        class="ops-icon-btn"
                                        :disabled="index === 0"
                                        aria-label="上移面板"
                                        title="上移"
                                        @click="handleMovePanel(index, -1)"
                                    >
                                        <ArrowUp :size="13" :stroke-width="2" />
                                    </button>
                                    <button
                                        type="button"
                                        class="ops-icon-btn"
                                        :disabled="index === formPanels.length - 1"
                                        aria-label="下移面板"
                                        title="下移"
                                        @click="handleMovePanel(index, 1)"
                                    >
                                        <ArrowDown :size="13" :stroke-width="2" />
                                    </button>
                                    <button
                                        type="button"
                                        class="ops-icon-btn ops-icon-btn--danger"
                                        :disabled="formPanels.length <= 1"
                                        aria-label="移除面板"
                                        title="移除面板"
                                        @click="handleRemovePanel(index)"
                                    >
                                        <Trash2 :size="13" :stroke-width="2" />
                                    </button>
                                </div>
                            </div>

                            <div
                                v-if="panel.type === PanelType.Terminal"
                                class="panel-row__fields"
                            >
                                <div class="panel-row__field">
                                    <label class="panel-row__field-label" :for="`dir-${panel.id}`">
                                        启动目录
                                    </label>
                                    <input
                                        :id="`dir-${panel.id}`"
                                        v-model="panel.startupDir"
                                        type="text"
                                        class="ops-input mono"
                                        placeholder="/home/gl/code/..."
                                        autocomplete="off"
                                    />
                                </div>
                                <div class="panel-row__field">
                                    <label class="panel-row__field-label" :for="`cmd-${panel.id}`">
                                        启动命令（可选）
                                    </label>
                                    <input
                                        :id="`cmd-${panel.id}`"
                                        v-model="panel.startupCmd"
                                        type="text"
                                        class="ops-input mono"
                                        placeholder="例如：npm run dev 或 tail -f logs/app.log"
                                        autocomplete="off"
                                    />
                                </div>
                            </div>

                            <div
                                v-else-if="panel.type === PanelType.Monitor"
                                class="panel-row__fields panel-row__fields--single"
                            >
                                <div class="panel-row__field">
                                    <label class="panel-row__field-label" :for="`interval-${panel.id}`">
                                        刷新间隔
                                    </label>
                                    <select
                                        :id="`interval-${panel.id}`"
                                        v-model.number="panel.refreshIntervalMs"
                                        class="ops-select"
                                    >
                                        <option
                                            v-for="opt in REFRESH_OPTIONS"
                                            :key="opt.value"
                                            :value="opt.value"
                                        >
                                            {{ opt.label }}
                                        </option>
                                    </select>
                                </div>
                            </div>
                        </div>
                    </div>

                    <div class="panel-add-row">
                        <button
                            type="button"
                            class="ops-btn ops-btn--secondary ops-btn--sm"
                            @click="handleAddTerminalPanel"
                        >
                            <Plus :size="13" :stroke-width="2.1" />
                            <span>添加终端</span>
                        </button>
                        <button
                            type="button"
                            class="ops-btn ops-btn--secondary ops-btn--sm"
                            @click="handleAddMonitorPanel"
                        >
                            <Plus :size="13" :stroke-width="2.1" />
                            <span>添加状态监控</span>
                        </button>
                    </div>

                    <footer class="modal-footer">
                        <button
                            type="button"
                            class="ops-btn ops-btn--ghost"
                            :disabled="saving"
                            @click="handleClose"
                        >
                            取消
                        </button>
                        <button
                            type="submit"
                            class="ops-btn ops-btn--primary"
                            :disabled="saving"
                        >
                            {{ submitLabel }}
                        </button>
                    </footer>
                </form>
            </div>
        </div>
    </Teleport>
</template>

<style scoped>
.modal-backdrop {
    position: fixed;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background-color: var(--bg-backdrop);
    backdrop-filter: blur(4px);
    z-index: 60;
}

.modal-dialog {
    display: flex;
    flex-direction: column;
    width: 100%;
    max-width: 680px;
    max-height: calc(100vh - 48px);
    border-radius: var(--radius-lg);
    background-color: var(--bg-panel);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
}

.modal-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 18px 14px;
    background-color: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
}

.modal-title {
    margin: 0 0 3px;
    font-size: 15px;
    font-weight: 650;
    color: var(--text-primary);
}

.modal-subtitle {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
}

.modal-body {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px 18px;
    overflow-y: auto;
}

.form-errors {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 9px 12px;
    border-radius: var(--radius-sm);
    background-color: var(--status-danger-soft);
    border: 1px solid var(--status-danger-border);
    color: var(--text-danger-soft);
    font-size: 12px;
}

.form-errors__icon {
    color: var(--status-danger);
    margin-top: 2px;
    flex-shrink: 0;
}

.form-errors__list {
    margin: 0;
    padding-left: 16px;
}

.form-grid {
    display: grid;
    grid-template-columns: 1.1fr 0.9fr;
    gap: 12px;
}

.form-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.form-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
}

.group-input-wrap {
    position: relative;
    display: flex;
    align-items: center;
}

.group-input {
    padding-right: 26px;
}

.group-input-clear {
    position: absolute;
    right: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-xs);
    color: var(--text-muted);
    transition: background-color var(--transition-fast), color var(--transition-fast);
}

.group-input-clear:hover {
    color: var(--text-primary);
    background-color: var(--bg-hover);
}

.group-chips {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin-top: -4px;
}

.group-chips__label {
    font-size: 11px;
    color: var(--text-muted);
    line-height: 22px;
    flex-shrink: 0;
    white-space: nowrap;
}

.group-chips__list {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
}

.group-chip {
    display: inline-flex;
    align-items: center;
    height: 22px;
    padding: 0 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-card);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast);
}

.group-chip:hover {
    background-color: var(--bg-elevated);
    border-color: var(--border-strong);
    color: var(--text-primary);
}

.group-chip.is-selected {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
    font-weight: 600;
}

.panels-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 4px;
    border-top: 1px solid var(--border-subtle);
}

.panels-toolbar__title {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
}

.panels-toolbar__count {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-muted);
}

.panels-toolbar__actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
}

.ratio-preview {
    display: flex;
    align-items: stretch;
    gap: 4px;
    height: 24px;
}

.ratio-preview__seg {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    min-width: 0;
    padding: 0 8px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-size: 11px;
}

.ratio-preview__seg.is-monitor {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
}

.ratio-preview__label {
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.ratio-preview__pct {
    color: var(--text-secondary);
    font-size: 10.5px;
    flex-shrink: 0;
}

.ratio-preview__seg.is-monitor .ratio-preview__pct {
    color: var(--accent);
}

.panel-editor-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
}

.panel-row {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 11px 12px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
}

.panel-row__head {
    display: flex;
    align-items: center;
    gap: 8px;
}

.panel-type-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border-radius: var(--radius-xs);
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
}

.panel-type-badge.is-terminal {
    background-color: var(--status-info-soft);
    color: var(--status-info);
}

.panel-type-badge.is-monitor {
    background-color: var(--accent-soft);
    color: var(--accent);
}

.panel-row__title-input {
    height: 28px;
    flex: 1 1 auto;
}

.panel-row__ratio {
    min-width: 38px;
    text-align: right;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
    flex-shrink: 0;
}

.panel-row__controls {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
}

.panel-row__fields {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
}

.panel-row__fields--single {
    grid-template-columns: minmax(180px, 240px);
}

.panel-row__field {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.panel-row__field-label {
    font-size: 11px;
    color: var(--text-muted);
}

.panel-add-row {
    display: flex;
    align-items: center;
    gap: 8px;
}

.modal-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 12px;
    margin-top: 2px;
    border-top: 1px solid var(--border-subtle);
}
</style>
