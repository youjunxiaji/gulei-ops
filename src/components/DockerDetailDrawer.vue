<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import {
    NAlert,
    NButton,
    NDescriptions,
    NDescriptionsItem,
    NDrawer,
    NDrawerContent,
    NEllipsis,
    NProgress,
    NSpin,
    NTag,
    NTooltip,
    type PopoverProps,
} from 'naive-ui';
import {
    Activity,
    ArrowRight,
    Check,
    Container,
    Copy,
    FolderGit2,
    HeartPulse,
    Info,
    Network,
    RefreshCw,
    RotateCw,
    Terminal,
    X,
} from '@lucide/vue';
import { inspectDockerContainer } from '../services/tauriApi';
import { workspaceStore } from '../stores/workspaceStore';
import {
    DockerContainerDetail,
    DockerContainerMetric,
    DockerContainerState,
    DockerPortBinding,
} from '../types/ops';
import { ToastTone } from '../types/ui';
import { formatClockTime, formatIsoDateTime, parseErrorPayload } from '../utils/format';

interface Props {
    open: boolean;
    hostAlias: string;
    hostEndpoint: string;
    container: DockerContainerMetric | null;
}

const props = defineProps<Props>();

const emit = defineEmits<{
    close: [];
}>();

interface QuickCommandItem {
    key: string;
    label: string;
    command: string;
}

type NaiveTagType = 'default' | 'primary' | 'info' | 'success' | 'warning' | 'error';
type NaiveProgressStatus = 'default' | 'success' | 'warning' | 'error' | 'info';

const DANGER_THRESHOLD = 85;
const WARN_THRESHOLD = 70;
const COPY_FEEDBACK_MS = 1500;
const HEX_NETWORK_ID_PATTERN = /^[0-9a-f]{24,}$/i;

const ELLIPSIS_TOOLTIP_OPTS: PopoverProps = {
    contentStyle: {
        maxWidth: '460px',
        wordBreak: 'break-all',
    },
};

const detail = ref<DockerContainerDetail | null>(null);
const loading = ref<boolean>(false);
const errorMessage = ref<string>('');
const copiedKey = ref<string>('');

let requestSeq = 0;
let copiedTimer: ReturnType<typeof setTimeout> | null = null;

const containerName = computed<string>(
    () => detail.value?.name || props.container?.name || '--',
);

const containerShortId = computed<string>(() => {
    if (detail.value?.shortId) {
        return detail.value.shortId;
    }
    const rawId = props.container?.id ?? '';
    return rawId.length > 12 ? rawId.slice(0, 12) : rawId || '--';
});

const containerImage = computed<string>(
    () => detail.value?.image || props.container?.image || '--',
);

const currentState = computed<DockerContainerState>(
    () => detail.value?.state ?? props.container?.state ?? DockerContainerState.Unknown,
);

const currentStatusLabel = computed<string>(
    () => props.container?.status || detail.value?.statusText || currentState.value,
);

const stateBadge = computed<{ label: string; tagType: NaiveTagType }>(() => {
    const state = currentState.value;
    const healthStatus = detail.value?.health?.status.toLowerCase() ?? '';
    const statusLower = currentStatusLabel.value.toLowerCase();

    switch (state) {
        case DockerContainerState.Running:
            if (healthStatus === 'unhealthy' || statusLower.includes('(unhealthy)')) {
                return { label: '不健康', tagType: 'error' };
            }
            if (healthStatus === 'starting' || statusLower.includes('(health: starting)')) {
                return { label: '启动中', tagType: 'warning' };
            }
            return { label: '运行中', tagType: 'success' };
        case DockerContainerState.Restarting:
            return { label: '重启中', tagType: 'warning' };
        case DockerContainerState.Paused:
            return { label: '已暂停', tagType: 'warning' };
        case DockerContainerState.Created:
            return { label: '已创建', tagType: 'default' };
        case DockerContainerState.Removing:
            return { label: '移除中', tagType: 'warning' };
        case DockerContainerState.Dead:
            return { label: '已失效', tagType: 'error' };
        case DockerContainerState.Exited: {
            if (detail.value?.oomKilled) {
                return { label: 'OOM 退出', tagType: 'error' };
            }
            if (detail.value && detail.value.exitCode !== 0) {
                return { label: '异常退出', tagType: 'error' };
            }
            const exitMatch = /\bexited\s*\((\d+)\)/i.exec(currentStatusLabel.value);
            if (exitMatch && exitMatch[1] !== '0') {
                return { label: '异常退出', tagType: 'error' };
            }
            return { label: '已停止', tagType: 'default' };
        }
        case DockerContainerState.Unknown:
        default:
            return { label: '未知', tagType: 'default' };
    }
});

const healthBadge = computed<{ label: string; tagType: NaiveTagType } | null>(() => {
    const health = detail.value?.health;
    if (!health) {
        return null;
    }
    const lower = health.status.toLowerCase();
    if (lower === 'healthy') {
        return { label: '健康', tagType: 'success' };
    }
    if (lower === 'unhealthy') {
        return { label: '不健康', tagType: 'error' };
    }
    if (lower === 'starting') {
        return { label: '检查中', tagType: 'warning' };
    }
    return { label: health.status, tagType: 'default' };
});

// 1Panel / Compose 场景下 NetworkMode 常为 64 位网络哈希 ID，展示短摘要并在 Tooltip 呈现全文
const networkModeDisplay = computed<{ shortText: string; fullText: string; isLongHash: boolean }>(() => {
    const raw = detail.value?.networkMode?.trim() ?? '';
    if (!raw) {
        return { shortText: '', fullText: '', isLongHash: false };
    }
    if (HEX_NETWORK_ID_PATTERN.test(raw)) {
        return {
            shortText: `${raw.slice(0, 12)}…`,
            fullText: raw,
            isLongHash: true,
        };
    }
    return {
        shortText: raw,
        fullText: raw,
        isLongHash: false,
    };
});

const quickCommands = computed<QuickCommandItem[]>(() => {
    const target = detail.value?.name || props.container?.name || props.container?.id || '';
    if (!target) {
        return [];
    }
    return [
        {
            key: 'cmd-logs',
            label: '查看实时日志',
            command: `docker logs -f --tail 100 ${target}`,
        },
        {
            key: 'cmd-exec',
            label: '进入容器 Shell',
            command: `docker exec -it ${target} sh`,
        },
        {
            key: 'cmd-inspect',
            label: '查看完整配置',
            command: `docker inspect ${target}`,
        },
    ];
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

const getProgressStatus = (percent: number): NaiveProgressStatus => {
    if (percent >= DANGER_THRESHOLD) {
        return 'error';
    }
    if (percent >= WARN_THRESHOLD) {
        return 'warning';
    }
    return 'default';
};

const clampPercent = (percent: number): number => {
    if (!Number.isFinite(percent) || percent < 0) {
        return 0;
    }
    return Math.min(100, Number(percent.toFixed(1)));
};

const formatHostEndpoint = (binding: DockerPortBinding): string => {
    if (!binding.hostPort) {
        return '仅容器内部暴露';
    }
    if (!binding.hostIp || binding.hostIp === '0.0.0.0') {
        return `0.0.0.0:${binding.hostPort}`;
    }
    if (binding.hostIp.includes(':') && !binding.hostIp.startsWith('[')) {
        return `[${binding.hostIp}]:${binding.hostPort}`;
    }
    return `${binding.hostIp}:${binding.hostPort}`;
};

const fetchDetail = async (): Promise<void> => {
    const target = props.container;
    if (!props.open || !target) {
        return;
    }
    const containerKey = target.id || target.name;
    if (!containerKey) {
        return;
    }

    const seq = ++requestSeq;
    loading.value = true;
    errorMessage.value = '';

    try {
        const result = await inspectDockerContainer({
            hostAlias: props.hostAlias,
            containerId: containerKey,
            passphrase: workspaceStore.getHostPassphrase(props.hostAlias),
        });
        if (seq !== requestSeq || !props.open) {
            return;
        }
        detail.value = result;
    } catch (error) {
        if (seq !== requestSeq || !props.open) {
            return;
        }
        const parsed = parseErrorPayload(error);
        errorMessage.value = parsed.message || '获取容器详情失败';
    } finally {
        if (seq === requestSeq) {
            loading.value = false;
        }
    }
};

const handleUpdateShow = (nextOpen: boolean): void => {
    if (!nextOpen) {
        emit('close');
    }
};

const handleClose = (): void => {
    emit('close');
};

const handleRefresh = (): void => {
    if (loading.value) {
        return;
    }
    void fetchDetail();
};

const copyText = async (key: string, text: string, label: string): Promise<void> => {
    if (!text) {
        return;
    }
    try {
        await navigator.clipboard.writeText(text);
        copiedKey.value = key;
        if (copiedTimer) {
            clearTimeout(copiedTimer);
        }
        copiedTimer = setTimeout(() => {
            copiedKey.value = '';
            copiedTimer = null;
        }, COPY_FEEDBACK_MS);
        workspaceStore.showToast(`已复制${label}`, ToastTone.Success);
    } catch {
        workspaceStore.showToast('复制到剪贴板失败', ToastTone.Info);
    }
};

watch(
    () => [props.open, props.hostAlias, props.container?.id ?? '', props.container?.name ?? ''] as const,
    ([open, nextHost, nextId, nextName], prev) => {
        if (!open) {
            requestSeq += 1;
            loading.value = false;
            return;
        }

        const prevHost = prev?.[1] ?? '';
        const prevId = prev?.[2] ?? '';
        const prevName = prev?.[3] ?? '';
        const targetChanged =
            !prev?.[0] || nextHost !== prevHost || nextId !== prevId || nextName !== prevName;

        if (targetChanged) {
            detail.value = null;
            errorMessage.value = '';
            copiedKey.value = '';
            void fetchDetail();
        }
    },
    { immediate: true },
);

onBeforeUnmount(() => {
    requestSeq += 1;
    if (copiedTimer) {
        clearTimeout(copiedTimer);
        copiedTimer = null;
    }
});
</script>

<template>
    <NDrawer
        :show="open && Boolean(container)"
        placement="right"
        :default-width="520"
        :min-width="400"
        :max-width="760"
        resizable
        close-on-esc
        mask-closable
        :native-scrollbar="true"
        :z-index="60"
        @update:show="handleUpdateShow"
    >
        <NDrawerContent
            v-if="container"
            header-class="docker-drawer-header"
            :native-scrollbar="true"
        >
            <template #header>
                <div class="drawer-head">
                    <div class="drawer-head__top">
                        <div class="drawer-head__identity">
                            <Container class="drawer-head__icon" :size="15" :stroke-width="1.9" />
                            <NEllipsis
                                class="drawer-head__title mono"
                                :tooltip="ELLIPSIS_TOOLTIP_OPTS"
                            >
                                {{ containerName }}
                            </NEllipsis>
                            <NTag
                                size="small"
                                :bordered="false"
                                :type="stateBadge.tagType"
                                class="drawer-head__badge"
                            >
                                {{ stateBadge.label }}
                            </NTag>
                        </div>

                        <div class="drawer-head__actions">
                            <NTooltip>
                                <template #trigger>
                                    <NButton
                                        size="tiny"
                                        quaternary
                                        circle
                                        :disabled="loading"
                                        aria-label="刷新容器详情"
                                        @click="handleRefresh"
                                    >
                                        <template #icon>
                                            <RefreshCw
                                                :size="14"
                                                :stroke-width="2"
                                                :class="{ 'ops-spin': loading }"
                                            />
                                        </template>
                                    </NButton>
                                </template>
                                刷新容器详情与实时资源
                            </NTooltip>
                            <NButton
                                size="tiny"
                                quaternary
                                circle
                                aria-label="关闭容器详情"
                                title="关闭容器详情"
                                @click="handleClose"
                            >
                                <template #icon>
                                    <X :size="15" :stroke-width="2" />
                                </template>
                            </NButton>
                        </div>
                    </div>

                    <div class="drawer-head__sub mono tabular-nums">
                        <span class="drawer-head__endpoint">{{ hostEndpoint }}</span>
                        <span class="drawer-head__dot">·</span>
                        <NTooltip :content-style="ELLIPSIS_TOOLTIP_OPTS.contentStyle">
                            <template #trigger>
                                <button
                                    type="button"
                                    class="inline-copy mono"
                                    aria-label="复制完整容器 ID"
                                    @click="copyText('header-id', detail?.id || container.id, '容器 ID')"
                                >
                                    <span>{{ containerShortId }}</span>
                                    <Check v-if="copiedKey === 'header-id'" :size="11" :stroke-width="2.2" />
                                    <Copy v-else :size="11" :stroke-width="1.9" />
                                </button>
                            </template>
                            <span class="mono">点击复制完整 ID：{{ detail?.id || container.id }}</span>
                        </NTooltip>
                        <template v-if="detail?.fetchedAtMs">
                            <span class="drawer-head__dot">·</span>
                            <NTooltip>
                                <template #trigger>
                                    <span>{{ formatClockTime(detail.fetchedAtMs) }}</span>
                                </template>
                                最近采集时间
                            </NTooltip>
                        </template>
                    </div>
                </div>
            </template>

            <div class="detail-body">
                <!-- 首次加载态 -->
                <div v-if="loading && !detail" class="detail-loading">
                    <NSpin size="small" />
                    <span>正在通过复用 SSH 连接拉取容器配置与实时资源...</span>
                </div>

                <!-- 拉取失败态 -->
                <NAlert
                    v-if="errorMessage"
                    type="error"
                    title="无法获取容器详情"
                    :bordered="true"
                >
                    <div class="detail-alert-row">
                        <span>{{ errorMessage }}</span>
                        <NButton
                            size="tiny"
                            secondary
                            type="error"
                            :disabled="loading"
                            @click="handleRefresh"
                        >
                            <template #icon>
                                <RotateCw :size="12" :stroke-width="2" />
                            </template>
                            重试
                        </NButton>
                    </div>
                </NAlert>

                <template v-if="detail">
                    <!-- 1. 实时资源占用 -->
                    <section class="detail-section">
                        <header class="detail-section__head">
                            <div class="detail-section__title">
                                <Activity :size="14" :stroke-width="1.9" />
                                <span>实时资源占用</span>
                            </div>
                            <span v-if="detail.stats" class="detail-section__hint mono tabular-nums">
                                PIDs {{ detail.stats.pids || '--' }}
                            </span>
                        </header>

                        <div v-if="detail.stats" class="stats-grid">
                            <div class="stat-tile">
                                <div class="stat-tile__top">
                                    <span class="stat-tile__label">CPU</span>
                                    <span
                                        class="stat-tile__val mono tabular-nums"
                                        :class="getUsageToneClass(detail.stats.cpuPercent)"
                                    >
                                        {{ detail.stats.cpuPercentText || '0.00%' }}
                                    </span>
                                </div>
                                <NProgress
                                    type="line"
                                    :percentage="clampPercent(detail.stats.cpuPercent)"
                                    :status="getProgressStatus(detail.stats.cpuPercent)"
                                    :show-indicator="false"
                                    :height="5"
                                    :border-radius="4"
                                />
                            </div>

                            <div class="stat-tile">
                                <div class="stat-tile__top">
                                    <span class="stat-tile__label">内存</span>
                                    <span
                                        class="stat-tile__val mono tabular-nums"
                                        :class="getUsageToneClass(detail.stats.memPercent)"
                                    >
                                        {{ detail.stats.memPercentText || '0.00%' }}
                                    </span>
                                </div>
                                <NProgress
                                    type="line"
                                    :percentage="clampPercent(detail.stats.memPercent)"
                                    :status="getProgressStatus(detail.stats.memPercent)"
                                    :show-indicator="false"
                                    :height="5"
                                    :border-radius="4"
                                />
                                <NEllipsis class="stat-tile__sub mono tabular-nums" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                    {{ detail.stats.memUsage || '--' }}
                                </NEllipsis>
                            </div>

                            <div class="stat-tile">
                                <span class="stat-tile__label">网络 I/O（收 / 发）</span>
                                <NEllipsis class="stat-tile__sub-strong mono tabular-nums" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                    {{ detail.stats.netIo || '--' }}
                                </NEllipsis>
                            </div>

                            <div class="stat-tile">
                                <span class="stat-tile__label">块设备 I/O（读 / 写）</span>
                                <NEllipsis class="stat-tile__sub-strong mono tabular-nums" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                    {{ detail.stats.blockIo || '--' }}
                                </NEllipsis>
                            </div>
                        </div>

                        <div v-else class="detail-empty">
                            {{ detail.running ? '暂未采集到实时资源统计' : '容器当前未运行，无实时资源占用' }}
                        </div>
                    </section>

                    <!-- 2. 健康检查（仅配置了 Healthcheck 时展示） -->
                    <section v-if="detail.health && healthBadge" class="detail-section">
                        <header class="detail-section__head">
                            <div class="detail-section__title">
                                <HeartPulse :size="14" :stroke-width="1.9" />
                                <span>健康检查</span>
                            </div>
                            <NTag size="small" :bordered="false" :type="healthBadge.tagType">
                                {{ healthBadge.label }}
                            </NTag>
                        </header>

                        <NDescriptions bordered size="small" label-placement="left" :column="1">
                            <NDescriptionsItem label="连续失败次数">
                                <span class="mono tabular-nums">{{ detail.health.failingStreak }}</span>
                            </NDescriptionsItem>
                            <NDescriptionsItem v-if="detail.health.lastCheckedAt" label="最近检测时间">
                                <span class="mono tabular-nums">{{ formatIsoDateTime(detail.health.lastCheckedAt) }}</span>
                            </NDescriptionsItem>
                            <NDescriptionsItem v-if="detail.health.lastExitCode !== null" label="最近退出码">
                                <span class="mono tabular-nums">{{ detail.health.lastExitCode }}</span>
                            </NDescriptionsItem>
                        </NDescriptions>

                        <pre v-if="detail.health.lastOutput" class="health-output mono">{{ detail.health.lastOutput }}</pre>
                    </section>

                    <!-- 3. 基础与启动配置 -->
                    <section class="detail-section">
                        <header class="detail-section__head">
                            <div class="detail-section__title">
                                <Info :size="14" :stroke-width="1.9" />
                                <span>基础配置</span>
                            </div>
                            <span v-if="detail.platform" class="detail-section__hint mono">
                                {{ detail.platform }}
                            </span>
                        </header>

                        <NDescriptions
                            bordered
                            size="small"
                            label-placement="left"
                            :column="1"
                            label-style="width: 92px; white-space: nowrap;"
                            content-style="min-width: 0; max-width: 0;"
                        >
                            <NDescriptionsItem label="镜像">
                                <div class="desc-inline-row">
                                    <NEllipsis class="desc-ellipsis mono" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                        {{ containerImage }}
                                    </NEllipsis>
                                    <button
                                        type="button"
                                        class="inline-copy"
                                        title="复制镜像名"
                                        aria-label="复制镜像名"
                                        @click="copyText('image', containerImage, '镜像名')"
                                    >
                                        <Check v-if="copiedKey === 'image'" :size="11" :stroke-width="2.2" />
                                        <Copy v-else :size="11" :stroke-width="1.9" />
                                    </button>
                                </div>
                            </NDescriptionsItem>

                            <NDescriptionsItem v-if="detail.composeProject || detail.composeService" label="Compose">
                                <NEllipsis class="desc-ellipsis mono" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                    {{ [detail.composeProject, detail.composeService].filter(Boolean).join(' / ') }}
                                </NEllipsis>
                            </NDescriptionsItem>

                            <NDescriptionsItem label="重启策略">
                                <span class="mono tabular-nums">
                                    {{ detail.restartPolicy }}（已重启 {{ detail.restartCount }} 次）
                                </span>
                            </NDescriptionsItem>

                            <NDescriptionsItem label="进程与状态">
                                <span class="mono tabular-nums">
                                    PID {{ detail.pid > 0 ? detail.pid : '--' }} · Exit {{ detail.exitCode }}
                                    <template v-if="detail.oomKilled"> · OOMKilled</template>
                                </span>
                            </NDescriptionsItem>

                            <NDescriptionsItem label="创建时间">
                                <span class="mono tabular-nums">{{ formatIsoDateTime(detail.createdAt) }}</span>
                            </NDescriptionsItem>

                            <NDescriptionsItem v-if="detail.startedAt" label="启动时间">
                                <span class="mono tabular-nums">{{ formatIsoDateTime(detail.startedAt) }}</span>
                            </NDescriptionsItem>

                            <NDescriptionsItem v-if="!detail.running && detail.finishedAt" label="停止时间">
                                <span class="mono tabular-nums">{{ formatIsoDateTime(detail.finishedAt) }}</span>
                            </NDescriptionsItem>

                            <NDescriptionsItem v-if="detail.workingDir" label="工作目录">
                                <NEllipsis class="desc-ellipsis mono" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                    {{ detail.workingDir }}
                                </NEllipsis>
                            </NDescriptionsItem>

                            <NDescriptionsItem v-if="detail.command" label="启动命令">
                                <div class="desc-inline-row desc-inline-row--top">
                                    <NEllipsis
                                        class="desc-ellipsis mono"
                                        :line-clamp="2"
                                        :tooltip="ELLIPSIS_TOOLTIP_OPTS"
                                    >
                                        {{ detail.command }}
                                    </NEllipsis>
                                    <button
                                        type="button"
                                        class="inline-copy"
                                        title="复制启动命令"
                                        aria-label="复制启动命令"
                                        @click="copyText('start-cmd', detail.command, '启动命令')"
                                    >
                                        <Check v-if="copiedKey === 'start-cmd'" :size="11" :stroke-width="2.2" />
                                        <Copy v-else :size="11" :stroke-width="1.9" />
                                    </button>
                                </div>
                            </NDescriptionsItem>
                        </NDescriptions>
                    </section>

                    <!-- 4. 端口映射 -->
                    <section class="detail-section">
                        <header class="detail-section__head">
                            <div class="detail-section__title">
                                <Network :size="14" :stroke-width="1.9" />
                                <span>端口映射</span>
                            </div>
                            <span class="detail-section__hint tabular-nums">
                                {{ detail.ports.length }} 项
                            </span>
                        </header>

                        <div v-if="detail.ports.length === 0" class="detail-empty">
                            未声明端口映射或暴露端口
                        </div>

                        <div v-else class="port-list">
                            <div
                                v-for="(binding, idx) in detail.ports"
                                :key="`${binding.containerPort}-${binding.hostIp}-${binding.hostPort}-${idx}`"
                                class="port-row mono tabular-nums"
                                :class="{ 'is-exposed-only': !binding.hostPort }"
                            >
                                <span class="port-row__host">{{ formatHostEndpoint(binding) }}</span>
                                <ArrowRight class="port-row__arrow" :size="12" :stroke-width="2" />
                                <span class="port-row__container">{{ binding.containerPort }}</span>
                            </div>
                        </div>
                    </section>

                    <!-- 5. 数据卷挂载 -->
                    <section class="detail-section">
                        <header class="detail-section__head">
                            <div class="detail-section__title">
                                <FolderGit2 :size="14" :stroke-width="1.9" />
                                <span>数据卷与挂载</span>
                            </div>
                            <span class="detail-section__hint tabular-nums">
                                {{ detail.mounts.length }} 项
                            </span>
                        </header>

                        <div v-if="detail.mounts.length === 0" class="detail-empty">
                            无数据卷或目录挂载
                        </div>

                        <div v-else class="mount-list">
                            <div
                                v-for="(mount, idx) in detail.mounts"
                                :key="`${mount.destination}-${idx}`"
                                class="mount-row"
                            >
                                <div class="mount-row__tags">
                                    <NTag size="tiny" :bordered="false">
                                        <span class="mono">{{ (mount.mountType || 'bind').toUpperCase() }}</span>
                                    </NTag>
                                    <NTag size="tiny" :bordered="false" :type="mount.rw ? 'success' : 'warning'">
                                        <span class="mono">{{ mount.rw ? 'RW' : 'RO' }}</span>
                                    </NTag>
                                    <button
                                        v-if="mount.source"
                                        type="button"
                                        class="inline-copy mount-row__copy"
                                        title="复制宿主机源路径"
                                        aria-label="复制宿主机源路径"
                                        @click="copyText(`mount-${idx}`, mount.source, '宿主机路径')"
                                    >
                                        <Check v-if="copiedKey === `mount-${idx}`" :size="11" :stroke-width="2.2" />
                                        <Copy v-else :size="11" :stroke-width="1.9" />
                                        <span>{{ copiedKey === `mount-${idx}` ? '已复制' : '复制源路径' }}</span>
                                    </button>
                                </div>
                                <div class="mount-row__path mono">
                                    <span class="mount-row__label">源</span>
                                    <NEllipsis class="mount-row__ellipsis" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                        {{ mount.source || '--' }}
                                    </NEllipsis>
                                </div>
                                <div class="mount-row__path mono">
                                    <span class="mount-row__label">内</span>
                                    <NEllipsis class="mount-row__ellipsis" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                        {{ mount.destination || '--' }}
                                    </NEllipsis>
                                </div>
                            </div>
                        </div>
                    </section>

                    <!-- 6. 网络配置 -->
                    <section class="detail-section">
                        <header class="detail-section__head">
                            <div class="detail-section__title">
                                <Network :size="14" :stroke-width="1.9" />
                                <span>网络信息</span>
                            </div>
                            <div v-if="networkModeDisplay.fullText" class="detail-section__hint-wrap">
                                <NTooltip :content-style="ELLIPSIS_TOOLTIP_OPTS.contentStyle">
                                    <template #trigger>
                                        <button
                                            type="button"
                                            class="mode-pill mono"
                                            aria-label="复制网络模式标识"
                                            @click="copyText('network-mode', networkModeDisplay.fullText, '网络模式')"
                                        >
                                            <span class="mode-pill__prefix">mode:</span>
                                            <span class="mode-pill__val">{{ networkModeDisplay.shortText }}</span>
                                            <Check v-if="copiedKey === 'network-mode'" :size="10" :stroke-width="2.2" />
                                            <Copy v-else-if="networkModeDisplay.isLongHash" :size="10" :stroke-width="1.9" />
                                        </button>
                                    </template>
                                    <span class="mono">NetworkMode: {{ networkModeDisplay.fullText }}（点击复制）</span>
                                </NTooltip>
                            </div>
                        </header>

                        <div v-if="detail.networks.length === 0" class="detail-empty">
                            无独立容器网络信息
                        </div>

                        <div v-else class="network-list">
                            <div
                                v-for="net in detail.networks"
                                :key="net.name"
                                class="network-row"
                            >
                                <div class="network-row__head">
                                    <NEllipsis class="network-row__name mono" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                        {{ net.name }}
                                    </NEllipsis>
                                    <NTooltip v-if="net.ipAddress">
                                        <template #trigger>
                                            <button
                                                type="button"
                                                class="inline-copy mono tabular-nums"
                                                aria-label="复制容器 IP"
                                                @click="copyText(`net-${net.name}`, net.ipAddress, '容器 IP')"
                                            >
                                                <span>{{ net.ipAddress }}</span>
                                                <Check v-if="copiedKey === `net-${net.name}`" :size="11" :stroke-width="2.2" />
                                                <Copy v-else :size="11" :stroke-width="1.9" />
                                            </button>
                                        </template>
                                        点击复制容器 IP
                                    </NTooltip>
                                    <span v-else class="network-row__muted mono">--</span>
                                </div>
                                <div v-if="net.gateway || net.macAddress" class="network-row__meta mono tabular-nums">
                                    <span v-if="net.gateway">GW {{ net.gateway }}</span>
                                    <span v-if="net.macAddress">MAC {{ net.macAddress }}</span>
                                </div>
                            </div>
                        </div>
                    </section>

                    <!-- 7. 常用只读排查命令（一键复制） -->
                    <section v-if="quickCommands.length > 0" class="detail-section">
                        <header class="detail-section__head">
                            <div class="detail-section__title">
                                <Terminal :size="14" :stroke-width="1.9" />
                                <span>常用运维命令</span>
                            </div>
                            <span class="detail-section__hint">点击复制后粘贴到终端</span>
                        </header>

                        <div class="quick-cmd-list">
                            <button
                                v-for="item in quickCommands"
                                :key="item.key"
                                type="button"
                                class="quick-cmd-row"
                                @click="copyText(item.key, item.command, item.label)"
                            >
                                <div class="quick-cmd-row__top">
                                    <span class="quick-cmd-row__label">{{ item.label }}</span>
                                    <span class="quick-cmd-row__action">
                                        <Check v-if="copiedKey === item.key" :size="12" :stroke-width="2.2" />
                                        <Copy v-else :size="12" :stroke-width="1.9" />
                                        <span>{{ copiedKey === item.key ? '已复制' : '复制' }}</span>
                                    </span>
                                </div>
                                <NEllipsis class="quick-cmd-row__code mono" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                                    {{ item.command }}
                                </NEllipsis>
                            </button>
                        </div>
                    </section>
                </template>
            </div>
        </NDrawerContent>
    </NDrawer>
</template>

<style>
.docker-drawer-header > .n-drawer-header__main {
    flex: 1 1 0%;
    width: 100%;
    min-width: 0;
}
</style>

<style scoped>
.drawer-head {
    display: flex;
    flex-direction: column;
    gap: 5px;
    width: 100%;
    min-width: 0;
}

.drawer-head__top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 24px;
    width: 100%;
    min-width: 0;
}

.drawer-head__identity {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex: 1 1 0%;
}

.drawer-head__icon {
    color: var(--accent);
    flex-shrink: 0;
}

.drawer-head__title {
    font-size: 13.5px;
    font-weight: 650;
    line-height: 22px;
    color: var(--text-primary);
    min-width: 0;
    flex: 0 1 auto;
}

.drawer-head__badge {
    flex-shrink: 0;
}

.drawer-head__sub {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    font-size: 11px;
    font-weight: 400;
    color: var(--text-muted);
}

.drawer-head__endpoint {
    color: var(--text-secondary);
}

.drawer-head__dot {
    opacity: 0.55;
}

.drawer-head__actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
}

.detail-body {
    display: flex;
    flex-direction: column;
    gap: 10px;
}

.detail-loading {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 9px;
    padding: 28px 14px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--text-secondary);
}

.detail-alert-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    font-size: 12px;
}

.detail-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 11px 12px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    min-width: 0;
}

.detail-section__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
}

.detail-section__title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
}

.detail-section__hint {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
}

.detail-section__hint-wrap {
    display: flex;
    justify-content: flex-end;
    min-width: 0;
    max-width: 68%;
}

.mode-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    color: var(--text-secondary);
    font-size: 10.5px;
    cursor: pointer;
    transition: border-color var(--transition-fast), color var(--transition-fast), background-color var(--transition-fast);
}

.mode-pill:hover {
    border-color: var(--accent-border);
    background-color: var(--bg-hover);
    color: var(--text-primary);
}

.mode-pill__prefix {
    color: var(--text-muted);
    flex-shrink: 0;
}

.mode-pill__val {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
}

.detail-empty {
    padding: 10px 8px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    text-align: center;
    font-size: 11.5px;
    color: var(--text-muted);
}

.inline-copy {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 5px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-secondary);
    font-size: 10.5px;
    flex-shrink: 0;
    cursor: pointer;
    transition: background-color var(--transition-fast), color var(--transition-fast), border-color var(--transition-fast);
}

.inline-copy:hover {
    background-color: var(--bg-hover);
    border-color: var(--border-subtle);
    color: var(--text-primary);
}

.inline-copy:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
}

.stats-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 7px;
}

.stat-tile {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 8px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    min-width: 0;
}

.stat-tile__top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
}

.stat-tile__label {
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
}

.stat-tile__val {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text-primary);
}

.stat-tile__val.is-warn {
    color: var(--status-warn);
}

.stat-tile__val.is-danger {
    color: var(--status-danger);
}

.stat-tile__sub {
    font-size: 10.5px;
    color: var(--text-secondary);
    max-width: 100%;
}

.stat-tile__sub-strong {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    max-width: 100%;
}

.desc-inline-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    min-width: 0;
}

.desc-inline-row--top {
    align-items: flex-start;
}

.desc-ellipsis {
    min-width: 0;
    max-width: 100%;
    flex: 1 1 auto;
}

.health-output {
    margin: 0;
    padding: 7px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-input);
    border: 1px solid var(--border-faint);
    color: var(--text-secondary);
    font-size: 11px;
    line-height: 1.45;
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 120px;
    overflow-y: auto;
}

.port-list,
.mount-list,
.network-list,
.quick-cmd-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
}

.port-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    font-size: 11.5px;
}

.port-row__host {
    color: var(--text-primary);
    font-weight: 600;
}

.port-row.is-exposed-only .port-row__host {
    color: var(--text-muted);
    font-weight: 500;
}

.port-row__arrow {
    color: var(--text-muted);
    flex-shrink: 0;
}

.port-row__container {
    color: var(--accent);
    font-weight: 600;
}

.port-row.is-exposed-only .port-row__container {
    color: var(--text-secondary);
}

.mount-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 7px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    min-width: 0;
}

.mount-row__tags {
    display: flex;
    align-items: center;
    gap: 5px;
}

.mount-row__copy {
    margin-left: auto;
}

.mount-row__path {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    line-height: 1.45;
    color: var(--text-primary);
    min-width: 0;
}

.mount-row__label {
    font-size: 10px;
    color: var(--text-muted);
    flex-shrink: 0;
}

.mount-row__ellipsis {
    min-width: 0;
    flex: 1 1 auto;
    max-width: 100%;
}

.network-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 7px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
    min-width: 0;
}

.network-row__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
}

.network-row__name {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    min-width: 0;
    flex: 1 1 auto;
}

.network-row__muted {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
}

.network-row__meta {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    font-size: 10.5px;
    color: var(--text-muted);
}

.quick-cmd-row {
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
    min-width: 0;
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
}

.quick-cmd-row:hover {
    border-color: var(--accent-border);
    background-color: var(--bg-hover);
}

.quick-cmd-row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
}

.quick-cmd-row__top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.quick-cmd-row__label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
}

.quick-cmd-row__action {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 10.5px;
    color: var(--accent);
    flex-shrink: 0;
}

.quick-cmd-row__code {
    font-size: 11px;
    color: var(--text-primary);
    max-width: 100%;
}
</style>
