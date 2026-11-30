export enum PanelType {
    Terminal = 'terminal',
    Monitor = 'monitor',
}

export enum ConnectionStatus {
    Idle = 'idle',
    Connecting = 'connecting',
    Connected = 'connected',
    Disconnected = 'disconnected',
    Error = 'error',
    PassphraseRequired = 'passphrase_required',
}

export enum ErrorCode {
    PassphraseRequired = 'PASSPHRASE_REQUIRED',
    AuthFailed = 'AUTH_FAILED',
    ConnectFailed = 'CONNECT_FAILED',
    HostNotFound = 'HOST_NOT_FOUND',
    ChannelError = 'CHANNEL_ERROR',
}

export enum CloseRequestKind {
    Window = 'window',
    Quit = 'quit',
}

export interface CloseRequestEvent {
    kind: CloseRequestKind;
}

export interface SshHostConfig {
    alias: string;
    hostname: string;
    user: string;
    port: number;
    identityFile: string | null;
    identitiesOnly: boolean;
}

export interface PanelConfig {
    id: string;
    type: PanelType;
    title: string;
    ratio: number;
    startupDir: string;
    startupCmd: string;
    refreshIntervalMs: number;
}

export interface WorkspaceConfig {
    id: string;
    name: string;
    hostAlias: string;
    lastUsedAt: number;
    panels: PanelConfig[];
}

export interface DiskMetric {
    mountPoint: string;
    filesystem: string;
    usedBytes: number;
    totalBytes: number;
    usagePercent: number;
}

export enum DockerContainerState {
    Running = 'running',
    Restarting = 'restarting',
    Paused = 'paused',
    Created = 'created',
    Exited = 'exited',
    Dead = 'dead',
    Removing = 'removing',
    Unknown = 'unknown',
}

export enum DockerAvailability {
    Available = 'available',
    NotInstalled = 'notInstalled',
    PermissionDenied = 'permissionDenied',
    DaemonUnavailable = 'daemonUnavailable',
    Error = 'error',
}

export interface DockerContainerMetric {
    id: string;
    name: string;
    image: string;
    state: DockerContainerState;
    status: string;
    ports: string;
}

export interface DockerOverview {
    availability: DockerAvailability;
    message: string;
    runningCount: number;
    totalCount: number;
    containers: DockerContainerMetric[];
}

export interface MonitorSnapshot {
    timestampMs: number;
    cpuUsagePercent: number;
    load1m: number;
    load5m: number;
    load15m: number;
    memUsedBytes: number;
    memTotalBytes: number;
    memUsagePercent: number;
    docker: DockerOverview;
    disks: DiskMetric[];
}

export type TerminalEvent =
    | { event: 'connected'; data: { sessionId: string } }
    | { event: 'output'; data: { dataBase64: string } }
    | { event: 'closed'; data: { reason: string } }
    | { event: 'error'; data: { code: string; message: string } };

export type MonitorEvent =
    | { event: 'connected'; data: { monitorId: string } }
    | { event: 'snapshot'; data: MonitorSnapshot }
    | { event: 'error'; data: { code: string; message: string } }
    | { event: 'stopped'; data: { reason: string } };
