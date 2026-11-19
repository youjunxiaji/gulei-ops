<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import { Channel } from '@tauri-apps/api/core';
import {
    Activity,
    AlertCircle,
    Cpu,
    HardDrive,
    KeyRound,
    Maximize2,
    MemoryStick,
    Minimize2,
    Network,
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
import { workspaceStore } from '../stores/workspaceStore';
import {
    ConnectionStatus,
    DiskMetric,
    ErrorCode,
    MonitorEvent,
    MonitorSnapshot,
    PanelConfig,
    SshHostConfig,
} from '../types/ops';
import {
    MonitorEventType,
    MonitorRefreshOption,
    OperState,
    SparklinePoint,
} from '../types/ui';
import {
    formatBytesPerSec,
    formatClockTime,
    formatGiBValue,
    formatStorageBytes,
    matchErrorCode,
    normalizeOperState,
    parseErrorPayload,
} from '../utils/format';
import SparklineChart from './SparklineChart.vue';

interface Props {
    panel: PanelConfig;
    panelIndex: number;
    hostAlias: string;
    hostInfo: SshHostConfig | null;
    isFocused: boolean;
    isMaximized: boolean;
    reconnectToken: number;
}

const props = defineProps<Props>();

const emit = defineEmits<{
    focus: [];
    'toggle-maximize': [];
}>();

const MAX_HISTORY_POINTS = 45;
const DANGER_THRESHOLD = 85;
const WARN_THRESHOLD = 70;

const passphraseInputRef = ref<HTMLInputElement | null>(null);

const status = ref<ConnectionStatus>(ConnectionStatus.Idle);
const statusMessage = ref<string>('');
const paused = ref<boolean>(false);
const refreshing = ref<boolean>(false);
const lastUpdatedMs = ref<number>(0);
const nowMs = ref<number>(Date.now());
const latestSnapshot = ref<MonitorSnapshot | null>(null);

const cpuHistory = ref<SparklinePoint[]>([]);
const memHistory = ref<SparklinePoint[]>([]);
const diskHistoryMap = reactive<Record<string, SparklinePoint[]>>({});
const selectedMount = ref<string>('');

const passphraseValue = ref<string>('');
const passphraseError = ref<string>('');
const submittingPassphrase = ref<boolean>(false);

let activeMonitorId: string | null = null;
let connectSequence = 0;
let staleTimer: ReturnType<typeof setInterval> | null = null;
let isUnmounted = false;
let suppressNextPassphraseWatch = false;

const effectiveIntervalMs = computed<number>(
    () => props.panel.refreshIntervalMs || MonitorRefreshOption.Standard,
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
    return nowMs.value - lastUpdatedMs.value > staleThreshold;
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

const disks = computed<DiskMetric[]>(() => latestSnapshot.value?.disks ?? []);

const activeDisk = computed<DiskMetric | null>(() => {
    if (disks.value.length === 0) {
        return null;
    }
    const found = disks.value.find((disk) => disk.mountPoint === selectedMount.value);
    return found ?? disks.value[0];
});

const activeDiskHistory = computed<SparklinePoint[]>(() => {
    const mount = activeDisk.value?.mountPoint;
    if (!mount) {
        return [];
    }
    return diskHistoryMap[mount] ?? [];
});

const networks = computed(() => latestSnapshot.value?.networks ?? []);

const cpuUsage = computed<number>(() => latestSnapshot.value?.cpuUsagePercent ?? 0);
const memUsage = computed<number>(() => latestSnapshot.value?.memUsagePercent ?? 0);
const diskUsage = computed<number>(() => activeDisk.value?.usagePercent ?? 0);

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

    for (const disk of snapshot.disks) {
        const existing = diskHistoryMap[disk.mountPoint] ?? [];
        diskHistoryMap[disk.mountPoint] = pushPoint(existing, {
            timestampMs: ts,
            value: disk.usagePercent,
        });
    }

    if (
        !selectedMount.value ||
        !snapshot.disks.some((disk) => disk.mountPoint === selectedMount.value)
    ) {
        const rootDisk = snapshot.disks.find((disk) => disk.mountPoint === '/');
        selectedMount.value = rootDisk?.mountPoint ?? snapshot.disks[0]?.mountPoint ?? '';
    }
};

const stopActiveMonitor = async (): Promise<void> => {
    const targetId = activeMonitorId;
    activeMonitorId = null;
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
                status.value = ConnectionStatus.Connected;
                statusMessage.value = '';
                passphraseError.value = '';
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
                    void handlePassphraseRejection(event.data.message, usedPassphrase);
                } else {
                    status.value = ConnectionStatus.Error;
                    statusMessage.value = event.data.message || '状态采集发生异常';
                }
                break;
            }
            case MonitorEventType.Stopped:
                activeMonitorId = null;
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
    const nextPaused = !paused.value;
    paused.value = nextPaused;
    try {
        await setMonitorPaused(activeMonitorId, nextPaused);
    } catch (error) {
        paused.value = !nextPaused;
        const parsed = parseErrorPayload(error);
        statusMessage.value = parsed.message;
    }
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

const isInterfaceUp = (rawState: string): boolean => normalizeOperState(rawState) === OperState.Up;

const getInterfaceBadgeText = (rawState: string): string => {
    const state = normalizeOperState(rawState);
    if (state === OperState.Up) {
        return 'UP';
    }
    if (state === OperState.Down) {
        return 'DOWN';
    }
    return rawState ? rawState.toUpperCase() : 'UNKNOWN';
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
            Object.keys(diskHistoryMap).forEach((key) => {
                delete diskHistoryMap[key];
            });
            latestSnapshot.value = null;
            selectedMount.value = '';
            void connect();
        } else if (nextInterval !== prevInterval) {
            void connect();
        }
    },
);

onMounted(() => {
    staleTimer = setInterval(() => {
        nowMs.value = Date.now();
    }, 1000);
    void connect();
});

onBeforeUnmount(() => {
    isUnmounted = true;
    connectSequence += 1;
    if (staleTimer) {
        clearInterval(staleTimer);
        staleTimer = null;
    }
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
                        :class="{ 'ops-pulse': statusPill.toneClass === 'is-online' || status === ConnectionStatus.Connecting }"
                    />
                    <span>{{ statusPill.label }}</span>
                </span>
                <span class="monitor-meta__clock mono tabular-nums" title="最近采样时间">
                    {{ formatClockTime(lastUpdatedMs) }}
                </span>
            </div>
        </div>

        <div class="monitor-pane__body">
            <!-- 4 张核心实时监控卡片 -->
            <div class="monitor-cards">
                <!-- 1. CPU 使用率 -->
                <article class="metric-card">
                    <div class="metric-card__head">
                        <div class="metric-card__label">
                            <Cpu :size="14" :stroke-width="1.9" />
                            <span>CPU 使用率</span>
                        </div>
                        <span
                            class="metric-card__value tabular-nums mono"
                            :class="getUsageToneClass(cpuUsage)"
                        >
                            {{ latestSnapshot ? `${cpuUsage.toFixed(1)}%` : '--' }}
                        </span>
                    </div>

                    <div class="load-grid tabular-nums mono">
                        <div class="load-grid__cell">
                            <span class="load-grid__key">1M</span>
                            <span class="load-grid__val">
                                {{ latestSnapshot ? latestSnapshot.load1m.toFixed(2) : '--' }}
                            </span>
                        </div>
                        <div class="load-grid__cell">
                            <span class="load-grid__key">5M</span>
                            <span class="load-grid__val">
                                {{ latestSnapshot ? latestSnapshot.load5m.toFixed(2) : '--' }}
                            </span>
                        </div>
                        <div class="load-grid__cell">
                            <span class="load-grid__key">15M</span>
                            <span class="load-grid__val">
                                {{ latestSnapshot ? latestSnapshot.load15m.toFixed(2) : '--' }}
                            </span>
                        </div>
                    </div>

                    <SparklineChart
                        :points="cpuHistory"
                        :max-value="100"
                        unit="%"
                        :danger-threshold="DANGER_THRESHOLD"
                        :height="74"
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
                    />
                </article>

                <!-- 3. 磁盘使用率 -->
                <article class="metric-card">
                    <div class="metric-card__head">
                        <div class="metric-card__label">
                            <HardDrive :size="14" :stroke-width="1.9" />
                            <span>磁盘使用率</span>
                        </div>
                        <div class="metric-card__head-right">
                            <select
                                v-if="disks.length > 0"
                                v-model="selectedMount"
                                class="ops-select disk-select mono"
                                aria-label="选择磁盘挂载点"
                            >
                                <option
                                    v-for="disk in disks"
                                    :key="disk.mountPoint"
                                    :value="disk.mountPoint"
                                >
                                    {{ disk.mountPoint }}
                                </option>
                            </select>
                            <span
                                class="metric-card__value tabular-nums mono"
                                :class="getUsageToneClass(diskUsage)"
                            >
                                {{ activeDisk ? `${diskUsage.toFixed(1)}%` : '--' }}
                            </span>
                        </div>
                    </div>

                    <div class="metric-card__subrow">
                        <span
                            class="metric-card__fs mono"
                            :title="activeDisk?.filesystem || ''"
                        >
                            {{ activeDisk?.filesystem || '等待磁盘信息' }}
                        </span>
                        <span class="metric-card__detail tabular-nums mono">
                            <template v-if="activeDisk">
                                {{ formatStorageBytes(activeDisk.usedBytes) }} /
                                {{ formatStorageBytes(activeDisk.totalBytes) }}
                            </template>
                            <template v-else>-- / --</template>
                        </span>
                    </div>

                    <SparklineChart
                        :points="activeDiskHistory"
                        :max-value="100"
                        unit="%"
                        :danger-threshold="DANGER_THRESHOLD"
                        :height="74"
                    />
                </article>

                <!-- 4. 网络接口 -->
                <article class="metric-card">
                    <div class="metric-card__head">
                        <div class="metric-card__label">
                            <Network :size="14" :stroke-width="1.9" />
                            <span>网络接口</span>
                        </div>
                        <span class="metric-card__count tabular-nums">
                            {{ networks.length }} 块网卡
                        </span>
                    </div>

                    <div v-if="networks.length === 0" class="net-empty">
                        暂无网卡吞吐数据
                    </div>

                    <div v-else class="net-list">
                        <div
                            v-for="iface in networks"
                            :key="iface.name"
                            class="net-row"
                        >
                            <div class="net-row__left">
                                <span class="net-row__name mono" :title="iface.name">
                                    {{ iface.name }}
                                </span>
                                <span
                                    class="net-row__badge mono"
                                    :class="{ 'is-up': isInterfaceUp(iface.operState) }"
                                >
                                    {{ getInterfaceBadgeText(iface.operState) }}
                                </span>
                            </div>

                            <div class="net-row__rates mono tabular-nums">
                                <span class="net-row__rx" title="实时下行速率">
                                    ↓ {{ formatBytesPerSec(iface.rxBytesPerSec) }}
                                </span>
                                <span class="net-row__tx" title="实时上行速率">
                                    ↑ {{ formatBytesPerSec(iface.txBytesPerSec) }}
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
    background-color: rgba(11, 15, 23, 0.45);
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
    background-color: rgba(148, 163, 184, 0.14);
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

.metric-card__head-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
}

.metric-card__label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    white-space: nowrap;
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

.metric-card__fs {
    color: var(--text-muted);
    font-size: 11px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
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
}

.load-grid__cell {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 8px;
    border-radius: var(--radius-xs);
    background-color: rgba(11, 15, 23, 0.55);
    border: 1px solid rgba(148, 163, 184, 0.08);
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

.metric-bar {
    width: 100%;
    height: 4px;
    border-radius: 999px;
    background-color: rgba(148, 163, 184, 0.14);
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

.disk-select {
    width: auto;
    min-width: 68px;
    max-width: 132px;
    height: 24px;
    padding: 0 22px 0 8px;
    font-size: 11px;
    background-color: var(--bg-canvas);
}

.net-empty {
    padding: 12px 0;
    text-align: center;
    font-size: 11.5px;
    color: var(--text-muted);
}

.net-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.net-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: var(--radius-xs);
    background-color: rgba(11, 15, 23, 0.5);
    border: 1px solid rgba(148, 163, 184, 0.08);
}

.net-row__left {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
}

.net-row__name {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 96px;
}

.net-row__badge {
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    font-size: 9.5px;
    font-weight: 700;
    background-color: rgba(148, 163, 184, 0.14);
    color: var(--text-muted);
    flex-shrink: 0;
}

.net-row__badge.is-up {
    background-color: var(--status-online-soft);
    color: var(--status-online);
}

.net-row__rates {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: 11px;
    white-space: nowrap;
    flex-shrink: 0;
}

.net-row__rx {
    color: var(--status-info);
}

.net-row__tx {
    color: var(--accent);
}

.monitor-pane__overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
    background-color: rgba(11, 15, 23, 0.78);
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
    background-color: rgba(24, 32, 48, 0.94);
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
