import { Channel, invoke } from '@tauri-apps/api/core';
import {
    CloseRequestEvent,
    CloseRequestKind,
    DockerContainerDetail,
    MonitorEvent,
    SshHostConfig,
    TerminalEvent,
    WorkspaceConfig,
} from '../types/ops';

export interface OpenTerminalParams {
    hostAlias: string;
    cols: number;
    rows: number;
    startupDir: string;
    startupCmd: string;
    passphrase?: string | null;
    onEvent: Channel<TerminalEvent>;
}

export interface StartMonitorParams {
    hostAlias: string;
    intervalMs: number;
    passphrase?: string | null;
    onEvent: Channel<MonitorEvent>;
}

export interface InspectDockerContainerParams {
    hostAlias: string;
    containerId: string;
    passphrase?: string | null;
}

// 获取解析自 ~/.ssh/config 的主机列表
export const listSshHosts = (): Promise<SshHostConfig[]> =>
    invoke<SshHostConfig[]>('list_ssh_hosts');

// 获取全部已保存的工作区配置
export const listWorkspaces = (): Promise<WorkspaceConfig[]> =>
    invoke<WorkspaceConfig[]>('list_workspaces');

// 新增或更新工作区配置
export const saveWorkspace = (workspace: WorkspaceConfig): Promise<WorkspaceConfig> =>
    invoke<WorkspaceConfig>('save_workspace', { workspace });

// 删除指定工作区
export const deleteWorkspace = (workspaceId: string): Promise<void> =>
    invoke<void>('delete_workspace', { workspaceId });

// 持久化工作区面板宽度比例
export const updatePanelRatios = (
    workspaceId: string,
    ratios: Record<string, number>,
): Promise<void> => invoke<void>('update_panel_ratios', { workspaceId, ratios });

// 持久化工作区自定义排列顺序
export const reorderWorkspaces = (workspaceIds: string[]): Promise<WorkspaceConfig[]> =>
    invoke<WorkspaceConfig[]>('reorder_workspaces', { workspaceIds });

// 原子更新工作区所属分组并重排顺序（空分组名表示移至未分组）
export const moveWorkspaceToGroup = (
    workspaceId: string,
    group: string,
    workspaceIds: string[],
): Promise<WorkspaceConfig[]> =>
    invoke<WorkspaceConfig[]>('move_workspace_to_group', {
        workspaceId,
        group,
        workspaceIds,
    });

// 批量重命名工作区分组（目标名称为空时解散分组）
export const renameWorkspaceGroup = (
    oldGroup: string,
    newGroup: string,
): Promise<WorkspaceConfig[]> =>
    invoke<WorkspaceConfig[]>('rename_workspace_group', {
        oldGroup,
        newGroup,
    });

// 批量将多个工作区归入指定分组
export const assignWorkspaceGroup = (
    group: string,
    workspaceIds: string[],
): Promise<WorkspaceConfig[]> =>
    invoke<WorkspaceConfig[]>('assign_workspace_group', {
        group,
        workspaceIds,
    });

// 更新工作区最近使用时间
export const touchWorkspace = (workspaceId: string): Promise<WorkspaceConfig> =>
    invoke<WorkspaceConfig>('touch_workspace', { workspaceId });

// 打开远程 SSH PTY 终端会话
export const openTerminal = (params: OpenTerminalParams): Promise<string> =>
    invoke<string>('open_terminal', {
        hostAlias: params.hostAlias,
        cols: params.cols,
        rows: params.rows,
        startupDir: params.startupDir,
        startupCmd: params.startupCmd,
        passphrase: params.passphrase ?? null,
        onEvent: params.onEvent,
    });

// 向指定终端会话写入输入数据
export const writeTerminal = (sessionId: string, data: string): Promise<void> =>
    invoke<void>('write_terminal', { sessionId, data });

// 同步调整远程 PTY 行列尺寸
export const resizeTerminal = (sessionId: string, cols: number, rows: number): Promise<void> =>
    invoke<void>('resize_terminal', { sessionId, cols, rows });

// 关闭指定终端会话
export const closeTerminal = (sessionId: string): Promise<void> =>
    invoke<void>('close_terminal', { sessionId });

// 启动主机实时状态监控采集流
export const startMonitor = (params: StartMonitorParams): Promise<string> =>
    invoke<string>('start_monitor', {
        hostAlias: params.hostAlias,
        intervalMs: params.intervalMs,
        passphrase: params.passphrase ?? null,
        onEvent: params.onEvent,
    });

// 立即触发一次状态监控采样
export const refreshMonitor = (monitorId: string): Promise<void> =>
    invoke<void>('refresh_monitor', { monitorId });

// 暂停或恢复指定状态监控采集
export const setMonitorPaused = (monitorId: string, paused: boolean): Promise<void> =>
    invoke<void>('set_monitor_paused', { monitorId, paused });

// 停止并销毁指定状态监控会话
export const stopMonitor = (monitorId: string): Promise<void> =>
    invoke<void>('stop_monitor', { monitorId });

// 按需只读采集单个 Docker 容器配置详情与实时资源占用
export const inspectDockerContainer = (
    params: InspectDockerContainerParams,
): Promise<DockerContainerDetail> =>
    invoke<DockerContainerDetail>('inspect_docker_container', {
        hostAlias: params.hostAlias,
        containerId: params.containerId,
        passphrase: params.passphrase ?? null,
    });

// 清除后端缓存的指定主机私钥密码
export const clearHostPassphrase = (hostAlias: string): Promise<void> =>
    invoke<void>('clear_host_passphrase', { hostAlias });

// 注册窗口关闭与退出应用二次确认守卫通道
export const registerCloseGuard = (onEvent: Channel<CloseRequestEvent>): Promise<void> =>
    invoke<void>('register_close_guard', { onEvent });

// 用户确认后执行窗口关闭或退出应用
export const confirmCloseApp = (kind: CloseRequestKind): Promise<void> =>
    invoke<void>('confirm_close_app', { kind });
