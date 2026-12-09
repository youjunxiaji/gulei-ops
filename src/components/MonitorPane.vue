<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Channel } from '@tauri-apps/api/core';
import { NEllipsis, NTag, NTooltip, type PopoverProps } from 'naive-ui';
import {
    Activity,
    AlertCircle,
    ArrowDown,
    ArrowUp,
    ArrowUpDown,
    ChevronRight,
    Container,
    Cpu,
    Gauge,
    HardDrive,
    KeyRound,
    Maximize2,
    MemoryStick,
    Minimize2,
    Pause,
    Play,
    RefreshCw,
    RotateCw,
    WifiOff,
} from '@lucide/vue';
import {
    refreshMonitor,
    setMonitorPaused,
    startMonitor,
    stopMonitor,
} from '../services/tauriApi';
import { windowStateStore } from '../stores/windowStateStore';
import { workspaceStore } from '../stores/workspaceStore';
import {
    ConnectionStatus,
    DiskMetric,
    DockerAvailability,
    DockerContainerMetric,
    DockerContainerState,
    DockerOverview,
    ErrorCode,
    GpuOverview,
    MonitorEvent,
    MonitorSnapshot,
    PanelConfig,
    SshHostConfig,
} from '../types/ops';
import {
    MonitorEventType,
    MonitorRefreshOption,
    ServerPressureLevel,
    ServerPressureSummary,
    SparklinePoint,
} from '../types/ui';
import {
    formatBytesPerSec,
    formatClockTime,
    formatGiBValue,
    formatStorageBytes,
    matchErrorCode,
    parseErrorPayload,
} from '../utils/format';
import {
    evaluateServerPressure,
    getLoadRatioToneClass,
} from '../utils/serverPressure';
import DockerDetailDrawer from './DockerDetailDrawer.vue';
import GpuMonitorCard from './GpuMonitorCard.vue';
import SparklineChart from './SparklineChart.vue';

interface Props {
    panel: PanelConfig;
    panelIndex: number;
    hostAlias: string;
    hostInfo: SshHostConfig | null;
    isFocused: boolean;
    isMaximized: boolean;
    isWorkspaceVisible: boolean;
    reconnectToken: number;
}

const props = defineProps<Props>();

const emit = defineEmits<{
    focus: [];
    'toggle-maximize': [];
}>();

const MAX_HISTORY_POINTS = 48;
const DANGER_THRESHOLD = 85;
const WARN_THRESHOLD = 70;
const ELLIPSIS_TOOLTIP_OPTS: PopoverProps = {
    contentStyle: {
        maxWidth: '420px',
        wordBreak: 'break-all',
    },
};

const passphraseInputRef = ref<HTMLInputElement | null>(null);

const status = ref<ConnectionStatus>(ConnectionStatus.Idle);
const statusMessage = ref<string>('');
const paused = ref<boolean>(false);
const refreshing = ref<boolean>(false);
const lastUpdatedMs = ref<number>(0);
const resumedAtMs = ref<number>(0);
const nowMs = ref<number>(Date.now());
const latestSnapshot = ref<MonitorSnapshot | null>(null);

const cpuHistory = ref<SparklinePoint[]>([]);
const memHistory = ref<SparklinePoint[]>([]);
const netRxHistory = ref<SparklinePoint[]>([]);
const netTxHistory = ref<SparklinePoint[]>([]);
const selectedDockerContainer = ref<DockerContainerMetric | null>(null);

const passphraseValue = ref<string>('');
const passphraseError = ref<string>('');
const submittingPassphrase = ref<boolean>(false);

let activeMonitorId: string | null = null;
let connectSequence = 0;
let pauseSyncSequence = 0;
let backendPaused = false;
let staleTimer: ReturnType<typeof setInterval> | null = null;
let isUnmounted = false;
let suppressNextPassphraseWatch = false;

const effectiveIntervalMs = computed<number>(
    () => props.panel.refreshIntervalMs || MonitorRefreshOption.Standard,
);

const isMonitorVisible = computed<boolean>(
    () => props.isWorkspaceVisible && windowStateStore.isActive.value,
);

const shouldPauseBackend = computed<boolean>(() => paused.value || !isMonitorVisible.value);

const shouldRunStaleTimer = computed<boolean>(
    () =>
        isMonitorVisible.value &&
        status.value === ConnectionStatus.Connected &&
        !paused.value,
);

const hostEndpoint = computed<string>(() => {
    if (!props.hostInfo) {
        return props.hostAlias;
    }
    return `${props.hostInfo.user}@${props.hostInfo.hostname}:${props.hostInfo.port}`;
});

const isStale = computed<boolean>(() => {
    if (status.value !== ConnectionStatus.Connected || paused.value || lastUpdatedMs.value <= 0) {
        return false;
    }
    const staleThreshold = Math.max(effectiveIntervalMs.value * 3, 10000);
    const referenceMs = Math.max(lastUpdatedMs.value, resumedAtMs.value);
    return nowMs.value - referenceMs > staleThreshold;
});

const statusPill = computed<{ label: string; toneClass: string }>(() => {
    if (status.value === ConnectionStatus.Connecting) {
        return { label: '连接中', toneClass: 'is-warn' };
    }
    if (status.value === ConnectionStatus.PassphraseRequired) {
        return { label: '需密码', toneClass: 'is-warn' };
    }
    if (status.value === ConnectionStatus.Error) {
        return { label: '异常', toneClass: 'is-danger' };
    }
    if (status.value === ConnectionStatus.Disconnected || status.value === ConnectionStatus.Idle) {
        return { label: '已停止', toneClass: 'is-muted' };
    }
    if (paused.value) {
        return { label: '已暂停', toneClass: 'is-muted' };
    }
    if (isStale.value) {
        return { label: '数据陈旧', toneClass: 'is-warn' };
    }
    return { label: '实时', toneClass: 'is-online' };
});

const dockerOverview = computed<DockerOverview | null>(() => latestSnapshot.value?.docker ?? null);

const gpuOverview = computed<GpuOverview | null>(() => latestSnapshot.value?.gpu ?? null);

const hasGpu = computed<boolean>(() => Boolean(gpuOverview.value && gpuOverview.value.gpus.length > 0));

const dockerContainers = computed<DockerContainerMetric[]>(
    () => dockerOverview.value?.containers ?? [],
);

const activeDockerContainer = computed<DockerContainerMetric | null>(() => {
    const selected = selectedDockerContainer.value;
    if (!selected) {
        return null;
    }
    const matched = dockerContainers.value.find(
        (item) => (selected.id && item.id === selected.id) || item.name === selected.name,
    );
    return matched ?? selected;
});

const handleOpenDockerDetail = (container: DockerContainerMetric): void => {
    selectedDockerContainer.value = container;
};

const handleCloseDockerDetail = (): void => {
    selectedDockerContainer.value = null;
};

const dockerSummaryText = computed<string>(() => {
    const overview = dockerOverview.value;
    if (!overview) {
        return '--';
    }
    switch (overview.availability) {
        case DockerAvailability.Available:
            if (overview.totalCount === 0) {
                return '0 个容器';
            }
            return `${overview.runningCount} / ${overview.totalCount} 运行中`;
        case DockerAvailability.NotInstalled:
            return '未安装';
        case DockerAvailability.PermissionDenied:
            return '无权限';
        case DockerAvailability.DaemonUnavailable:
            return '未运行';
        case DockerAvailability.Error:
            return '异常';
        default:
            return '--';
    }
});

const isDockerNoticeWarn = computed<boolean>(() => {
    const availability = dockerOverview.value?.availability;
    return (
        availability === DockerAvailability.PermissionDenied ||
        availability === DockerAvailability.Error
    );
});

const disks = computed<DiskMetric[]>(() => latestSnapshot.value?.disks ?? []);

const cpuUsage = computed<number>(() => latestSnapshot.value?.cpuUsagePercent ?? 0);
const cpuCores = computed<number>(() => Math.max(1, latestSnapshot.value?.cpuCores ?? 1));
const memUsage = computed<number>(() => latestSnapshot.value?.memUsagePercent ?? 0);
const netRxRate = computed<number>(() => latestSnapshot.value?.netRxBytesPerSec ?? 0);
const netTxRate = computed<number>(() => latestSnapshot.value?.netTxBytesPerSec ?? 0);
const netTotalRate = computed<number>(() => netRxRate.value + netTxRate.value);

const serverPressure = computed<ServerPressureSummary | null>(() =>
    latestSnapshot.value ? evaluateServerPressure(latestSnapshot.value) : null,
);

type PressureTagType = 'success' | 'warning' | 'error';
type LoadTrendTagType = 'success' | 'info' | 'warning' | 'error';

const getPressureToneClass = (level: ServerPressureLevel): string => {
    switch (level) {
        case ServerPressureLevel.Overloaded:
        case ServerPressureLevel.Strained:
            return 'is-danger';
        case ServerPressureLevel.Busy:
            return 'is-warn';
        case ServerPressureLevel.Idle:
        case ServerPressureLevel.Normal:
        default:
            return 'is-online';
    }
};

const getPressureTagType = (level: ServerPressureLevel): PressureTagType => {
    switch (level) {
        case ServerPressureLevel.Overloaded:
        case ServerPressureLevel.Strained:
            return 'error';
        case ServerPressureLevel.Busy:
            return 'warning';
        case ServerPressureLevel.Idle:
        case ServerPressureLevel.Normal:
        default:
            return 'success';
    }
};

const formatLoadPercent = (loadValue: number): number =>
    Math.round((loadValue / cpuCores.value) * 100);

const loadTrendBadge = computed<{ label: string; tagType: LoadTrendTagType }>(() => {
    const snap = latestSnapshot.value;
    if (!snap) {
        return { label: '等待采样', tagType: 'info' };
    }
    const cores = cpuCores.value;
    const trendDelta = Math.max(0.25, cores * 0.12);
    const rising = snap.load1m - snap.load15m >= trendDelta && snap.load1m >= snap.load5m;
    const falling = snap.load15m - snap.load1m >= trendDelta && snap.load1m <= snap.load5m;

    if (snap.load1m >= cores && rising) {
        return { label: '过载上升', tagType: 'error' };
    }
    if (snap.load1m >= cores) {
        return { label: '排队拥堵', tagType: 'error' };
    }
    if (rising) {
        return { label: '负载上升', tagType: 'warning' };
    }
    if (falling) {
        return { label: '正在回落', tagType: 'info' };
    }
    return { label: '平稳', tagType: 'success' };
});

const getUsageToneClass = (percent: number): string => {
    if (percent >= DANGER_THRESHOLD) {
        return 'is-danger';
    }
    if (percent >= WARN_THRESHOLD) {
        return 'is-warn';
    }
    return '';
};

const pushPoint = (list: SparklinePoint[], point: SparklinePoint): SparklinePoint[] => {
    const next = [...list, point];
    if (next.length > MAX_HISTORY_POINTS) {
        return next.slice(next.length - MAX_HISTORY_POINTS);
    }
    return next;
};

const ingestSnapshot = (snapshot: MonitorSnapshot): void => {
    latestSnapshot.value = snapshot;
    lastUpdatedMs.value = snapshot.timestampMs || Date.now();
    nowMs.value = Date.now();
    refreshing.value = false;

    const ts = lastUpdatedMs.value;
    cpuHistory.value = pushPoint(cpuHistory.value, {
        timestampMs: ts,
        value: snapshot.cpuUsagePercent,
    });
    memHistory.value = pushPoint(memHistory.value, {
        timestampMs: ts,
        value: snapshot.memUsagePercent,
    });
    netRxHistory.value = pushPoint(netRxHistory.value, {
        timestampMs: ts,
        value: snapshot.netRxBytesPerSec,
    });
    netTxHistory.value = pushPoint(netTxHistory.value, {
        timestampMs: ts,
        value: snapshot.netTxBytesPerSec,
    });
};

const stopStaleTimer = (): void => {
    if (staleTimer) {
        clearInterval(staleTimer);
        staleTimer = null;
    }
};

const syncStaleTimer = (): void => {
    if (!shouldRunStaleTimer.value) {
        stopStaleTimer();
        return;
    }
    nowMs.value = Date.now();
    if (!staleTimer) {
        staleTimer = setInterval(() => {
            nowMs.value = Date.now();
        }, 1000);
    }
};

const syncBackendPauseState = async (options?: {
    revertUserPausedOnError?: boolean;
    previousUserPaused?: boolean;
    triggerRefreshIfAlreadyActive?: boolean;
}): Promise<void> => {
    const targetId = activeMonitorId;
    const targetPaused = shouldPauseBackend.value;
    if (!targetId) {
        backendPaused = false;
        return;
    }

    if (targetPaused === backendPaused) {
        if (
            !targetPaused &&
            options?.triggerRefreshIfAlreadyActive &&
            lastUpdatedMs.value > 0 &&
            Date.now() - lastUpdatedMs.value >= effectiveIntervalMs.value
        ) {
            try {
                await refreshMonitor(targetId);
            } catch {
                // 忽略恢复可见时的兜底刷新异常，等待周期轮询继续
            }
        }
        return;
    }

    const seq = ++pauseSyncSequence;
    const previousBackendPaused = backendPaused;
    backendPaused = targetPaused;
    if (!targetPaused) {
        resumedAtMs.value = Date.now();
        nowMs.value = resumedAtMs.value;
    }

    try {
        // 后端解除暂停时会自动立即采集一帧，无需再额外发送 refresh_monitor
        await setMonitorPaused(targetId, targetPaused);
    } catch (error) {
        if (seq === pauseSyncSequence && activeMonitorId === targetId) {
            backendPaused = previousBackendPaused;
        }
        if (options?.revertUserPausedOnError && options.previousUserPaused !== undefined) {
            paused.value = options.previousUserPaused;
            const parsed = parseErrorPayload(error);
            statusMessage.value = parsed.message;
        }
    }
};

const stopActiveMonitor = async (): Promise<void> => {
    const targetId = activeMonitorId;
    activeMonitorId = null;
    backendPaused = false;
    pauseSyncSequence += 1;
    if (!targetId) {
        return;
    }
    try {
        await stopMonitor(targetId);
    } catch {
        // 忽略后端监控任务已结束时的重复停止异常
    }
};

const handlePassphraseRejection = async (
    reason: string,
    usedPassphrase: boolean,
): Promise<void> => {
    status.value = ConnectionStatus.PassphraseRequired;
    statusMessage.value = '';
    if (usedPassphrase) {
        passphraseError.value = reason || '密钥密码不正确，请重新输入';
        await workspaceStore.clearPassphraseForHost(props.hostAlias);
    } else {
        passphraseError.value = '';
    }
    await nextTick();
    if (props.isFocused) {
        passphraseInputRef.value?.focus();
    }
};

const connect = async (explicitPassphrase?: string): Promise<void> => {
    if (isUnmounted) {
        return;
    }
    const attemptId = ++connectSequence;
    await stopActiveMonitor();
    if (isUnmounted || attemptId !== connectSequence) {
        return;
    }

    status.value = ConnectionStatus.Connecting;
    statusMessage.value = '';
    passphraseError.value = '';
    paused.value = false;
    resumedAtMs.value = Date.now();

    const cachedPassphrase = workspaceStore.getHostPassphrase(props.hostAlias);
    const passphraseToUse = explicitPassphrase !== undefined ? explicitPassphrase : cachedPassphrase;
    const usedPassphrase = passphraseToUse !== null && passphraseToUse.length > 0;

    let channelHandledError = false;
    const channel = new Channel<MonitorEvent>();
    channel.onmessage = (event: MonitorEvent) => {
        if (isUnmounted || attemptId !== connectSequence) {
            return;
        }
        switch (event.event) {
            case MonitorEventType.Connected:
                activeMonitorId = event.data.monitorId;
                backendPaused = false;
                status.value = ConnectionStatus.Connected;
                statusMessage.value = '';
                passphraseError.value = '';
                void syncBackendPauseState();
                break;
            case MonitorEventType.Snapshot:
                if (status.value !== ConnectionStatus.Connected) {
                    status.value = ConnectionStatus.Connected;
                }
                statusMessage.value = '';
                ingestSnapshot(event.data);
                break;
            case MonitorEventType.Error: {
                channelHandledError = true;
                refreshing.value = false;
                const matchedCode = matchErrorCode(event.data.code);
                if (matchedCode === ErrorCode.PassphraseRequired) {
                    activeMonitorId = null;
                    backendPaused = false;
                    void handlePassphraseRejection(event.data.message, usedPassphrase);
                } else {
                    status.value = ConnectionStatus.Error;
                    statusMessage.value = event.data.message || '状态采集发生异常';
                }
                break;
            }
            case MonitorEventType.Stopped:
                activeMonitorId = null;
                backendPaused = false;
                refreshing.value = false;
                status.value = ConnectionStatus.Disconnected;
                statusMessage.value = event.data.reason || '监控采集已停止';
                break;
            default:
                break;
        }
    };

    try {
        const returnedId = await startMonitor({
            hostAlias: props.hostAlias,
            intervalMs: effectiveIntervalMs.value,
            passphrase: passphraseToUse,
            onEvent: channel,
        });
        if (isUnmounted || attemptId !== connectSequence) {
            if (returnedId) {
                void stopMonitor(returnedId).catch(() => {});
            }
            return;
        }
        if (!activeMonitorId && returnedId) {
            activeMonitorId = returnedId;
            backendPaused = false;
            void syncBackendPauseState();
        }
        if (status.value === ConnectionStatus.Connecting && activeMonitorId) {
            status.value = ConnectionStatus.Connected;
        }
    } catch (error) {
        if (isUnmounted || attemptId !== connectSequence || channelHandledError) {
            return;
        }
        const parsed = parseErrorPayload(error);
        if (parsed.code === ErrorCode.PassphraseRequired) {
            await handlePassphraseRejection(parsed.message, usedPassphrase);
        } else {
            status.value = ConnectionStatus.Error;
            statusMessage.value = parsed.message || '无法启动主机状态监控';
        }
    } finally {
        submittingPassphrase.value = false;
    }
};

const handleSubmitPassphrase = async (): Promise<void> => {
    const value = passphraseValue.value;
    if (!value || submittingPassphrase.value) {
        return;
    }
    submittingPassphrase.value = true;
    suppressNextPassphraseWatch = true;
    workspaceStore.setHostPassphrase(props.hostAlias, value);
    passphraseValue.value = '';
    await connect(value);
};

const handleTogglePause = async (): Promise<void> => {
    if (!activeMonitorId) {
        return;
    }
    const previousUserPaused = paused.value;
    paused.value = !previousUserPaused;
    await syncBackendPauseState({
        revertUserPausedOnError: true,
        previousUserPaused,
    });
};

const handleManualRefresh = async (): Promise<void> => {
    if (!activeMonitorId) {
        void connect();
        return;
    }
    refreshing.value = true;
    try {
        await refreshMonitor(activeMonitorId);
    } catch (error) {
        refreshing.value = false;
        const parsed = parseErrorPayload(error);
        statusMessage.value = parsed.message;
    }
};

const handleReconnect = (): void => {
    void connect();
};

const handleToggleMaximize = (): void => {
    emit('toggle-maximize');
};

const handlePanePointerDown = (): void => {
    emit('focus');
};

const getDockerBadge = (
    container: DockerContainerMetric,
): { label: string; toneClass: string } => {
    const lowerStatus = container.status.toLowerCase();
    switch (container.state) {
        case DockerContainerState.Running:
            if (lowerStatus.includes('(unhealthy)')) {
                return { label: '不健康', toneClass: 'is-danger' };
            }
            if (lowerStatus.includes('(health: starting)')) {
                return { label: '启动中', toneClass: 'is-warn' };
            }
            return { label: '运行中', toneClass: 'is-online' };
        case DockerContainerState.Restarting:
            return { label: '重启中', toneClass: 'is-warn' };
        case DockerContainerState.Paused:
            return { label: '已暂停', toneClass: 'is-warn' };
        case DockerContainerState.Created:
            return { label: '已创建', toneClass: '' };
        case DockerContainerState.Removing:
            return { label: '移除中', toneClass: 'is-warn' };
        case DockerContainerState.Dead:
            return { label: '已失效', toneClass: 'is-danger' };
        case DockerContainerState.Exited: {
            const exitMatch = /\bexited\s*\((\d+)\)/i.exec(container.status);
            if (exitMatch && exitMatch[1] !== '0') {
                return { label: '异常退出', toneClass: 'is-danger' };
            }
            return { label: '已停止', toneClass: '' };
        }
        case DockerContainerState.Unknown:
        default:
            return { label: '未知', toneClass: '' };
    }
};

watch(
    () => workspaceStore.getPassphraseVersion(props.hostAlias),
    () => {
        if (suppressNextPassphraseWatch) {
            suppressNextPassphraseWatch = false;
            return;
        }
        if (
            status.value === ConnectionStatus.PassphraseRequired &&
            workspaceStore.getHostPassphrase(props.hostAlias)
        ) {
            void connect();
        }
    },
);

watch(
    () => props.reconnectToken,
    (nextToken: number, prevToken: number) => {
        if (nextToken > 0 && nextToken !== prevToken) {
            void connect();
        }
    },
);

watch(
    () => [props.hostAlias, effectiveIntervalMs.value] as const,
    ([nextHost, nextInterval], [prevHost, prevInterval]) => {
        if (nextHost !== prevHost) {
            cpuHistory.value = [];
            memHistory.value = [];
            netRxHistory.value = [];
            netTxHistory.value = [];
            latestSnapshot.value = null;
            selectedDockerContainer.value = null;
            void connect();
        } else if (nextInterval !== prevInterval) {
            void connect();
        }
    },
);

watch(shouldRunStaleTimer, () => {
    syncStaleTimer();
});

watch(isMonitorVisible, (visible: boolean) => {
    if (visible && !paused.value) {
        resumedAtMs.value = Date.now();
        nowMs.value = resumedAtMs.value;
    }
    void syncBackendPauseState({ triggerRefreshIfAlreadyActive: visible });
});

onMounted(() => {
    syncStaleTimer();
    void connect();
});

onBeforeUnmount(() => {
    isUnmounted = true;
    connectSequence += 1;
    stopStaleTimer();
    void stopActiveMonitor();
});
</script>

<template>
    <section
        class="monitor-pane"
        :class="{ 'is-focused': isFocused }"
        :aria-label="`状态监控面板 ${panel.title}`"
        @mousedown="handlePanePointerDown"
    >
        <header class="pane-header">
            <div class="pane-header__left">
                <span class="pane-header__index mono tabular-nums">{{ panelIndex }}</span>
                <Activity class="pane-header__icon" :size="13" :stroke-width="2" />
                <span class="pane-header__title" :title="`${hostAlias} · ${panel.title}`">
                    {{ hostAlias }} · {{ panel.title }}
                </span>
            </div>

            <div class="pane-header__actions">
                <button
                    type="button"
                    class="ops-icon-btn pane-header__btn"
                    :disabled="status !== ConnectionStatus.Connected"
                    :aria-label="paused ? '恢复采集' : '暂停采集'"
                    :title="paused ? '恢复监控采样' : '暂停监控采样'"
                    @click.stop="handleTogglePause"
                >
                    <Play v-if="paused" :size="13" :stroke-width="1.9" />
                    <Pause v-else :size="13" :stroke-width="1.9" />
                </button>
                <button
                    type="button"
                    class="ops-icon-btn pane-header__btn"
                    aria-label="手动刷新状态"
                    title="立即刷新"
                    @click.stop="handleManualRefresh"
                >
                    <RefreshCw
                        :size="13"
                        :stroke-width="1.9"
                        :class="{ 'ops-spin': refreshing || status === ConnectionStatus.Connecting }"
                    />
                </button>
                <button
                    type="button"
                    class="ops-icon-btn pane-header__btn"
                    :aria-label="isMaximized ? '还原面板' : '最大化面板'"
                    :title="isMaximized ? '还原分屏' : '最大化面板'"
                    @click.stop="handleToggleMaximize"
                >
                    <Minimize2 v-if="isMaximized" :size="13" :stroke-width="1.9" />
                    <Maximize2 v-else :size="13" :stroke-width="1.9" />
                </button>
            </div>
        </header>

        <!-- 主机连接信息与实时采样状态副栏 -->
        <div class="monitor-meta">
            <span class="monitor-meta__endpoint mono" :title="hostEndpoint">
                {{ hostEndpoint }}
            </span>
            <div class="monitor-meta__right">
                <span class="monitor-pill" :class="statusPill.toneClass">
                    <span
                        class="monitor-pill__dot"
                        :class="{ 'ops-pulse': status === ConnectionStatus.Connecting }"
                    />
                    <span>{{ statusPill.label }}</span>
                </span>
                <span class="monitor-meta__clock mono tabular-nums" title="最近采样时间">
                    {{ formatClockTime(lastUpdatedMs) }}
                </span>
            </div>
        </div>

        <div class="monitor-pane__body">
            <!-- 顶部综合压力摘要条 + 核心实时监控卡片（存在 GPU 时自动显示 GPU 板块） -->
            <div class="monitor-cards">
                <NTooltip
                    v-if="serverPressure"
                    placement="bottom"
                    :delay="180"
                    :style="{ maxWidth: '300px' }"
                >
                    <template #trigger>
                        <div
                            class="monitor-pressure"
                            :class="getPressureToneClass(serverPressure.level)"
                            tabindex="0"
                            role="status"
                            :aria-label="`服务器状态：${serverPressure.label}${serverPressure.bottleneckReason ? `，瓶颈 ${serverPressure.bottleneckReason}` : ''}`"
                        >
                            <div class="monitor-pressure__left">
                                <Gauge class="monitor-pressure__icon" :size="13" :stroke-width="2" />
                                <span class="monitor-pressure__level">{{ serverPressure.label }}</span>
                                <span
                                    v-if="serverPressure.bottleneckReason"
                                    class="monitor-pressure__reason mono tabular-nums"
                                >
                                    · {{ serverPressure.bottleneckReason }}
                                </span>
                            </div>
                            <span class="monitor-pressure__meta mono tabular-nums">
                                {{ serverPressure.cpuCores }} 核 · 负载 {{ Math.round(serverPressure.load1mRatio * 100) }}%
                            </span>
                        </div>
                    </template>
                    <div class="pressure-tooltip">
                        <div class="pressure-tooltip__head">
                            <span class="pressure-tooltip__title">
                                负载评估 · {{ serverPressure.hasPsi ? 'USE + PSI' : 'USE 模型' }}
                            </span>
                            <NTag
                                size="tiny"
                                :bordered="false"
                                :type="getPressureTagType(serverPressure.level)"
                            >
                                {{ serverPressure.label }}
                            </NTag>
                        </div>
                        <div class="pressure-tooltip__rows">
                            <div
                                v-for="factor in serverPressure.factors"
                                :key="factor.key"
                                class="pressure-tooltip__row"
                            >
                                <span class="pressure-tooltip__label">{{ factor.label }}</span>
                                <span class="pressure-tooltip__val mono tabular-nums">
                                    {{ factor.valueText }}
                                </span>
                            </div>
                        </div>
                    </div>
                </NTooltip>

                <!-- 1. CPU 使用率 -->
                <article class="metric-card">
                    <div class="metric-card__head">
                        <div class="metric-card__label">
                            <Cpu :size="14" :stroke-width="1.9" />
                            <span>CPU 使用率</span>
                            <span
                                v-if="latestSnapshot"
                                class="metric-card__chip mono tabular-nums"
                            >
                                {{ cpuCores }} 核
                            </span>
                        </div>
                        <span
                            class="metric-card__value tabular-nums mono"
                            :class="getUsageToneClass(cpuUsage)"
                        >
                            {{ latestSnapshot ? `${cpuUsage.toFixed(1)}%` : '--' }}
                        </span>
                    </div>

                    <NTooltip
                        placement="bottom"
                        :delay="180"
                        :style="{ maxWidth: '300px' }"
                    >
                        <template #trigger>
                            <div
                                class="load-grid tabular-nums mono"
                                tabindex="0"
                                aria-label="1 分钟、5 分钟、15 分钟平均负载，悬停查看解读说明"
                            >
                                <div class="load-grid__cell">
                                    <span class="load-grid__key">1M</span>
                                    <span
                                        class="load-grid__val"
                                        :class="latestSnapshot ? getLoadRatioToneClass(latestSnapshot.load1m, cpuCores) : ''"
                                    >
                                        {{ latestSnapshot ? latestSnapshot.load1m.toFixed(2) : '--' }}
                                    </span>
                                </div>
                                <div class="load-grid__cell">
                                    <span class="load-grid__key">5M</span>
                                    <span
                                        class="load-grid__val"
                                        :class="latestSnapshot ? getLoadRatioToneClass(latestSnapshot.load5m, cpuCores) : ''"
                                    >
                                        {{ latestSnapshot ? latestSnapshot.load5m.toFixed(2) : '--' }}
                                    </span>
                                </div>
                                <div class="load-grid__cell">
                                    <span class="load-grid__key">15M</span>
                                    <span
                                        class="load-grid__val"
                                        :class="latestSnapshot ? getLoadRatioToneClass(latestSnapshot.load15m, cpuCores) : ''"
                                    >
                                        {{ latestSnapshot ? latestSnapshot.load15m.toFixed(2) : '--' }}
                                    </span>
                                </div>
                            </div>
                        </template>
                        <div class="pressure-tooltip">
                            <div class="pressure-tooltip__head">
                                <span class="pressure-tooltip__title">
                                    系统负载（{{ latestSnapshot ? `${cpuCores} 核` : '--' }}）
                                </span>
                                <NTag
                                    size="tiny"
                                    :bordered="false"
                                    :type="loadTrendBadge.tagType"
                                >
                                    {{ loadTrendBadge.label }}
                                </NTag>
                            </div>
                            <div v-if="latestSnapshot" class="pressure-tooltip__rows">
                                <div class="pressure-tooltip__row">
                                    <span class="pressure-tooltip__label">1 分钟（1M）</span>
                                    <span class="pressure-tooltip__val mono tabular-nums">
                                        {{ latestSnapshot.load1m.toFixed(2) }}（{{ formatLoadPercent(latestSnapshot.load1m) }}%）
                                    </span>
                                </div>
                                <div class="pressure-tooltip__row">
                                    <span class="pressure-tooltip__label">5 分钟（5M）</span>
                                    <span class="pressure-tooltip__val mono tabular-nums">
                                        {{ latestSnapshot.load5m.toFixed(2) }}（{{ formatLoadPercent(latestSnapshot.load5m) }}%）
                                    </span>
                                </div>
                                <div class="pressure-tooltip__row">
                                    <span class="pressure-tooltip__label">15 分钟（15M）</span>
                                    <span class="pressure-tooltip__val mono tabular-nums">
                                        {{ latestSnapshot.load15m.toFixed(2) }}（{{ formatLoadPercent(latestSnapshot.load15m) }}%）
                                    </span>
                                </div>
                            </div>
                            <ul class="pressure-tooltip__tips">
                                <li>超过核数（&gt;100%）说明任务开始排队</li>
                                <li>1M &gt; 5M &gt; 15M 负载上升，反之正在回落</li>
                                <li>CPU% 低但负载高，多半卡在磁盘 I/O</li>
                            </ul>
                        </div>
                    </NTooltip>

                    <SparklineChart
                        :points="cpuHistory"
                        :max-value="100"
                        unit="%"
                        :danger-threshold="DANGER_THRESHOLD"
                        :height="74"
                        :sample-interval-ms="effectiveIntervalMs"
                        :paused="paused"
                        :is-visible="isWorkspaceVisible"
                    />
                </article>

                <!-- 2. 内存使用率 -->
                <article class="metric-card">
                    <div class="metric-card__head">
                        <div class="metric-card__label">
                            <MemoryStick :size="14" :stroke-width="1.9" />
                            <span>内存使用率</span>
                        </div>
                        <span
                            class="metric-card__value tabular-nums mono"
                            :class="getUsageToneClass(memUsage)"
                        >
                            {{ latestSnapshot ? `${memUsage.toFixed(1)}%` : '--' }}
                        </span>
                    </div>

                    <div class="metric-card__subrow">
                        <span class="metric-card__detail tabular-nums mono">
                            <template v-if="latestSnapshot">
                                {{ formatGiBValue(latestSnapshot.memUsedBytes) }} /
                                {{ formatGiBValue(latestSnapshot.memTotalBytes) }} GiB
                            </template>
                            <template v-else>-- / -- GiB</template>
                        </span>
                    </div>

                    <div class="metric-bar" aria-hidden="true">
                        <div
                            class="metric-bar__fill"
                            :class="getUsageToneClass(memUsage)"
                            :style="{ width: `${Math.min(100, Math.max(0, memUsage))}%` }"
                        />
                    </div>

                    <SparklineChart
                        :points="memHistory"
                        :max-value="100"
                        unit="%"
                        :danger-threshold="DANGER_THRESHOLD"
                        :height="74"
                        :sample-interval-ms="effectiveIntervalMs"
                        :paused="paused"
                        :is-visible="isWorkspaceVisible"
                    />
                </article>

                <!-- 3. NVIDIA GPU 状态（仅在存在 GPU 时自动展示） -->
                <GpuMonitorCard
                    v-if="hasGpu && gpuOverview"
                    :overview="gpuOverview"
                    :host-alias="hostAlias"
                />

                <!-- 4. 网络流量 -->
                <article class="metric-card">
                    <div class="metric-card__head">
                        <div class="metric-card__label">
                            <ArrowUpDown :size="14" :stroke-width="1.9" />
                            <span>网络流量</span>
                        </div>
                        <span class="metric-card__count mono tabular-nums">
                            {{ latestSnapshot ? `合计 ${formatBytesPerSec(netTotalRate)}` : '--' }}
                        </span>
                    </div>

                    <div class="net-rate-grid tabular-nums mono">
                        <div class="net-rate-grid__cell">
                            <span class="net-rate-grid__key is-rx">
                                <ArrowDown :size="11" :stroke-width="2.2" aria-hidden="true" />
                                <span>下行</span>
                            </span>
                            <span class="net-rate-grid__val">
                                {{ latestSnapshot ? formatBytesPerSec(netRxRate) : '--' }}
                            </span>
                        </div>
                        <div class="net-rate-grid__cell">
                            <span class="net-rate-grid__key is-tx">
                                <ArrowUp :size="11" :stroke-width="2.2" aria-hidden="true" />
                                <span>上行</span>
                            </span>
                            <span class="net-rate-grid__val">
                                {{ latestSnapshot ? formatBytesPerSec(netTxRate) : '--' }}
                            </span>
                        </div>
                    </div>

                    <SparklineChart
                        :points="netRxHistory"
                        :secondary-points="netTxHistory"
                        auto-scale
                        :min-scale-max="1024"
                        accent-color="var(--status-info)"
                        secondary-accent-color="var(--accent)"
                        primary-label="↓"
                        secondary-label="↑"
                        :danger-threshold="null"
                        :value-formatter="formatBytesPerSec"
                        :height="74"
                        :sample-interval-ms="effectiveIntervalMs"
                        :paused="paused"
                        :is-visible="isWorkspaceVisible"
                    />
                </article>

                <!-- 5. Docker 容器 -->
                <article class="metric-card">
                    <div class="metric-card__head">
                        <div class="metric-card__label">
                            <Container :size="14" :stroke-width="1.9" />
                            <span>Docker 容器</span>
                        </div>
                        <span class="metric-card__count tabular-nums">
                            {{ dockerSummaryText }}
                        </span>
                    </div>

                    <div v-if="!dockerOverview" class="list-empty">
                        等待采集 Docker 容器状态
                    </div>

                    <div
                        v-else-if="dockerOverview.availability !== DockerAvailability.Available"
                        class="docker-notice"
                        :class="{ 'is-warn': isDockerNoticeWarn }"
                    >
                        {{ dockerOverview.message || 'Docker 不可用' }}
                    </div>

                    <div v-else-if="dockerContainers.length === 0" class="list-empty">
                        暂无 Docker 容器
                    </div>

                    <div v-else class="docker-list">
                        <button
                            v-for="container in dockerContainers"
                            :key="container.id || container.name"
                            type="button"
                            class="docker-row"
                            :aria-label="`查看 Docker 容器 ${container.name} 详情`"
                            @click="handleOpenDockerDetail(container)"
                        >
                            <div class="docker-row__top">
                                <NEllipsis
                                    class="docker-row__name mono"
                                    :tooltip="ELLIPSIS_TOOLTIP_OPTS"
                                >
                                    {{ container.name }}
                                </NEllipsis>
                                <span class="docker-row__top-right">
                                    <span
                                        class="docker-row__badge"
                                        :class="getDockerBadge(container).toneClass"
                                    >
                                        {{ getDockerBadge(container).label }}
                                    </span>
                                    <ChevronRight
                                        class="docker-row__chevron"
                                        :size="13"
                                        :stroke-width="2"
                                        aria-hidden="true"
                                    />
                                </span>
                            </div>

                            <div class="docker-row__meta">
                                <NEllipsis
                                    class="docker-row__image mono"
                                    :tooltip="ELLIPSIS_TOOLTIP_OPTS"
                                >
                                    {{ container.image || '--' }}
                                </NEllipsis>
                                <span class="docker-row__status mono tabular-nums">
                                    {{ container.status || container.state }}
                                </span>
                            </div>
                        </button>
                    </div>
                </article>

                <!-- 6. 磁盘使用 -->
                <article class="metric-card">
                    <div class="metric-card__head">
                        <div class="metric-card__label">
                            <HardDrive :size="14" :stroke-width="1.9" />
                            <span>磁盘使用</span>
                        </div>
                        <span class="metric-card__count tabular-nums">
                            {{ disks.length }} 个挂载点
                        </span>
                    </div>

                    <div v-if="disks.length === 0" class="list-empty">
                        暂无磁盘挂载数据
                    </div>

                    <div v-else class="disk-list">
                        <div
                            v-for="disk in disks"
                            :key="disk.mountPoint"
                            class="disk-row"
                        >
                            <div class="disk-row__top">
                                <NEllipsis
                                    class="disk-row__mount mono"
                                    :tooltip="ELLIPSIS_TOOLTIP_OPTS"
                                >
                                    {{ disk.mountPoint }}
                                </NEllipsis>
                                <span
                                    class="disk-row__pct mono tabular-nums"
                                    :class="getUsageToneClass(disk.usagePercent)"
                                >
                                    {{ disk.usagePercent.toFixed(1) }}%
                                </span>
                            </div>

                            <div class="metric-bar" aria-hidden="true">
                                <div
                                    class="metric-bar__fill"
                                    :class="getUsageToneClass(disk.usagePercent)"
                                    :style="{ width: `${Math.min(100, Math.max(0, disk.usagePercent))}%` }"
                                />
                            </div>

                            <div class="disk-row__meta">
                                <NEllipsis
                                    class="disk-row__fs mono"
                                    :tooltip="ELLIPSIS_TOOLTIP_OPTS"
                                >
                                    {{ disk.filesystem }}
                                </NEllipsis>
                                <span class="disk-row__size mono tabular-nums">
                                    {{ formatStorageBytes(disk.usedBytes) }} /
                                    {{ formatStorageBytes(disk.totalBytes) }}
                                </span>
                            </div>
                        </div>
                    </div>
                </article>
            </div>

            <!-- 私钥密码解锁遮罩 -->
            <div
                v-if="status === ConnectionStatus.PassphraseRequired"
                class="monitor-pane__overlay"
            >
                <form class="passphrase-card" @submit.prevent="handleSubmitPassphrase">
                    <div class="passphrase-card__header">
                        <span class="passphrase-card__icon">
                            <KeyRound :size="16" :stroke-width="1.9" />
                        </span>
                        <div>
                            <h3 class="passphrase-card__title">需要 SSH 密钥密码</h3>
                            <p class="passphrase-card__sub">
                                解锁 <span class="mono">{{ hostAlias }}</span> 后将自动启动实时监控与同主机终端
                            </p>
                        </div>
                    </div>

                    <div class="passphrase-card__field">
                        <label class="sr-only" :for="`monitor-passphrase-${panel.id}`">私钥密码</label>
                        <input
                            :id="`monitor-passphrase-${panel.id}`"
                            ref="passphraseInputRef"
                            v-model="passphraseValue"
                            type="password"
                            class="ops-input"
                            placeholder="请输入 SSH 私钥密码..."
                            autocomplete="off"
                            required
                        />
                        <p v-if="passphraseError" class="passphrase-card__error">
                            {{ passphraseError }}
                        </p>
                    </div>

                    <div class="passphrase-card__footer">
                        <button
                            type="submit"
                            class="ops-btn ops-btn--primary"
                            :disabled="!passphraseValue || submittingPassphrase"
                        >
                            {{ submittingPassphrase ? '验证中...' : '解锁并采集' }}
                        </button>
                    </div>
                </form>
            </div>

            <!-- 异常或停止底部悬浮提示 -->
            <div
                v-else-if="status === ConnectionStatus.Error || status === ConnectionStatus.Disconnected"
                class="monitor-pane__banner"
                role="status"
            >
                <div class="monitor-pane__banner-info">
                    <AlertCircle
                        v-if="status === ConnectionStatus.Error"
                        class="monitor-pane__banner-icon is-error"
                        :size="15"
                        :stroke-width="2"
                    />
                    <WifiOff
                        v-else
                        class="monitor-pane__banner-icon is-disconnected"
                        :size="15"
                        :stroke-width="2"
                    />
                    <div class="monitor-pane__banner-text">
                        <strong>{{ status === ConnectionStatus.Error ? '监控采集异常' : '监控已停止' }}</strong>
                        <span>{{ statusMessage || '与远程主机的状态流已中断' }}</span>
                    </div>
                </div>
                <button
                    type="button"
                    class="ops-btn ops-btn--primary ops-btn--sm"
                    @click.stop="handleReconnect"
                >
                    <RotateCw :size="12" :stroke-width="2.1" />
                    <span>重新连接</span>
                </button>
            </div>
        </div>

        <DockerDetailDrawer
            :open="Boolean(activeDockerContainer)"
            :host-alias="hostAlias"
            :host-endpoint="hostEndpoint"
            :container="activeDockerContainer"
            @close="handleCloseDockerDetail"
        />
    </section>
</template>

<style scoped>
.monitor-pane {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    background-color: var(--bg-panel);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    overflow: hidden;
    transition: border-color var(--transition-fast);
}

.monitor-pane.is-focused {
    border-color: var(--accent);
}

.pane-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    height: var(--pane-header-height);
    padding: 0 8px;
    background-color: var(--bg-panel);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
}

.pane-header__left {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1 1 auto;
}

.pane-header__index {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 17px;
    height: 17px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 600;
    flex-shrink: 0;
}

.monitor-pane.is-focused .pane-header__index {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
}

.pane-header__icon {
    color: var(--accent);
    flex-shrink: 0;
}

.pane-header__title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.pane-header__actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
}

.pane-header__btn {
    width: 24px;
    height: 24px;
}

.monitor-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    height: 28px;
    padding: 0 10px;
    background-color: var(--bg-surface-muted);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
}

.monitor-meta__endpoint {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
}

.monitor-meta__right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
}

.monitor-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 18px;
    padding: 0 6px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
}

.monitor-pill__dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background-color: currentColor;
}

.monitor-pill.is-online {
    background-color: var(--status-online-soft);
    color: var(--status-online);
}

.monitor-pill.is-warn {
    background-color: var(--status-warn-soft);
    color: var(--status-warn);
}

.monitor-pill.is-danger {
    background-color: var(--status-danger-soft);
    color: var(--status-danger);
}

.monitor-pill.is-muted {
    background-color: var(--bg-track);
    color: var(--text-secondary);
}

.monitor-meta__clock {
    font-size: 10.5px;
    color: var(--text-secondary);
}

.monitor-pane__body {
    position: relative;
    flex: 1 1 auto;
    min-height: 0;
    overflow: hidden;
}

.monitor-cards {
    display: flex;
    flex-direction: column;
    gap: 10px;
    height: 100%;
    padding: 10px;
    overflow-y: auto;
}

.monitor-pressure {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    font-size: 11.5px;
    cursor: default;
    flex-shrink: 0;
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
}

.monitor-pressure:focus-visible {
    outline: 2px solid var(--accent-border);
    outline-offset: -1px;
}

.monitor-pressure.is-online {
    border-color: var(--border-subtle);
}

.monitor-pressure.is-warn {
    background-color: var(--status-warn-soft);
    border-color: var(--accent-border);
}

.monitor-pressure.is-danger {
    background-color: var(--status-danger-soft);
    border-color: var(--status-danger-border);
}

.monitor-pressure__left {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    overflow: hidden;
}

.monitor-pressure__icon {
    flex-shrink: 0;
}

.monitor-pressure.is-online .monitor-pressure__icon,
.monitor-pressure.is-online .monitor-pressure__level {
    color: var(--status-online);
}

.monitor-pressure.is-warn .monitor-pressure__icon,
.monitor-pressure.is-warn .monitor-pressure__level {
    color: var(--status-warn);
}

.monitor-pressure.is-danger .monitor-pressure__icon,
.monitor-pressure.is-danger .monitor-pressure__level {
    color: var(--status-danger);
}

.monitor-pressure__level {
    font-weight: 650;
    white-space: nowrap;
    flex-shrink: 0;
}

.monitor-pressure__reason {
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.monitor-pressure__meta {
    color: var(--text-muted);
    font-size: 10.5px;
    white-space: nowrap;
    flex-shrink: 0;
}

.pressure-tooltip {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 224px;
}

.pressure-tooltip__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-bottom: 5px;
    border-bottom: 1px solid color-mix(in srgb, currentColor 14%, transparent);
}

.pressure-tooltip__title {
    font-size: 11.5px;
    font-weight: 600;
}

.pressure-tooltip__rows {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.pressure-tooltip__row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 11px;
    line-height: 1.35;
}

.pressure-tooltip__label {
    opacity: 0.72;
    white-space: nowrap;
    flex-shrink: 0;
}

.pressure-tooltip__val {
    font-weight: 500;
    text-align: right;
    white-space: nowrap;
}

.pressure-tooltip__tips {
    margin: 2px 0 0;
    padding: 6px 0 0 14px;
    border-top: 1px solid color-mix(in srgb, currentColor 14%, transparent);
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 10.5px;
    line-height: 1.4;
    opacity: 0.82;
}

.metric-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
}

.metric-card__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.metric-card__label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
}

.metric-card__chip {
    display: inline-flex;
    align-items: center;
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-subtle);
    color: var(--text-muted);
    font-size: 10px;
    font-weight: 600;
    line-height: 1.3;
}

.metric-card__value {
    font-size: 19px;
    font-weight: 700;
    line-height: 1.1;
    color: var(--text-primary);
    letter-spacing: -0.02em;
}

.metric-card__value.is-warn {
    color: var(--status-warn);
}

.metric-card__value.is-danger {
    color: var(--status-danger);
}

.metric-card__count {
    font-size: 11px;
    color: var(--text-muted);
}

.metric-card__subrow {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
}

.metric-card__detail {
    white-space: nowrap;
    color: var(--text-secondary);
    flex-shrink: 0;
}

.load-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
    border-radius: var(--radius-xs);
    cursor: default;
}

.load-grid:focus-visible {
    outline: 2px solid var(--accent-border);
    outline-offset: 2px;
}

.load-grid__cell {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 8px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    font-size: 11px;
}

.load-grid__key {
    color: var(--text-muted);
    font-size: 10px;
}

.load-grid__val {
    color: var(--text-primary);
    font-weight: 600;
}

.load-grid__val.is-warn {
    color: var(--status-warn);
}

.load-grid__val.is-danger {
    color: var(--status-danger);
}

.net-rate-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px;
}

.net-rate-grid__cell {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    min-width: 0;
    padding: 4px 8px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    font-size: 11px;
}

.net-rate-grid__key {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 10.5px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
}

.net-rate-grid__key.is-rx {
    color: var(--status-info);
}

.net-rate-grid__key.is-tx {
    color: var(--accent);
}

.net-rate-grid__val {
    color: var(--text-primary);
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.metric-bar {
    width: 100%;
    height: 4px;
    border-radius: 999px;
    background-color: var(--bg-track);
    overflow: hidden;
}

.metric-bar__fill {
    height: 100%;
    border-radius: 999px;
    background-color: var(--accent);
    transition: width var(--transition-base), background-color var(--transition-fast);
}

.metric-bar__fill.is-warn {
    background-color: var(--status-warn);
}

.metric-bar__fill.is-danger {
    background-color: var(--status-danger);
}

.list-empty {
    padding: 12px 0;
    text-align: center;
    font-size: 11.5px;
    color: var(--text-muted);
}

.disk-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.disk-row {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 7px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
}

.disk-row__top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.disk-row__mount {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
}

.disk-row__pct {
    font-size: 11.5px;
    font-weight: 700;
    color: var(--text-primary);
    flex-shrink: 0;
}

.disk-row__pct.is-warn {
    color: var(--status-warn);
}

.disk-row__pct.is-danger {
    color: var(--status-danger);
}

.disk-row__meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 10.5px;
}

.disk-row__fs {
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
}

.disk-row__size {
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
}

.docker-notice {
    padding: 10px 8px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    text-align: center;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-muted);
}

.docker-notice.is-warn {
    color: var(--status-warn);
}

.docker-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.docker-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: 100%;
    padding: 7px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    text-align: left;
    cursor: pointer;
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
}

.docker-row:hover {
    border-color: var(--accent-border);
    background-color: var(--bg-hover);
}

.docker-row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
}

.docker-row__top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.docker-row__top-right {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
}

.docker-row__chevron {
    color: var(--text-muted);
    opacity: 0.65;
    transition: transform var(--transition-fast), color var(--transition-fast), opacity var(--transition-fast);
}

.docker-row:hover .docker-row__chevron {
    color: var(--accent);
    opacity: 1;
    transform: translateX(1px);
}

.docker-row__name {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
}

.docker-row__badge {
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    font-size: 10px;
    font-weight: 600;
    background-color: var(--bg-track);
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
}

.docker-row__badge.is-online {
    background-color: var(--status-online-soft);
    color: var(--status-online);
}

.docker-row__badge.is-warn {
    background-color: var(--status-warn-soft);
    color: var(--status-warn);
}

.docker-row__badge.is-danger {
    background-color: var(--status-danger-soft);
    color: var(--status-danger);
}

.docker-row__meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 10.5px;
}

.docker-row__image {
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
}

.docker-row__status {
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 55%;
    flex-shrink: 0;
}

.monitor-pane__overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
    background-color: var(--bg-pane-overlay);
    backdrop-filter: blur(4px);
    z-index: 6;
}

.passphrase-card {
    width: 100%;
    max-width: 340px;
    padding: 16px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-overlay);
    display: flex;
    flex-direction: column;
    gap: 12px;
}

.passphrase-card__header {
    display: flex;
    align-items: flex-start;
    gap: 10px;
}

.passphrase-card__icon {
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

.passphrase-card__title {
    margin: 0 0 3px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
}

.passphrase-card__sub {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.45;
}

.passphrase-card__field {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.passphrase-card__error {
    margin: 0;
    font-size: 11.5px;
    color: var(--status-danger);
}

.passphrase-card__footer {
    display: flex;
    justify-content: flex-end;
}

.monitor-pane__banner {
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 9px 12px;
    border-radius: var(--radius-md);
    background-color: var(--bg-floating);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-card);
    backdrop-filter: blur(6px);
    z-index: 5;
}

.monitor-pane__banner-info {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
}

.monitor-pane__banner-icon {
    flex-shrink: 0;
}

.monitor-pane__banner-icon.is-error {
    color: var(--status-danger);
}

.monitor-pane__banner-icon.is-disconnected {
    color: var(--text-secondary);
}

.monitor-pane__banner-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
}

.monitor-pane__banner-text strong {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
}

.monitor-pane__banner-text span {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}
</style>
