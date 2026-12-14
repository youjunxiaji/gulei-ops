import { computed, reactive } from 'vue';
import {
    assignWorkspaceGroup as apiAssignWorkspaceGroup,
    clearHostPassphrase as apiClearHostPassphrase,
    confirmCloseApp as apiConfirmCloseApp,
    deleteWorkspace as apiDeleteWorkspace,
    listSshHosts as apiListSshHosts,
    listWorkspaces as apiListWorkspaces,
    moveWorkspaceToGroup as apiMoveWorkspaceToGroup,
    renameWorkspaceGroup as apiRenameWorkspaceGroup,
    reorderWorkspaces as apiReorderWorkspaces,
    saveWorkspace as apiSaveWorkspace,
    touchWorkspace as apiTouchWorkspace,
    updatePanelRatios as apiUpdatePanelRatios,
} from '../services/tauriApi';
import { CloseRequestKind, SshHostConfig, WorkspaceConfig } from '../types/ops';
import {
    ToastNotice,
    ToastTone,
    UNGROUPED_GROUP_KEY,
    WorkspaceGroupSection,
    WorkspaceModalMode,
} from '../types/ui';
import { createUniqueId, normalizePanelsRatios, parseErrorPayload } from '../utils/format';

const SIDEBAR_STORAGE_KEY = 'gulei-ops:sidebar-collapsed';
const SIDEBAR_WIDTH_STORAGE_KEY = 'gulei-ops:sidebar-width';
const COLLAPSED_GROUPS_STORAGE_KEY = 'gulei-ops:collapsed-groups';
export const SIDEBAR_DEFAULT_WIDTH = 236;
export const SIDEBAR_MIN_WIDTH = 180;
export const SIDEBAR_MAX_WIDTH = 460;
const SIDEBAR_MAX_VIEWPORT_RATIO = 0.45;
const RATIO_DEBOUNCE_MS = 320;
const TOAST_DURATION_MS = 2400;

const readStoredSidebarCollapsed = (): boolean => {
    try {
        return window.localStorage.getItem(SIDEBAR_STORAGE_KEY) === '1';
    } catch {
        return false;
    }
};

const writeStoredSidebarCollapsed = (collapsed: boolean): void => {
    try {
        window.localStorage.setItem(SIDEBAR_STORAGE_KEY, collapsed ? '1' : '0');
    } catch {
        // 忽略受限环境下的本地存储写入异常
    }
};

const getEffectiveSidebarMaxWidth = (): number => {
    if (typeof window === 'undefined' || !Number.isFinite(window.innerWidth)) {
        return SIDEBAR_MAX_WIDTH;
    }
    const viewportLimit = Math.floor(window.innerWidth * SIDEBAR_MAX_VIEWPORT_RATIO);
    return Math.min(SIDEBAR_MAX_WIDTH, Math.max(SIDEBAR_MIN_WIDTH, viewportLimit));
};

const clampSidebarWidth = (width: number): number => {
    if (!Number.isFinite(width)) {
        return SIDEBAR_DEFAULT_WIDTH;
    }
    const rounded = Math.round(width);
    return Math.min(getEffectiveSidebarMaxWidth(), Math.max(SIDEBAR_MIN_WIDTH, rounded));
};

const readStoredSidebarWidth = (): number => {
    try {
        const raw = window.localStorage.getItem(SIDEBAR_WIDTH_STORAGE_KEY);
        if (!raw) {
            return SIDEBAR_DEFAULT_WIDTH;
        }
        const parsed = Number(raw);
        return Number.isFinite(parsed) && parsed > 0
            ? clampSidebarWidth(parsed)
            : SIDEBAR_DEFAULT_WIDTH;
    } catch {
        return SIDEBAR_DEFAULT_WIDTH;
    }
};

const writeStoredSidebarWidth = (width: number): void => {
    try {
        window.localStorage.setItem(SIDEBAR_WIDTH_STORAGE_KEY, String(width));
    } catch {
        // 忽略受限环境下的本地存储写入异常
    }
};

const readStoredCollapsedGroups = (): string[] => {
    try {
        const raw = window.localStorage.getItem(COLLAPSED_GROUPS_STORAGE_KEY);
        if (!raw) {
            return [];
        }
        const parsed: unknown = JSON.parse(raw);
        if (!Array.isArray(parsed)) {
            return [];
        }
        return Array.from(
            new Set(
                parsed.filter((item): item is string => typeof item === 'string' && item.length > 0),
            ),
        );
    } catch {
        return [];
    }
};

const writeStoredCollapsedGroups = (groupKeys: string[]): void => {
    try {
        window.localStorage.setItem(COLLAPSED_GROUPS_STORAGE_KEY, JSON.stringify(groupKeys));
    } catch {
        // 忽略受限环境下的本地存储写入异常
    }
};

const normalizeWorkspaceItem = (workspace: WorkspaceConfig): WorkspaceConfig => ({
    ...workspace,
    group: typeof workspace.group === 'string' ? workspace.group.trim() : '',
    panels: normalizePanelsRatios(workspace.panels),
});

// 按传入全量 ID 顺序重排工作区，未列出的工作区保持原相对顺序附在末尾
const applyFullWorkspaceOrder = (
    current: WorkspaceConfig[],
    orderedIds: string[],
): WorkspaceConfig[] => {
    const byId = new Map<string, WorkspaceConfig>();
    current.forEach((workspace) => {
        byId.set(workspace.id, workspace);
    });

    const next: WorkspaceConfig[] = [];
    orderedIds.forEach((id) => {
        const matched = byId.get(id);
        if (matched) {
            next.push(matched);
            byId.delete(id);
        }
    });
    current.forEach((workspace) => {
        const remaining = byId.get(workspace.id);
        if (remaining) {
            next.push(remaining);
            byId.delete(workspace.id);
        }
    });
    return next;
};

// 将完整或筛选子集的新 ID 顺序映射回完整工作区数组，保持未参与重排的条目原位不动
const applySubsetOrder = (
    current: WorkspaceConfig[],
    orderedIds: string[],
): WorkspaceConfig[] => {
    const idSet = new Set(orderedIds);
    const matchedIndices: number[] = [];
    const byId = new Map<string, WorkspaceConfig>();

    current.forEach((workspace, index) => {
        if (idSet.has(workspace.id)) {
            matchedIndices.push(index);
            byId.set(workspace.id, workspace);
        }
    });

    const orderedSubset = orderedIds
        .map((id) => byId.get(id))
        .filter((workspace): workspace is WorkspaceConfig => workspace !== undefined);

    if (orderedSubset.length !== matchedIndices.length) {
        return current;
    }

    const next = [...current];
    matchedIndices.forEach((targetIndex, subsetPos) => {
        next[targetIndex] = orderedSubset[subsetPos];
    });
    return next;
};

interface WorkspaceStoreState {
    hosts: SshHostConfig[];
    workspaces: WorkspaceConfig[];
    openWorkspaceIds: string[];
    activeWorkspaceId: string | null;
    sidebarCollapsed: boolean;
    sidebarWidth: number;
    collapsedGroups: string[];
    activePanelId: string | null;
    searchQuery: string;
    editingWorkspace: WorkspaceConfig | null;
    presetHostAlias: string | null;
    presetGroup: string;
    workspaceModalOpen: boolean;
    workspaceModalMode: WorkspaceModalMode;
    hostsDrawerOpen: boolean;
    hostPassphrases: Record<string, string>;
    hostPassphraseVersion: Record<string, number>;
    reconnectTokens: Record<string, number>;
    deleteCandidate: WorkspaceConfig | null;
    closeTabCandidate: WorkspaceConfig | null;
    closeAppCandidate: CloseRequestKind | null;
    renameGroupCandidate: string | null;
    ungroupCandidate: string | null;
    createGroupModalOpen: boolean;
    loading: boolean;
    refreshing: boolean;
    hostsLoading: boolean;
    savingWorkspace: boolean;
    savingGroupAction: boolean;
    deletingWorkspace: boolean;
    closingApp: boolean;
    errorBanner: string | null;
    toastNotice: ToastNotice | null;
}

const state = reactive<WorkspaceStoreState>({
    hosts: [],
    workspaces: [],
    openWorkspaceIds: [],
    activeWorkspaceId: null,
    sidebarCollapsed: readStoredSidebarCollapsed(),
    sidebarWidth: readStoredSidebarWidth(),
    collapsedGroups: readStoredCollapsedGroups(),
    activePanelId: null,
    searchQuery: '',
    editingWorkspace: null,
    presetHostAlias: null,
    presetGroup: '',
    workspaceModalOpen: false,
    workspaceModalMode: WorkspaceModalMode.Create,
    hostsDrawerOpen: false,
    hostPassphrases: {},
    hostPassphraseVersion: {},
    reconnectTokens: {},
    deleteCandidate: null,
    closeTabCandidate: null,
    closeAppCandidate: null,
    renameGroupCandidate: null,
    ungroupCandidate: null,
    createGroupModalOpen: false,
    loading: false,
    refreshing: false,
    hostsLoading: false,
    savingWorkspace: false,
    savingGroupAction: false,
    deletingWorkspace: false,
    closingApp: false,
    errorBanner: null,
    toastNotice: null,
});

const ratioDebounceTimers = new Map<string, ReturnType<typeof setTimeout>>();
let reorderRequestSeq = 0;
let toastTimer: ReturnType<typeof setTimeout> | null = null;

const openWorkspaces = computed<WorkspaceConfig[]>(() =>
    state.openWorkspaceIds
        .map((id) => state.workspaces.find((ws) => ws.id === id) ?? null)
        .filter((ws): ws is WorkspaceConfig => ws !== null),
);

const activeWorkspace = computed<WorkspaceConfig | null>(() => {
    if (!state.activeWorkspaceId) {
        return null;
    }
    return state.workspaces.find((ws) => ws.id === state.activeWorkspaceId) ?? null;
});

const groupNames = computed<string[]>(() => {
    const names: string[] = [];
    const seen = new Set<string>();
    state.workspaces.forEach((ws) => {
        const group = ws.group.trim();
        if (group && !seen.has(group)) {
            seen.add(group);
            names.push(group);
        }
    });
    return names;
});

const hasGroups = computed<boolean>(() => groupNames.value.length > 0);

const filteredWorkspaces = computed<WorkspaceConfig[]>(() => {
    const query = state.searchQuery.trim().toLowerCase();
    if (!query) {
        return state.workspaces;
    }
    return state.workspaces.filter(
        (ws) =>
            ws.name.toLowerCase().includes(query) ||
            ws.hostAlias.toLowerCase().includes(query) ||
            ws.group.toLowerCase().includes(query),
    );
});

const groupedSections = computed<WorkspaceGroupSection[]>(() => {
    if (!hasGroups.value) {
        return [];
    }

    const openIdSet = new Set(state.openWorkspaceIds);
    const hasQuery = state.searchQuery.trim().length > 0;
    const filteredIds = new Set(filteredWorkspaces.value.map((ws) => ws.id));

    const totalByKey = new Map<string, number>();
    const openByKey = new Map<string, number>();
    const visibleByKey = new Map<string, WorkspaceConfig[]>();

    state.workspaces.forEach((ws) => {
        const key = ws.group.trim() || UNGROUPED_GROUP_KEY;
        totalByKey.set(key, (totalByKey.get(key) ?? 0) + 1);
        if (openIdSet.has(ws.id)) {
            openByKey.set(key, (openByKey.get(key) ?? 0) + 1);
        }
        if (filteredIds.has(ws.id)) {
            const list = visibleByKey.get(key) ?? [];
            list.push(ws);
            visibleByKey.set(key, list);
        }
    });

    const sections: WorkspaceGroupSection[] = [];
    groupNames.value.forEach((groupName) => {
        const visibleList = visibleByKey.get(groupName) ?? [];
        if (hasQuery && visibleList.length === 0) {
            return;
        }
        sections.push({
            key: groupName,
            name: groupName,
            isUngrouped: false,
            workspaces: visibleList,
            totalCount: totalByKey.get(groupName) ?? visibleList.length,
            openCount: openByKey.get(groupName) ?? 0,
        });
    });

    const ungroupedVisible = visibleByKey.get(UNGROUPED_GROUP_KEY) ?? [];
    const ungroupedTotal = totalByKey.get(UNGROUPED_GROUP_KEY) ?? 0;
    if (ungroupedTotal > 0 && (!hasQuery || ungroupedVisible.length > 0)) {
        sections.push({
            key: UNGROUPED_GROUP_KEY,
            name: '未分组',
            isUngrouped: true,
            workspaces: ungroupedVisible,
            totalCount: ungroupedTotal,
            openCount: openByKey.get(UNGROUPED_GROUP_KEY) ?? 0,
        });
    }

    return sections;
});

const allGroupsCollapsed = computed<boolean>(() => {
    if (groupedSections.value.length === 0) {
        return false;
    }
    return groupedSections.value.every((section) => state.collapsedGroups.includes(section.key));
});

const dismissErrorBanner = (): void => {
    state.errorBanner = null;
};

const setErrorBanner = (message: string): void => {
    state.errorBanner = message;
};

const dismissToast = (): void => {
    if (toastTimer) {
        clearTimeout(toastTimer);
        toastTimer = null;
    }
    state.toastNotice = null;
};

const showToast = (message: string, tone: ToastTone = ToastTone.Success): void => {
    if (toastTimer) {
        clearTimeout(toastTimer);
        toastTimer = null;
    }
    state.toastNotice = {
        tone,
        message,
    };
    toastTimer = setTimeout(() => {
        state.toastNotice = null;
        toastTimer = null;
    }, TOAST_DURATION_MS);
};

const getHostByAlias = (alias: string): SshHostConfig | null =>
    state.hosts.find((host) => host.alias === alias) ?? null;

const getWorkspaceById = (id: string): WorkspaceConfig | null =>
    state.workspaces.find((ws) => ws.id === id) ?? null;

const isWorkspaceOpen = (id: string): boolean => state.openWorkspaceIds.includes(id);

const getReconnectToken = (workspaceId: string): number =>
    state.reconnectTokens[workspaceId] ?? 0;

const getHostPassphrase = (hostAlias: string): string | null =>
    state.hostPassphrases[hostAlias] ?? null;

const getPassphraseVersion = (hostAlias: string): number =>
    state.hostPassphraseVersion[hostAlias] ?? 0;

const setHostPassphrase = (hostAlias: string, passphrase: string): void => {
    state.hostPassphrases[hostAlias] = passphrase;
    state.hostPassphraseVersion[hostAlias] = (state.hostPassphraseVersion[hostAlias] ?? 0) + 1;
};

const clearPassphraseForHost = async (hostAlias: string): Promise<void> => {
    delete state.hostPassphrases[hostAlias];
    try {
        await apiClearHostPassphrase(hostAlias);
    } catch {
        // 忽略清理后端密码缓存时的非致命错误
    }
};

const refreshHosts = async (): Promise<void> => {
    state.hostsLoading = true;
    try {
        state.hosts = await apiListSshHosts();
        showToast(`已刷新 SSH 主机（${state.hosts.length} 台）`, ToastTone.Success);
    } catch (error) {
        dismissToast();
        const parsed = parseErrorPayload(error);
        setErrorBanner(`加载 SSH 主机失败：${parsed.message}`);
    } finally {
        state.hostsLoading = false;
    }
};

const applyLoadedConfig = (hosts: SshHostConfig[], workspaces: WorkspaceConfig[]): void => {
    const normalizedWorkspaces = workspaces.map(normalizeWorkspaceItem);
    const validIds = new Set(normalizedWorkspaces.map((ws) => ws.id));
    const validGroups = new Set(
        normalizedWorkspaces.map((ws) => ws.group).filter((group) => group.length > 0),
    );

    state.hosts = hosts;
    state.workspaces = normalizedWorkspaces;

    const removedOpenIds = state.openWorkspaceIds.filter((id) => !validIds.has(id));
    if (removedOpenIds.length > 0) {
        removedOpenIds.forEach((id) => {
            const pendingTimer = ratioDebounceTimers.get(id);
            if (pendingTimer) {
                clearTimeout(pendingTimer);
                ratioDebounceTimers.delete(id);
            }
            delete state.reconnectTokens[id];
        });
        state.openWorkspaceIds = state.openWorkspaceIds.filter((id) => validIds.has(id));
    }

    if (state.activeWorkspaceId && !state.openWorkspaceIds.includes(state.activeWorkspaceId)) {
        state.activeWorkspaceId = state.openWorkspaceIds[0] ?? null;
    }

    if (state.activeWorkspaceId) {
        const activeWs = normalizedWorkspaces.find((ws) => ws.id === state.activeWorkspaceId) ?? null;
        if (!activeWs) {
            state.activePanelId = null;
        } else if (!activeWs.panels.some((panel) => panel.id === state.activePanelId)) {
            state.activePanelId = activeWs.panels[0]?.id ?? null;
        }
    } else {
        state.activePanelId = null;
    }

    if (state.deleteCandidate) {
        state.deleteCandidate =
            normalizedWorkspaces.find((ws) => ws.id === state.deleteCandidate?.id) ?? null;
    }
    if (state.closeTabCandidate) {
        state.closeTabCandidate =
            normalizedWorkspaces.find((ws) => ws.id === state.closeTabCandidate?.id) ?? null;
    }
    if (state.renameGroupCandidate && !validGroups.has(state.renameGroupCandidate)) {
        state.renameGroupCandidate = null;
    }
    if (state.ungroupCandidate && !validGroups.has(state.ungroupCandidate)) {
        state.ungroupCandidate = null;
    }
};

const init = async (): Promise<void> => {
    state.loading = true;
    state.errorBanner = null;
    try {
        const [hosts, workspaces] = await Promise.all([apiListSshHosts(), apiListWorkspaces()]);
        applyLoadedConfig(hosts, workspaces);
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`初始化配置失败：${parsed.message}`);
    } finally {
        state.loading = false;
    }
};

const refreshAll = async (): Promise<void> => {
    if (state.refreshing) {
        return;
    }
    state.refreshing = true;
    state.hostsLoading = true;
    state.errorBanner = null;
    reorderRequestSeq += 1;
    try {
        const [hosts, workspaces] = await Promise.all([apiListSshHosts(), apiListWorkspaces()]);
        applyLoadedConfig(hosts, workspaces);
        showToast(
            `已刷新：${state.workspaces.length} 个工作区，${state.hosts.length} 台主机`,
            ToastTone.Success,
        );
    } catch (error) {
        dismissToast();
        const parsed = parseErrorPayload(error);
        setErrorBanner(`刷新工作区与 SSH 主机失败：${parsed.message}`);
    } finally {
        state.refreshing = false;
        state.hostsLoading = false;
    }
};

const openWorkspace = async (workspaceId: string): Promise<void> => {
    const target = state.workspaces.find((ws) => ws.id === workspaceId);
    if (!target) {
        return;
    }
    if (!state.openWorkspaceIds.includes(workspaceId)) {
        state.openWorkspaceIds.push(workspaceId);
    }
    state.activeWorkspaceId = workspaceId;
    if (
        !state.activePanelId ||
        !target.panels.some((panel) => panel.id === state.activePanelId)
    ) {
        state.activePanelId = target.panels[0]?.id ?? null;
    }

    target.lastUsedAt = Date.now();

    try {
        const touched = await apiTouchWorkspace(workspaceId);
        const existing = state.workspaces.find((ws) => ws.id === workspaceId);
        if (existing && touched && typeof touched.lastUsedAt === 'number') {
            existing.lastUsedAt = touched.lastUsedAt;
        }
    } catch {
        // 最近使用时间更新失败不阻塞工作区打开
    }
};

const closeWorkspaceTab = (workspaceId: string): void => {
    const index = state.openWorkspaceIds.indexOf(workspaceId);
    if (index === -1) {
        return;
    }
    state.openWorkspaceIds.splice(index, 1);

    if (state.activeWorkspaceId === workspaceId) {
        const nextId =
            state.openWorkspaceIds[index] ??
            state.openWorkspaceIds[index - 1] ??
            null;
        state.activeWorkspaceId = nextId;
        const nextWs = nextId ? getWorkspaceById(nextId) : null;
        state.activePanelId = nextWs?.panels[0]?.id ?? null;
    }
};

const saveWorkspace = async (workspace: WorkspaceConfig): Promise<WorkspaceConfig | null> => {
    state.savingWorkspace = true;
    state.errorBanner = null;
    try {
        const payload: WorkspaceConfig = normalizeWorkspaceItem(workspace);
        const existed = state.workspaces.some((ws) => ws.id === payload.id);
        const saved = await apiSaveWorkspace(payload);
        const normalizedSaved = normalizeWorkspaceItem(saved);

        const index = state.workspaces.findIndex((ws) => ws.id === normalizedSaved.id);
        if (index >= 0) {
            state.workspaces.splice(index, 1, normalizedSaved);
        } else {
            state.workspaces.push(normalizedSaved);
        }

        const targetGroupKey = normalizedSaved.group || UNGROUPED_GROUP_KEY;
        if (!existed && state.collapsedGroups.includes(targetGroupKey)) {
            setGroupCollapsed(targetGroupKey, false);
        }

        if (!existed) {
            await openWorkspace(normalizedSaved.id);
        } else if (state.activeWorkspaceId === normalizedSaved.id) {
            if (!normalizedSaved.panels.some((panel) => panel.id === state.activePanelId)) {
                state.activePanelId = normalizedSaved.panels[0]?.id ?? null;
            }
        }
        return normalizedSaved;
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`保存工作区失败：${parsed.message}`);
        return null;
    } finally {
        state.savingWorkspace = false;
    }
};

const duplicateWorkspace = async (workspace: WorkspaceConfig): Promise<void> => {
    const cloned: WorkspaceConfig = {
        id: createUniqueId('ws'),
        name: `${workspace.name} 副本`,
        group: workspace.group,
        hostAlias: workspace.hostAlias,
        lastUsedAt: 0,
        panels: normalizePanelsRatios(
            workspace.panels.map((panel) => ({
                ...panel,
                id: createUniqueId('pane'),
            })),
        ),
    };
    state.savingWorkspace = true;
    state.errorBanner = null;
    try {
        const saved = await apiSaveWorkspace(cloned);
        state.workspaces.push(normalizeWorkspaceItem(saved));
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`复制工作区失败：${parsed.message}`);
    } finally {
        state.savingWorkspace = false;
    }
};

const deleteWorkspace = async (workspaceId: string): Promise<void> => {
    state.deletingWorkspace = true;
    state.errorBanner = null;
    try {
        const pendingTimer = ratioDebounceTimers.get(workspaceId);
        if (pendingTimer) {
            clearTimeout(pendingTimer);
            ratioDebounceTimers.delete(workspaceId);
        }
        await apiDeleteWorkspace(workspaceId);
        closeWorkspaceTab(workspaceId);
        state.workspaces = state.workspaces.filter((ws) => ws.id !== workspaceId);
        delete state.reconnectTokens[workspaceId];
        if (state.deleteCandidate?.id === workspaceId) {
            state.deleteCandidate = null;
        }
        if (state.closeTabCandidate?.id === workspaceId) {
            state.closeTabCandidate = null;
        }
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`删除工作区失败：${parsed.message}`);
    } finally {
        state.deletingWorkspace = false;
    }
};

const requestDeleteWorkspace = (workspace: WorkspaceConfig): void => {
    state.deleteCandidate = workspace;
};

const cancelDeleteWorkspace = (): void => {
    state.deleteCandidate = null;
};

const confirmDeleteWorkspace = async (): Promise<void> => {
    if (!state.deleteCandidate) {
        return;
    }
    await deleteWorkspace(state.deleteCandidate.id);
};

const requestCloseWorkspaceTab = (workspaceId: string): void => {
    if (state.closeAppCandidate || state.deleteCandidate) {
        return;
    }
    const target = state.workspaces.find((ws) => ws.id === workspaceId) ?? null;
    if (!target || !state.openWorkspaceIds.includes(workspaceId)) {
        return;
    }
    state.closeTabCandidate = target;
};

const cancelCloseWorkspaceTab = (): void => {
    state.closeTabCandidate = null;
};

const confirmCloseWorkspaceTab = (): void => {
    const target = state.closeTabCandidate;
    if (!target) {
        return;
    }
    state.closeTabCandidate = null;
    closeWorkspaceTab(target.id);
};

const executeCloseApp = async (kind: CloseRequestKind): Promise<void> => {
    if (state.closingApp) {
        return;
    }
    state.closingApp = true;
    try {
        await apiConfirmCloseApp(kind);
    } catch (error) {
        state.closingApp = false;
        const parsed = parseErrorPayload(error);
        setErrorBanner(`关闭应用失败：${parsed.message}`);
    }
};

const requestCloseApp = (kind: CloseRequestKind): void => {
    if (state.closingApp) {
        return;
    }
    if (state.openWorkspaceIds.length === 0) {
        state.closeTabCandidate = null;
        state.closeAppCandidate = null;
        void executeCloseApp(kind);
        return;
    }
    state.closeTabCandidate = null;
    state.closeAppCandidate = kind;
};

const cancelCloseApp = (): void => {
    if (state.closingApp) {
        return;
    }
    state.closeAppCandidate = null;
};

const confirmCloseApp = async (): Promise<void> => {
    const kind = state.closeAppCandidate;
    if (!kind) {
        return;
    }
    await executeCloseApp(kind);
};

const updateRatiosDebounced = (workspaceId: string, ratios: Record<string, number>): void => {
    const target = state.workspaces.find((ws) => ws.id === workspaceId);
    if (target) {
        target.panels.forEach((panel) => {
            const nextRatio = ratios[panel.id];
            if (typeof nextRatio === 'number' && Number.isFinite(nextRatio)) {
                panel.ratio = nextRatio;
            }
        });
    }

    const existingTimer = ratioDebounceTimers.get(workspaceId);
    if (existingTimer) {
        clearTimeout(existingTimer);
    }

    const timer = setTimeout(() => {
        ratioDebounceTimers.delete(workspaceId);
        void apiUpdatePanelRatios(workspaceId, ratios).catch(() => {
            // 比例持久化失败时保留当前内存布局，不打断终端操作
        });
    }, RATIO_DEBOUNCE_MS);

    ratioDebounceTimers.set(workspaceId, timer);
};

const reorderWorkspaces = async (orderedIds: string[]): Promise<void> => {
    const previous = [...state.workspaces];
    const next = applySubsetOrder(previous, orderedIds);
    const changed = next.some((workspace, index) => workspace.id !== previous[index]?.id);
    if (!changed) {
        return;
    }

    state.workspaces = next;
    state.errorBanner = null;
    const seq = ++reorderRequestSeq;

    try {
        const persisted = await apiReorderWorkspaces(next.map((workspace) => workspace.id));
        if (seq !== reorderRequestSeq) {
            return;
        }
        state.workspaces = persisted.map(normalizeWorkspaceItem);
    } catch (error) {
        if (seq === reorderRequestSeq) {
            state.workspaces = previous;
        }
        const parsed = parseErrorPayload(error);
        setErrorBanner(`保存工作区排序失败：${parsed.message}`);
    }
};

const moveWorkspaceAndReorder = async (
    workspaceId: string,
    targetGroup: string,
    orderedIds: string[],
): Promise<void> => {
    const normalizedGroup = targetGroup.trim();
    const previous = state.workspaces.map((ws) => ({ ...ws }));
    const targetWorkspace = previous.find((ws) => ws.id === workspaceId);
    if (!targetWorkspace) {
        return;
    }

    const updatedList = previous.map((ws) =>
        ws.id === workspaceId ? { ...ws, group: normalizedGroup } : ws,
    );
    const next = applyFullWorkspaceOrder(updatedList, orderedIds);

    const groupChanged = targetWorkspace.group !== normalizedGroup;
    const orderChanged = next.some((workspace, index) => workspace.id !== previous[index]?.id);
    if (!groupChanged && !orderChanged) {
        return;
    }

    state.workspaces = next;
    state.errorBanner = null;
    const seq = ++reorderRequestSeq;

    try {
        const persisted = await apiMoveWorkspaceToGroup(
            workspaceId,
            normalizedGroup,
            next.map((workspace) => workspace.id),
        );
        if (seq !== reorderRequestSeq) {
            return;
        }
        state.workspaces = persisted.map(normalizeWorkspaceItem);
        if (groupChanged) {
            const groupLabel = normalizedGroup || '未分组';
            const targetKey = normalizedGroup || UNGROUPED_GROUP_KEY;
            if (state.collapsedGroups.includes(targetKey)) {
                showToast(`已移至「${groupLabel}」`, ToastTone.Info);
            }
        }
    } catch (error) {
        if (seq === reorderRequestSeq) {
            state.workspaces = previous;
        }
        const parsed = parseErrorPayload(error);
        setErrorBanner(`调整工作区分组失败：${parsed.message}`);
    }
};

const reorderGroups = async (orderedGroupNames: string[]): Promise<void> => {
    const seen = new Set<string>();
    const finalGroupOrder: string[] = [];
    orderedGroupNames.forEach((name) => {
        const trimmed = name.trim();
        if (trimmed && groupNames.value.includes(trimmed) && !seen.has(trimmed)) {
            seen.add(trimmed);
            finalGroupOrder.push(trimmed);
        }
    });
    groupNames.value.forEach((name) => {
        if (!seen.has(name)) {
            seen.add(name);
            finalGroupOrder.push(name);
        }
    });

    const orderedIds: string[] = [];
    finalGroupOrder.forEach((groupName) => {
        state.workspaces.forEach((ws) => {
            if (ws.group === groupName) {
                orderedIds.push(ws.id);
            }
        });
    });
    state.workspaces.forEach((ws) => {
        if (!ws.group) {
            orderedIds.push(ws.id);
        }
    });

    await reorderWorkspaces(orderedIds);
};

const isGroupCollapsed = (groupKey: string): boolean => {
    if (state.searchQuery.trim().length > 0) {
        return false;
    }
    return state.collapsedGroups.includes(groupKey);
};

const setGroupCollapsed = (groupKey: string, collapsed: boolean): void => {
    const exists = state.collapsedGroups.includes(groupKey);
    if (collapsed && !exists) {
        state.collapsedGroups = [...state.collapsedGroups, groupKey];
        writeStoredCollapsedGroups(state.collapsedGroups);
    } else if (!collapsed && exists) {
        state.collapsedGroups = state.collapsedGroups.filter((key) => key !== groupKey);
        writeStoredCollapsedGroups(state.collapsedGroups);
    }
};

const toggleGroupCollapsed = (groupKey: string): void => {
    const currentlyCollapsed = state.collapsedGroups.includes(groupKey);
    setGroupCollapsed(groupKey, !currentlyCollapsed);
};

const setAllGroupsCollapsed = (collapsed: boolean): void => {
    if (!collapsed) {
        state.collapsedGroups = [];
        writeStoredCollapsedGroups([]);
        return;
    }
    const keys = [...groupNames.value];
    if (state.workspaces.some((ws) => !ws.group)) {
        keys.push(UNGROUPED_GROUP_KEY);
    }
    state.collapsedGroups = keys;
    writeStoredCollapsedGroups(keys);
};

const getGroupWorkspaceCount = (groupName: string): number =>
    state.workspaces.filter((ws) => ws.group === groupName).length;

const requestRenameGroup = (groupName: string): void => {
    if (!groupName.trim()) {
        return;
    }
    state.renameGroupCandidate = groupName;
};

const cancelRenameGroup = (): void => {
    if (state.savingGroupAction) {
        return;
    }
    state.renameGroupCandidate = null;
};

const confirmRenameGroup = async (newGroupName: string): Promise<boolean> => {
    const oldGroup = state.renameGroupCandidate;
    const trimmedTarget = newGroupName.trim();
    if (!oldGroup || !trimmedTarget || state.savingGroupAction) {
        return false;
    }
    if (oldGroup === trimmedTarget) {
        state.renameGroupCandidate = null;
        return true;
    }

    const willMerge = groupNames.value.includes(trimmedTarget);
    state.savingGroupAction = true;
    state.errorBanner = null;
    try {
        const updated = await apiRenameWorkspaceGroup(oldGroup, trimmedTarget);
        state.workspaces = updated.map(normalizeWorkspaceItem);

        const wasCollapsed = state.collapsedGroups.includes(oldGroup);
        if (wasCollapsed) {
            const nextCollapsed = state.collapsedGroups.filter((key) => key !== oldGroup);
            if (!willMerge && !nextCollapsed.includes(trimmedTarget)) {
                nextCollapsed.push(trimmedTarget);
            }
            state.collapsedGroups = nextCollapsed;
            writeStoredCollapsedGroups(nextCollapsed);
        }

        state.renameGroupCandidate = null;
        showToast(
            willMerge
                ? `已将分组「${oldGroup}」合并到「${trimmedTarget}」`
                : `已将分组重命名为「${trimmedTarget}」`,
            ToastTone.Success,
        );
        return true;
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`重命名分组失败：${parsed.message}`);
        return false;
    } finally {
        state.savingGroupAction = false;
    }
};

const requestUngroup = (groupName: string): void => {
    if (!groupName.trim()) {
        return;
    }
    state.ungroupCandidate = groupName;
};

const cancelUngroup = (): void => {
    if (state.savingGroupAction) {
        return;
    }
    state.ungroupCandidate = null;
};

const confirmUngroup = async (): Promise<void> => {
    const targetGroup = state.ungroupCandidate;
    if (!targetGroup || state.savingGroupAction) {
        return;
    }
    state.savingGroupAction = true;
    state.errorBanner = null;
    try {
        const updated = await apiRenameWorkspaceGroup(targetGroup, '');
        state.workspaces = updated.map(normalizeWorkspaceItem);

        if (state.collapsedGroups.includes(targetGroup)) {
            state.collapsedGroups = state.collapsedGroups.filter((key) => key !== targetGroup);
            writeStoredCollapsedGroups(state.collapsedGroups);
        }

        state.ungroupCandidate = null;
        showToast(`已解散分组「${targetGroup}」，工作区已移至未分组`, ToastTone.Info);
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`解散分组失败：${parsed.message}`);
    } finally {
        state.savingGroupAction = false;
    }
};

const openCreateGroupModal = (): void => {
    state.createGroupModalOpen = true;
};

const closeCreateGroupModal = (): void => {
    if (state.savingGroupAction) {
        return;
    }
    state.createGroupModalOpen = false;
};

const assignWorkspacesToGroup = async (
    groupName: string,
    workspaceIds: string[],
): Promise<boolean> => {
    const trimmedGroup = groupName.trim();
    if (!trimmedGroup || workspaceIds.length === 0 || state.savingGroupAction) {
        return false;
    }

    const existedGroup = groupNames.value.includes(trimmedGroup);
    state.savingGroupAction = true;
    state.errorBanner = null;
    try {
        const updated = await apiAssignWorkspaceGroup(trimmedGroup, workspaceIds);
        state.workspaces = updated.map(normalizeWorkspaceItem);

        if (state.collapsedGroups.includes(trimmedGroup)) {
            setGroupCollapsed(trimmedGroup, false);
        }

        state.createGroupModalOpen = false;
        showToast(
            existedGroup
                ? `已将 ${workspaceIds.length} 个工作区加入分组「${trimmedGroup}」`
                : `已创建分组「${trimmedGroup}」（${workspaceIds.length} 个工作区）`,
            ToastTone.Success,
        );
        return true;
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`分配工作区分组失败：${parsed.message}`);
        return false;
    } finally {
        state.savingGroupAction = false;
    }
};

const toggleSidebar = (): void => {
    state.sidebarCollapsed = !state.sidebarCollapsed;
    writeStoredSidebarCollapsed(state.sidebarCollapsed);
};

const setSidebarWidth = (width: number, persist = false): void => {
    const clamped = clampSidebarWidth(width);
    state.sidebarWidth = clamped;
    if (persist) {
        writeStoredSidebarWidth(clamped);
    }
};

const resetSidebarWidth = (): void => {
    const clamped = clampSidebarWidth(SIDEBAR_DEFAULT_WIDTH);
    state.sidebarWidth = clamped;
    writeStoredSidebarWidth(clamped);
};

const setActivePanel = (panelId: string | null): void => {
    state.activePanelId = panelId;
};

const triggerWorkspaceReconnect = (workspaceId: string): void => {
    state.reconnectTokens[workspaceId] = (state.reconnectTokens[workspaceId] ?? 0) + 1;
};

const openCreateWorkspaceModal = (hostAlias: string | null = null, group = ''): void => {
    state.workspaceModalMode = WorkspaceModalMode.Create;
    state.editingWorkspace = null;
    state.presetHostAlias = hostAlias;
    state.presetGroup = group.trim();
    state.workspaceModalOpen = true;
};

const openEditWorkspaceModal = (workspace: WorkspaceConfig): void => {
    state.workspaceModalMode = WorkspaceModalMode.Edit;
    state.editingWorkspace = {
        ...workspace,
        panels: workspace.panels.map((panel) => ({ ...panel })),
    };
    state.presetHostAlias = null;
    state.presetGroup = '';
    state.workspaceModalOpen = true;
};

const closeWorkspaceModal = (): void => {
    state.workspaceModalOpen = false;
    state.editingWorkspace = null;
    state.presetHostAlias = null;
    state.presetGroup = '';
};

const openHostsDrawer = (): void => {
    state.hostsDrawerOpen = true;
};

const closeHostsDrawer = (): void => {
    state.hostsDrawerOpen = false;
};

export const workspaceStore = {
    state,
    openWorkspaces,
    activeWorkspace,
    groupNames,
    hasGroups,
    filteredWorkspaces,
    groupedSections,
    allGroupsCollapsed,
    init,
    refreshAll,
    refreshHosts,
    openWorkspace,
    closeWorkspaceTab,
    saveWorkspace,
    duplicateWorkspace,
    deleteWorkspace,
    requestDeleteWorkspace,
    cancelDeleteWorkspace,
    confirmDeleteWorkspace,
    requestCloseWorkspaceTab,
    cancelCloseWorkspaceTab,
    confirmCloseWorkspaceTab,
    requestCloseApp,
    cancelCloseApp,
    confirmCloseApp,
    updateRatiosDebounced,
    reorderWorkspaces,
    moveWorkspaceAndReorder,
    reorderGroups,
    isGroupCollapsed,
    setGroupCollapsed,
    toggleGroupCollapsed,
    setAllGroupsCollapsed,
    getGroupWorkspaceCount,
    requestRenameGroup,
    cancelRenameGroup,
    confirmRenameGroup,
    requestUngroup,
    cancelUngroup,
    confirmUngroup,
    openCreateGroupModal,
    closeCreateGroupModal,
    assignWorkspacesToGroup,
    toggleSidebar,
    setSidebarWidth,
    resetSidebarWidth,
    setActivePanel,
    triggerWorkspaceReconnect,
    openCreateWorkspaceModal,
    openEditWorkspaceModal,
    closeWorkspaceModal,
    openHostsDrawer,
    closeHostsDrawer,
    getHostByAlias,
    getWorkspaceById,
    isWorkspaceOpen,
    getReconnectToken,
    getHostPassphrase,
    getPassphraseVersion,
    setHostPassphrase,
    clearPassphraseForHost,
    dismissErrorBanner,
    showToast,
    dismissToast,
};
