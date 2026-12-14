<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import { Check, FolderPlus, Info, X } from '@lucide/vue';
import { workspaceStore } from '../stores/workspaceStore';

const groupNameInputRef = ref<HTMLInputElement | null>(null);
const groupName = ref<string>('');
const selectedIds = ref<string[]>([]);

const isOpen = computed(() => workspaceStore.state.createGroupModalOpen);
const workspaces = computed(() => workspaceStore.state.workspaces);
const existingGroups = workspaceStore.groupNames;
const saving = computed(() => workspaceStore.state.savingGroupAction);

const trimmedGroupName = computed<string>(() => groupName.value.trim());
const isExistingGroup = computed<boolean>(
    () => Boolean(trimmedGroupName.value) && existingGroups.value.includes(trimmedGroupName.value),
);

const ungroupedIds = computed<string[]>(() =>
    workspaces.value.filter((ws) => !ws.group).map((ws) => ws.id),
);

const canSubmit = computed<boolean>(() => {
    if (saving.value || !trimmedGroupName.value) {
        return false;
    }
    if (workspaces.value.length === 0) {
        return true;
    }
    return selectedIds.value.length > 0;
});

const submitLabel = computed<string>(() => {
    if (saving.value) {
        return '保存中...';
    }
    if (workspaces.value.length === 0) {
        return '下一步：新建工作区';
    }
    const countSuffix = selectedIds.value.length > 0 ? `（${selectedIds.value.length} 个）` : '';
    return isExistingGroup.value ? `加入分组${countSuffix}` : `创建分组${countSuffix}`;
});

const isSelected = (workspaceId: string): boolean => selectedIds.value.includes(workspaceId);

const handleToggleWorkspace = (workspaceId: string): void => {
    if (saving.value) {
        return;
    }
    if (selectedIds.value.includes(workspaceId)) {
        selectedIds.value = selectedIds.value.filter((id) => id !== workspaceId);
    } else {
        selectedIds.value = [...selectedIds.value, workspaceId];
    }
};

const handleSelectExistingGroup = (name: string): void => {
    groupName.value = groupName.value.trim() === name ? '' : name;
};

const handleSelectUngrouped = (): void => {
    selectedIds.value = [...ungroupedIds.value];
};

const handleClearSelection = (): void => {
    selectedIds.value = [];
};

const handleClose = (): void => {
    workspaceStore.closeCreateGroupModal();
};

const handleSubmit = async (): Promise<void> => {
    if (!canSubmit.value) {
        return;
    }
    if (workspaces.value.length === 0) {
        const preset = trimmedGroupName.value;
        workspaceStore.closeCreateGroupModal();
        workspaceStore.openCreateWorkspaceModal(null, preset);
        return;
    }
    await workspaceStore.assignWorkspacesToGroup(trimmedGroupName.value, selectedIds.value);
};

const handleWindowKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'Escape' && isOpen.value && !saving.value) {
        event.preventDefault();
        event.stopImmediatePropagation();
        handleClose();
    }
};

watch(isOpen, async (open: boolean) => {
    if (open) {
        groupName.value = '';
        selectedIds.value = [];
        window.addEventListener('keydown', handleWindowKeyDown);
        await nextTick();
        groupNameInputRef.value?.focus();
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
            <form
                class="modal-dialog"
                role="dialog"
                aria-modal="true"
                aria-labelledby="create-group-modal-title"
                @submit.prevent="handleSubmit"
            >
                <header class="modal-header">
                    <div class="modal-header__lead">
                        <span class="modal-header__icon">
                            <FolderPlus :size="16" :stroke-width="2" />
                        </span>
                        <div>
                            <h2 id="create-group-modal-title" class="modal-title">新建 / 分配分组</h2>
                            <p class="modal-subtitle">
                                输入分组名称并勾选工作区，一键整理侧边栏分组；后续也可直接跨组拖拽调整
                            </p>
                        </div>
                    </div>
                    <button
                        type="button"
                        class="ops-icon-btn"
                        aria-label="关闭弹窗"
                        title="关闭"
                        :disabled="saving"
                        @click="handleClose"
                    >
                        <X :size="16" :stroke-width="2" />
                    </button>
                </header>

                <div class="modal-body">
                    <div class="form-field">
                        <label class="form-label" for="new-group-name-input">分组名称</label>
                        <input
                            id="new-group-name-input"
                            ref="groupNameInputRef"
                            v-model="groupName"
                            type="text"
                            class="ops-input"
                            placeholder="例如：公司内网、个人公网、Windows"
                            autocomplete="off"
                            :disabled="saving"
                        />
                    </div>

                    <div v-if="existingGroups.length > 0" class="group-chips">
                        <span class="group-chips__label">或追加到已有分组</span>
                        <div class="group-chips__list">
                            <button
                                v-for="name in existingGroups"
                                :key="name"
                                type="button"
                                class="group-chip"
                                :class="{ 'is-selected': trimmedGroupName === name }"
                                :disabled="saving"
                                @click="handleSelectExistingGroup(name)"
                            >
                                {{ name }}
                            </button>
                        </div>
                    </div>

                    <p v-if="isExistingGroup" class="merge-hint">
                        <Info :size="13" :stroke-width="2" />
                        <span>分组「{{ trimmedGroupName }}」已存在，保存后会将勾选的工作区归入该分组。</span>
                    </p>

                    <div class="picker">
                        <div class="picker__head">
                            <span class="picker__title">
                                选择工作区
                                <span class="picker__count tabular-nums">
                                    已选 {{ selectedIds.length }} / {{ workspaces.length }}
                                </span>
                            </span>
                            <div v-if="workspaces.length > 0" class="picker__actions">
                                <button
                                    v-if="ungroupedIds.length > 0"
                                    type="button"
                                    class="picker__link"
                                    :disabled="saving"
                                    @click="handleSelectUngrouped"
                                >
                                    选全部未分组（{{ ungroupedIds.length }}）
                                </button>
                                <button
                                    v-if="selectedIds.length > 0"
                                    type="button"
                                    class="picker__link"
                                    :disabled="saving"
                                    @click="handleClearSelection"
                                >
                                    清空
                                </button>
                            </div>
                        </div>

                        <div v-if="workspaces.length === 0" class="picker__empty">
                            当前还没有工作区，输入分组名后点击下方按钮将直接创建该分组下的首个工作区。
                        </div>

                        <div v-else class="picker__list" role="listbox" aria-multiselectable="true">
                            <button
                                v-for="ws in workspaces"
                                :key="ws.id"
                                type="button"
                                role="option"
                                :aria-selected="isSelected(ws.id)"
                                class="picker__item"
                                :class="{ 'is-selected': isSelected(ws.id) }"
                                :disabled="saving"
                                @click="handleToggleWorkspace(ws.id)"
                            >
                                <span
                                    class="picker__checkbox"
                                    :class="{ 'is-checked': isSelected(ws.id) }"
                                    aria-hidden="true"
                                >
                                    <Check v-if="isSelected(ws.id)" :size="11" :stroke-width="2.6" />
                                </span>
                                <span class="picker__item-main">
                                    <span class="picker__item-name" :title="ws.name">
                                        {{ ws.name }}
                                    </span>
                                    <span class="picker__item-host mono" :title="ws.hostAlias">
                                        {{ ws.hostAlias }}
                                    </span>
                                </span>
                                <span v-if="ws.group" class="picker__item-group" :title="`当前分组：${ws.group}`">
                                    {{ ws.group }}
                                </span>
                            </button>
                        </div>
                    </div>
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
                        :disabled="!canSubmit"
                    >
                        {{ submitLabel }}
                    </button>
                </footer>
            </form>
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
    z-index: 65;
}

.modal-dialog {
    display: flex;
    flex-direction: column;
    width: 100%;
    max-width: 480px;
    max-height: calc(100vh - 56px);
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
    padding: 15px 16px 13px;
    background-color: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
}

.modal-header__lead {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    min-width: 0;
}

.modal-header__icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-sm);
    background-color: var(--accent-soft);
    color: var(--accent);
    flex-shrink: 0;
}

.modal-title {
    margin: 0 0 2px;
    font-size: 14.5px;
    font-weight: 650;
    color: var(--text-primary);
}

.modal-subtitle {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.45;
}

.modal-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px;
    min-height: 0;
    overflow-y: auto;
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

.group-chip:hover:not(:disabled) {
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

.merge-hint {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    margin: 0;
    padding: 7px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--status-info-soft);
    color: var(--status-info);
    font-size: 11.5px;
    line-height: 1.4;
}

.merge-hint svg {
    margin-top: 2px;
    flex-shrink: 0;
}

.picker {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
}

.picker__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.picker__title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
}

.picker__count {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-muted);
}

.picker__actions {
    display: inline-flex;
    align-items: center;
    gap: 10px;
}

.picker__link {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--accent);
    transition: opacity var(--transition-fast);
}

.picker__link:hover:not(:disabled) {
    text-decoration: underline;
}

.picker__empty {
    padding: 16px 12px;
    border-radius: var(--radius-sm);
    border: 1px dashed var(--border-subtle);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: 12px;
    line-height: 1.5;
}

.picker__list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 260px;
    overflow-y: auto;
    padding: 4px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-chrome);
}

.picker__item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 7px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background-color: transparent;
    text-align: left;
    transition: background-color var(--transition-fast), border-color var(--transition-fast);
}

.picker__item:hover:not(:disabled) {
    background-color: var(--bg-hover);
}

.picker__item.is-selected {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
}

.picker__checkbox {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border-radius: var(--radius-xs);
    border: 1px solid var(--border-strong);
    background-color: var(--bg-input);
    color: var(--text-on-accent);
    flex-shrink: 0;
    transition: background-color var(--transition-fast), border-color var(--transition-fast);
}

.picker__checkbox.is-checked {
    border-color: var(--accent);
    background-color: var(--accent);
}

.picker__item-main {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex: 1 1 auto;
    min-width: 0;
}

.picker__item-name {
    font-size: 12.5px;
    font-weight: 550;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.picker__item-host {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.picker__item-group {
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10.5px;
    white-space: nowrap;
    flex-shrink: 0;
}

.modal-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 16px;
    background-color: var(--bg-chrome);
    border-top: 1px solid var(--border-subtle);
}
</style>
