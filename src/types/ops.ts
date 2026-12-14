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
    group: string;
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

export interface DockerPortBinding {
    containerPort: string;
    hostIp: string;
    hostPort: string;
}

export interface DockerMountInfo {
    mountType: string;
    source: string;
    destination: string;
    mode: string;
    rw: boolean;
}

export interface DockerNetworkInfo {
    name: string;
    ipAddress: string;
    gateway: string;
    macAddress: string;
    aliases: string[];
}

export interface DockerHealthInfo {
    status: string;
    failingStreak: number;
    lastOutput: string;
    lastExitCode: number | null;
    lastCheckedAt: string;
}

export interface DockerContainerStats {
    cpuPercent: number;
    cpuPercentText: string;
    memUsage: string;
    memPercent: number;
    memPercentText: string;
    netIo: string;
    blockIo: string;
    pids: string;
}

export interface DockerContainerDetail {
    id: string;
    shortId: string;
    name: string;
    image: string;
    state: DockerContainerState;
    statusText: string;
    running: boolean;
    oomKilled: boolean;
    exitCode: number;
    pid: number;
    restartCount: number;
    restartPolicy: string;
    platform: string;
    createdAt: string;
    startedAt: string;
    finishedAt: string;
    workingDir: string;
    command: string;
    networkMode: string;
    composeProject: string;
    composeService: string;
    health: DockerHealthInfo | null;
    ports: DockerPortBinding[];
    mounts: DockerMountInfo[];
    networks: DockerNetworkInfo[];
    stats: DockerContainerStats | null;
    fetchedAtMs: number;
}

export interface DockerOverview {
    availability: DockerAvailability;
    message: string;
    runningCount: number;
    totalCount: number;
    containers: DockerContainerMetric[];
}

export interface PressureMetrics {
    cpuSomeAvg10: number | null;
    memSomeAvg10: number | null;
    ioSomeAvg10: number | null;
}

export interface GpuProcessMetric {
    pid: number;
    processName: string;
    user: string;
    command: string;
    usedMemBytes: number | null;
}

export interface GpuDeviceMetric {
    index: number;
    uuid: string;
    name: string;
    utilizationPercent: number | null;
    memUtilizationPercent: number | null;
    memUsedBytes: number | null;
    memTotalBytes: number | null;
    memUsagePercent: number | null;
    temperatureC: number | null;
    powerDrawWatts: number | null;
    powerLimitWatts: number | null;
    fanSpeedPercent: number | null;
    pstate: string;
    processes: GpuProcessMetric[];
}

export interface GpuOverview {
    driverVersion: string;
    gpus: GpuDeviceMetric[];
}

export interface MonitorSnapshot {
    timestampMs: number;
    cpuUsagePercent: number;
    cpuCores: number;
    load1m: number;
    load5m: number;
    load15m: number;
    memUsedBytes: number;
    memTotalBytes: number;
    memUsagePercent: number;
    netRxBytesPerSec: number;
    netTxBytesPerSec: number;
    netErrorPerSec: number;
    pressure: PressureMetrics;
    gpu: GpuOverview | null;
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
