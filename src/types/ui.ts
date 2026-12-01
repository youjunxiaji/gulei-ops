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

// 统一解析后的 IPC 错误结构
export interface ParsedError {
    code: ErrorCode | null;
    message: string;
}
