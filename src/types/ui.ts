import { ErrorCode } from './ops';

// 监控刷新间隔选项（毫秒）
export enum MonitorRefreshOption {
    Fast = 1000,
    Standard = 2000,
    Relaxed = 5000,
}

// 终端后端推送事件类型
export enum TerminalEventType {
    Connected = 'connected',
    Output = 'output',
    Closed = 'closed',
    Error = 'error',
}

// 监控后端推送事件类型
export enum MonitorEventType {
    Connected = 'connected',
    Snapshot = 'snapshot',
    Error = 'error',
    Stopped = 'stopped',
}

// 工作区弹窗模式
export enum WorkspaceModalMode {
    Create = 'create',
    Edit = 'edit',
}

// 系统外观主题枚举
export enum AppTheme {
    Light = 'light',
    Dark = 'dark',
}

// 轻量全局提示语气枚举
export enum ToastTone {
    Success = 'success',
    Info = 'info',
}

// 轻量全局提示数据结构
export interface ToastNotice {
    tone: ToastTone;
    message: string;
}

// 折线图数据点结构
export interface SparklinePoint {
    timestampMs: number;
    value: number;
}

// 服务器综合吃力程度档位枚举
export enum ServerPressureLevel {
    Idle = 'idle',
    Normal = 'normal',
    Busy = 'busy',
    Strained = 'strained',
    Overloaded = 'overloaded',
}

// 压力评估单维度归因项
export interface ServerPressureFactor {
    key: string;
    label: string;
    valueText: string;
    shortReason: string;
    score: number;
    level: ServerPressureLevel;
}

// 服务器综合吃力程度评估结果
export interface ServerPressureSummary {
    level: ServerPressureLevel;
    label: string;
    score: number;
    bottleneckReason: string | null;
    cpuCores: number;
    load1mRatio: number;
    hasPsi: boolean;
    factors: ServerPressureFactor[];
}

// 统一解析后的 IPC 错误结构
export interface ParsedError {
    code: ErrorCode | null;
    message: string;
}
