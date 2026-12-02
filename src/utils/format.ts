import { ErrorCode, PanelConfig, PanelType } from '../types/ops';
import { MonitorRefreshOption, ParsedError } from '../types/ui';

const BYTES_PER_KIB = 1024;
const BYTES_PER_MIB = BYTES_PER_KIB * 1024;
const BYTES_PER_GIB = BYTES_PER_MIB * 1024;
const BYTES_PER_TIB = BYTES_PER_GIB * 1024;

const ERROR_CODE_LIST: readonly ErrorCode[] = [
    ErrorCode.PassphraseRequired,
    ErrorCode.AuthFailed,
    ErrorCode.ConnectFailed,
    ErrorCode.HostNotFound,
    ErrorCode.ChannelError,
];

// 将 Base64 字符串解码为原始字节数组，避免跨分片 UTF-8 乱码
export const decodeBase64ToBytes = (base64: string): Uint8Array => {
    const binary = window.atob(base64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
        bytes[i] = binary.charCodeAt(i);
    }
    return bytes;
};

// 将字节数格式化为 GiB 数值字符串
export const formatGiBValue = (bytes: number): string => {
    if (!Number.isFinite(bytes) || bytes <= 0) {
        return '0.0';
    }
    return (bytes / BYTES_PER_GIB).toFixed(1);
};

// 将字节数格式化为易读的存储容量
export const formatStorageBytes = (bytes: number): string => {
    if (!Number.isFinite(bytes) || bytes <= 0) {
        return '0 B';
    }
    if (bytes >= BYTES_PER_TIB) {
        return `${(bytes / BYTES_PER_TIB).toFixed(2)} TiB`;
    }
    if (bytes >= BYTES_PER_GIB) {
        return `${(bytes / BYTES_PER_GIB).toFixed(1)} GiB`;
    }
    if (bytes >= BYTES_PER_MIB) {
        return `${(bytes / BYTES_PER_MIB).toFixed(1)} MiB`;
    }
    if (bytes >= BYTES_PER_KIB) {
        return `${(bytes / BYTES_PER_KIB).toFixed(1)} KiB`;
    }
    return `${Math.round(bytes)} B`;
};

// 将字节每秒速率格式化为易读的网速字符串（B/s、KB/s、MB/s、GB/s）
export const formatBytesPerSec = (bytesPerSec: number): string => {
    if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) {
        return '0 B/s';
    }
    if (bytesPerSec >= BYTES_PER_GIB) {
        return `${(bytesPerSec / BYTES_PER_GIB).toFixed(2)} GB/s`;
    }
    if (bytesPerSec >= BYTES_PER_MIB) {
        return `${(bytesPerSec / BYTES_PER_MIB).toFixed(1)} MB/s`;
    }
    if (bytesPerSec >= BYTES_PER_KIB) {
        return `${(bytesPerSec / BYTES_PER_KIB).toFixed(1)} KB/s`;
    }
    return `${Math.round(bytesPerSec)} B/s`;
};

// 将时间戳格式化为 HH:MM:SS
export const formatClockTime = (timestampMs: number): string => {
    if (!Number.isFinite(timestampMs) || timestampMs <= 0) {
        return '--:--:--';
    }
    const date = new Date(timestampMs);
    const pad = (value: number): string => String(value).padStart(2, '0');
    return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
};

// 将 ISO 8601 时间字符串格式化为本地 YYYY-MM-DD HH:MM:SS
export const formatIsoDateTime = (raw: string): string => {
    const trimmed = raw.trim();
    if (!trimmed) {
        return '--';
    }
    const parsed = new Date(trimmed);
    if (Number.isNaN(parsed.getTime())) {
        return trimmed;
    }
    const pad = (value: number): string => String(value).padStart(2, '0');
    const year = parsed.getFullYear();
    const month = pad(parsed.getMonth() + 1);
    const day = pad(parsed.getDate());
    const hours = pad(parsed.getHours());
    const minutes = pad(parsed.getMinutes());
    const seconds = pad(parsed.getSeconds());
    return `${year}-${month}-${day} ${hours}:${minutes}:${seconds}`;
};

// 将最近使用时间格式化为中文相对时间
export const formatRelativeTime = (timestampMs: number): string => {
    if (!Number.isFinite(timestampMs) || timestampMs <= 0) {
        return '未使用';
    }
    const diffSec = Math.max(0, Math.floor((Date.now() - timestampMs) / 1000));
    if (diffSec < 60) {
        return '刚刚';
    }
    const diffMin = Math.floor(diffSec / 60);
    if (diffMin < 60) {
        return `${diffMin} 分钟前`;
    }
    const diffHour = Math.floor(diffMin / 60);
    if (diffHour < 24) {
        return `${diffHour} 小时前`;
    }
    const diffDay = Math.floor(diffHour / 24);
    return `${diffDay} 天前`;
};

// 将错误码字符串匹配为 ErrorCode 枚举
export const matchErrorCode = (rawCode: string | null | undefined): ErrorCode | null => {
    if (!rawCode) {
        return null;
    }
    const normalized = rawCode.trim().toUpperCase();
    const matched = ERROR_CODE_LIST.find((item) => item === normalized);
    return matched ?? null;
};

// 解析 Tauri IPC 或通道返回的异常对象
export const parseErrorPayload = (error: unknown): ParsedError => {
    if (typeof error === 'object' && error !== null) {
        const record = error as Record<string, unknown>;
        const codeField = typeof record.code === 'string' ? matchErrorCode(record.code) : null;
        const messageField = typeof record.message === 'string' ? record.message : null;
        if (codeField || messageField) {
            return {
                code: codeField,
                message: messageField ?? String(error),
            };
        }
    }

    const rawText = error instanceof Error ? error.message : String(error ?? '未知错误');
    const trimmed = rawText.trim();

    if (trimmed.startsWith('{') && trimmed.endsWith('}')) {
        try {
            const parsed = JSON.parse(trimmed) as Record<string, unknown>;
            const codeField = typeof parsed.code === 'string' ? matchErrorCode(parsed.code) : null;
            const messageField = typeof parsed.message === 'string' ? parsed.message : trimmed;
            return { code: codeField, message: messageField };
        } catch {
            // 非法 JSON 文本继续按前缀规则匹配
        }
    }

    for (const candidate of ERROR_CODE_LIST) {
        if (trimmed.includes(candidate)) {
            const cleaned = trimmed
                .replace(new RegExp(`^${candidate}\\s*[:：-]?\\s*`, 'i'), '')
                .trim();
            return {
                code: candidate,
                message: cleaned || trimmed,
            };
        }
    }

    return {
        code: null,
        message: trimmed || '操作失败，请稍后重试',
    };
};

// 将任意数值数组归一化为总和恰好为 100 的百分比数组
export const normalizeRatioValues = (rawRatios: number[]): number[] => {
    if (rawRatios.length === 0) {
        return [];
    }
    const sanitized = rawRatios.map((value) => (Number.isFinite(value) && value > 0 ? value : 1));
    const total = sanitized.reduce((acc, value) => acc + value, 0);
    if (total <= 0) {
        const even = Math.floor((100 / sanitized.length) * 100) / 100;
        const result = sanitized.map(() => even);
        const remainder = Number((100 - even * sanitized.length).toFixed(2));
        result[result.length - 1] = Number((result[result.length - 1] + remainder).toFixed(2));
        return result;
    }

    const scaled = sanitized.map((value) => Number(((value / total) * 100).toFixed(2)));
    const scaledSum = scaled.reduce((acc, value) => acc + value, 0);
    const diff = Number((100 - scaledSum).toFixed(2));
    if (diff !== 0) {
        scaled[scaled.length - 1] = Number((scaled[scaled.length - 1] + diff).toFixed(2));
    }
    return scaled;
};

// 归一化面板列表宽度比例，使总和为 100
export const normalizePanelsRatios = (panels: PanelConfig[]): PanelConfig[] => {
    const normalized = normalizeRatioValues(panels.map((panel) => panel.ratio));
    return panels.map((panel, index) => ({
        ...panel,
        ratio: normalized[index] ?? 100,
    }));
};

// 生成唯一标识符
export const createUniqueId = (prefix: string): string => {
    if (typeof crypto !== 'undefined' && Boolean(crypto.randomUUID)) {
        return `${prefix}-${crypto.randomUUID()}`;
    }
    const randomPart = Math.random().toString(36).slice(2, 10);
    return `${prefix}-${Date.now()}-${randomPart}`;
};

// 创建默认的 3 栏工作区面板模板（前端 + 后端 + 状态）
export const createThreePaneTemplate = (): PanelConfig[] => [
    {
        id: createUniqueId('pane'),
        type: PanelType.Terminal,
        title: '前端',
        ratio: 35,
        startupDir: '',
        startupCmd: '',
        refreshIntervalMs: MonitorRefreshOption.Standard,
    },
    {
        id: createUniqueId('pane'),
        type: PanelType.Terminal,
        title: '后端',
        ratio: 35,
        startupDir: '',
        startupCmd: '',
        refreshIntervalMs: MonitorRefreshOption.Standard,
    },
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

// 将刷新间隔毫秒规范为受支持的 MonitorRefreshOption 枚举
export const normalizeRefreshOption = (intervalMs: number): MonitorRefreshOption => {
    if (intervalMs === MonitorRefreshOption.Fast) {
        return MonitorRefreshOption.Fast;
    }
    if (intervalMs === MonitorRefreshOption.Relaxed) {
        return MonitorRefreshOption.Relaxed;
    }
    return MonitorRefreshOption.Standard;
};
