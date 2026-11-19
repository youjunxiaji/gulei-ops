import { computed, reactive } from 'vue';
import {
    clearHostPassphrase as apiClearHostPassphrase,
    deleteWorkspace as apiDeleteWorkspace,
    listSshHosts as apiListSshHosts,
    listWorkspaces as apiListWorkspaces,
    saveWorkspace as apiSaveWorkspace,
    touchWorkspace as apiTouchWorkspace,
    updatePanelRatios as apiUpdatePanelRatios,
} from '../services/tauriApi';
import { SshHostConfig, WorkspaceConfig } from '../types/ops';
import { WorkspaceModalMode } from '../types/ui';
import { createUniqueId, normalizePanelsRatios, parseErrorPayload } from '../utils/format';

const SIDEBAR_STORAGE_KEY = 'gulei-ops:sidebar-collapsed';
const RATIO_DEBOUNCE_MS = 320;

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

interface WorkspaceStoreState {
    hosts: SshHostConfig[];
    workspaces: WorkspaceConfig[];
    openWorkspaceIds: string[];
    activeWorkspaceId: string | null;
    sidebarCollapsed: boolean;
    activePanelId: string | null;
    searchQuery: string;
    editingWorkspace: WorkspaceConfig | null;
    presetHostAlias: string | null;
    workspaceModalOpen: boolean;
    workspaceModalMode: WorkspaceModalMode;
    hostsDrawerOpen: boolean;
    hostPassphrases: Record<string, string>;
    hostPassphraseVersion: Record<string, number>;
    reconnectTokens: Record<string, number>;
    deleteCandidate: WorkspaceConfig | null;
    loading: boolean;
    hostsLoading: boolean;
    savingWorkspace: boolean;
    deletingWorkspace: boolean;
    errorBanner: string | null;
}

const state = reactive<WorkspaceStoreState>({
    hosts: [],
    workspaces: [],
    openWorkspaceIds: [],
    activeWorkspaceId: null,
    sidebarCollapsed: readStoredSidebarCollapsed(),
    activePanelId: null,
    searchQuery: '',
    editingWorkspace: null,
    presetHostAlias: null,
    workspaceModalOpen: false,
    workspaceModalMode: WorkspaceModalMode.Create,
    hostsDrawerOpen: false,
    hostPassphrases: {},
    hostPassphraseVersion: {},
    reconnectTokens: {},
    deleteCandidate: null,
    loading: false,
    hostsLoading: false,
    savingWorkspace: false,
    deletingWorkspace: false,
    errorBanner: null,
});

const ratioDebounceTimers = new Map<string, ReturnType<typeof setTimeout>>();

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

const sortedWorkspaces = computed<WorkspaceConfig[]>(() => {
    const query = state.searchQuery.trim().toLowerCase();
    const list = state.workspaces.filter((ws) => {
        if (!query) {
            return true;
        }
        return (
            ws.name.toLowerCase().includes(query) || ws.hostAlias.toLowerCase().includes(query)
        );
    });
    return [...list].sort((a, b) => {
        if (b.lastUsedAt !== a.lastUsedAt) {
            return b.lastUsedAt - a.lastUsedAt;
        }
        return a.name.localeCompare(b.name, 'zh-CN');
    });
});

const dismissErrorBanner = (): void => {
    state.errorBanner = null;
};

const setErrorBanner = (message: string): void => {
    state.errorBanner = message;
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
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`加载 SSH 主机失败：${parsed.message}`);
    } finally {
        state.hostsLoading = false;
    }
};

const init = async (): Promise<void> => {
    state.loading = true;
    state.errorBanner = null;
    try {
        const [hosts, workspaces] = await Promise.all([apiListSshHosts(), apiListWorkspaces()]);
        state.hosts = hosts;
        state.workspaces = workspaces.map((ws) => ({
            ...ws,
            panels: normalizePanelsRatios(ws.panels),
        }));
    } catch (error) {
        const parsed = parseErrorPayload(error);
        setErrorBanner(`初始化配置失败：${parsed.message}`);
    } finally {
        state.loading = false;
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
        const payload: WorkspaceConfig = {
            ...workspace,
            panels: normalizePanelsRatios(workspace.panels),
        };
        const existed = state.workspaces.some((ws) => ws.id === payload.id);
        const saved = await apiSaveWorkspace(payload);
        const normalizedSaved: WorkspaceConfig = {
            ...saved,
            panels: normalizePanelsRatios(saved.panels),
        };

        const index = state.workspaces.findIndex((ws) => ws.id === normalizedSaved.id);
        if (index >= 0) {
            state.workspaces.splice(index, 1, normalizedSaved);
        } else {
            state.workspaces.unshift(normalizedSaved);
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
        state.workspaces.unshift({
            ...saved,
            panels: normalizePanelsRatios(saved.panels),
        });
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

const toggleSidebar = (): void => {
    state.sidebarCollapsed = !state.sidebarCollapsed;
    writeStoredSidebarCollapsed(state.sidebarCollapsed);
};

const setActivePanel = (panelId: string | null): void => {
    state.activePanelId = panelId;
};

const triggerWorkspaceReconnect = (workspaceId: string): void => {
    state.reconnectTokens[workspaceId] = (state.reconnectTokens[workspaceId] ?? 0) + 1;
};

const openCreateWorkspaceModal = (hostAlias: string | null = null): void => {
    state.workspaceModalMode = WorkspaceModalMode.Create;
    state.editingWorkspace = null;
    state.presetHostAlias = hostAlias;
    state.workspaceModalOpen = true;
};

const openEditWorkspaceModal = (workspace: WorkspaceConfig): void => {
    state.workspaceModalMode = WorkspaceModalMode.Edit;
    state.editingWorkspace = {
        ...workspace,
        panels: workspace.panels.map((panel) => ({ ...panel })),
    };
    state.presetHostAlias = null;
    state.workspaceModalOpen = true;
};

const closeWorkspaceModal = (): void => {
    state.workspaceModalOpen = false;
    state.editingWorkspace = null;
    state.presetHostAlias = null;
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
    sortedWorkspaces,
    init,
    refreshHosts,
    openWorkspace,
    closeWorkspaceTab,
    saveWorkspace,
    duplicateWorkspace,
    deleteWorkspace,
    requestDeleteWorkspace,
    cancelDeleteWorkspace,
    confirmDeleteWorkspace,
    updateRatiosDebounced,
    toggleSidebar,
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
};
