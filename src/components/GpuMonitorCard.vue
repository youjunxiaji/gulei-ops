<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { NEllipsis, NTag, NTooltip, type PopoverProps } from 'naive-ui';
import { ChevronDown, ChevronUp, Fan, Gpu, Thermometer, Zap } from '@lucide/vue';
import { GpuDeviceMetric, GpuOverview, GpuProcessMetric } from '../types/ops';
import { formatGiBValue, formatStorageBytes } from '../utils/format';

interface Props {
    overview: GpuOverview;
    hostAlias: string;
}

const props = defineProps<Props>();

const DEFAULT_VISIBLE_PROCESSES = 4;
const USAGE_WARN_THRESHOLD = 70;
const USAGE_DANGER_THRESHOLD = 85;
const TEMP_WARN_C = 72;
const TEMP_DANGER_C = 82;
const POWER_WARN_RATIO = 0.8;
const POWER_DANGER_RATIO = 0.9;
const BYTES_PER_MIB = 1024 * 1024;

const ELLIPSIS_TOOLTIP_OPTS: PopoverProps = {
    contentStyle: {
        maxWidth: '420px',
        wordBreak: 'break-all',
    },
};

const expandedGpuKeys = ref<Record<string, boolean>>({});

const gpus = computed<GpuDeviceMetric[]>(() => props.overview.gpus);

const totalProcessCount = computed<number>(() =>
    gpus.value.reduce((sum, gpu) => sum + gpu.processes.length, 0),
);

const headerSummaryText = computed<string>(() => {
    const gpuCount = gpus.value.length;
    if (totalProcessCount.value > 0) {
        return `${gpuCount} 卡 · ${totalProcessCount.value} 进程`;
    }
    return `${gpuCount} 张显卡`;
});

const getGpuKey = (gpu: GpuDeviceMetric): string => gpu.uuid || `gpu-${gpu.index}`;

const isGpuExpanded = (gpu: GpuDeviceMetric): boolean => Boolean(expandedGpuKeys.value[getGpuKey(gpu)]);

const toggleGpuProcesses = (gpu: GpuDeviceMetric): void => {
    const key = getGpuKey(gpu);
    expandedGpuKeys.value = {
        ...expandedGpuKeys.value,
        [key]: !expandedGpuKeys.value[key],
    };
};

const getVisibleProcesses = (gpu: GpuDeviceMetric): GpuProcessMetric[] => {
    if (isGpuExpanded(gpu) || gpu.processes.length <= DEFAULT_VISIBLE_PROCESSES) {
        return gpu.processes;
    }
    return gpu.processes.slice(0, DEFAULT_VISIBLE_PROCESSES);
};

const getUsageToneClass = (percent: number | null): string => {
    if (percent === null || !Number.isFinite(percent)) {
        return '';
    }
    if (percent >= USAGE_DANGER_THRESHOLD) {
        return 'is-danger';
    }
    if (percent >= USAGE_WARN_THRESHOLD) {
        return 'is-warn';
    }
    return '';
};

const getTempToneClass = (tempC: number | null): string => {
    if (tempC === null || !Number.isFinite(tempC)) {
        return '';
    }
    if (tempC >= TEMP_DANGER_C) {
        return 'is-danger';
    }
    if (tempC >= TEMP_WARN_C) {
        return 'is-warn';
    }
    return '';
};

const getPowerToneClass = (draw: number | null, limit: number | null): string => {
    if (draw === null || limit === null || !Number.isFinite(draw) || !Number.isFinite(limit) || limit <= 0) {
        return '';
    }
    const ratio = draw / limit;
    if (ratio >= POWER_DANGER_RATIO) {
        return 'is-danger';
    }
    if (ratio >= POWER_WARN_RATIO) {
        return 'is-warn';
    }
    return '';
};

const clampBarWidth = (percent: number | null): string => {
    if (percent === null || !Number.isFinite(percent)) {
        return '0%';
    }
    return `${Math.min(100, Math.max(0, percent))}%`;
};

const formatPowerText = (draw: number | null, limit: number | null): string => {
    if (draw === null) {
        return '--';
    }
    const drawText = `${Math.round(draw)}`;
    if (limit !== null && limit > 0) {
        return `${drawText} / ${Math.round(limit)} W`;
    }
    return `${drawText} W`;
};

const formatMemQuota = (usedBytes: number | null, totalBytes: number | null): string => {
    if (usedBytes === null || totalBytes === null || totalBytes <= 0) {
        return '-- / -- GiB';
    }
    return `${formatGiBValue(usedBytes)} / ${formatGiBValue(totalBytes)} GiB`;
};

const formatProcessShortName = (process: GpuProcessMetric): string => {
    const raw = process.processName.trim();
    if (!raw) {
        return '未知进程';
    }
    const normalized = raw.replace(/\/+$/, '');
    const slashIdx = normalized.lastIndexOf('/');
    if (slashIdx >= 0 && slashIdx < normalized.length - 1) {
        return normalized.slice(slashIdx + 1);
    }
    return normalized;
};

const formatProcessMemory = (usedBytes: number | null): string => {
    if (usedBytes === null || !Number.isFinite(usedBytes)) {
        return '--';
    }
    return formatStorageBytes(usedBytes);
};

const formatProcessMemoryDetail = (
    usedBytes: number | null,
    totalBytes: number | null,
): string => {
    if (usedBytes === null || !Number.isFinite(usedBytes)) {
        return '不可用';
    }
    const mib = Math.round(usedBytes / BYTES_PER_MIB);
    const primary = formatStorageBytes(usedBytes);
    if (totalBytes !== null && totalBytes > 0) {
        const share = ((usedBytes / totalBytes) * 100).toFixed(1);
        return `${primary}（${mib} MiB · ${share}%）`;
    }
    return `${primary}（${mib} MiB）`;
};

watch(
    () => props.hostAlias,
    () => {
        expandedGpuKeys.value = {};
    },
);
</script>

<template>
    <article class="metric-card">
        <div class="metric-card__head">
            <div class="metric-card__label">
                <Gpu :size="14" :stroke-width="1.9" />
                <span>GPU 状态</span>
                <span
                    v-if="overview.driverVersion"
                    class="metric-card__chip mono tabular-nums"
                    :title="`NVIDIA 驱动版本 ${overview.driverVersion}`"
                >
                    驱动 {{ overview.driverVersion }}
                </span>
            </div>
            <span class="metric-card__count mono tabular-nums">
                {{ headerSummaryText }}
            </span>
        </div>

        <div class="gpu-list">
            <div
                v-for="gpu in gpus"
                :key="getGpuKey(gpu)"
                class="gpu-card"
            >
                <!-- 卡序号、型号与性能档位 -->
                <div class="gpu-card__head">
                    <div class="gpu-card__identity">
                        <span class="gpu-card__index mono tabular-nums">GPU {{ gpu.index }}</span>
                        <NEllipsis class="gpu-card__name mono" :tooltip="ELLIPSIS_TOOLTIP_OPTS">
                            {{ gpu.name }}
                        </NEllipsis>
                    </div>
                    <span
                        v-if="gpu.pstate"
                        class="gpu-card__pstate mono tabular-nums"
                        :title="`性能状态 ${gpu.pstate}`"
                    >
                        {{ gpu.pstate }}
                    </span>
                </div>

                <!-- GPU 核心算力利用率 -->
                <div class="gpu-metric">
                    <div class="gpu-metric__row">
                        <span class="gpu-metric__label">
                            <span>算力</span>
                            <span
                                v-if="gpu.memUtilizationPercent !== null"
                                class="gpu-metric__hint mono tabular-nums"
                                title="显存控制器带宽利用率"
                            >
                                带宽 {{ gpu.memUtilizationPercent.toFixed(0) }}%
                            </span>
                        </span>
                        <span
                            class="gpu-metric__pct mono tabular-nums"
                            :class="getUsageToneClass(gpu.utilizationPercent)"
                        >
                            {{ gpu.utilizationPercent !== null ? `${gpu.utilizationPercent.toFixed(0)}%` : '--' }}
                        </span>
                    </div>
                    <div class="gpu-bar" aria-hidden="true">
                        <div
                            class="gpu-bar__fill"
                            :class="getUsageToneClass(gpu.utilizationPercent)"
                            :style="{ width: clampBarWidth(gpu.utilizationPercent) }"
                        />
                    </div>
                </div>

                <!-- 显存占用 -->
                <div class="gpu-metric">
                    <div class="gpu-metric__row">
                        <span class="gpu-metric__label">
                            <span>显存</span>
                            <span class="gpu-metric__quota mono tabular-nums">
                                {{ formatMemQuota(gpu.memUsedBytes, gpu.memTotalBytes) }}
                            </span>
                        </span>
                        <span
                            class="gpu-metric__pct mono tabular-nums"
                            :class="getUsageToneClass(gpu.memUsagePercent)"
                        >
                            {{ gpu.memUsagePercent !== null ? `${gpu.memUsagePercent.toFixed(1)}%` : '--' }}
                        </span>
                    </div>
                    <div class="gpu-bar" aria-hidden="true">
                        <div
                            class="gpu-bar__fill is-vram"
                            :class="getUsageToneClass(gpu.memUsagePercent)"
                            :style="{ width: clampBarWidth(gpu.memUsagePercent) }"
                        />
                    </div>
                </div>

                <!-- 温度、功耗与风扇遥测 -->
                <div class="gpu-telemetry mono tabular-nums">
                    <div class="gpu-telemetry__item" title="GPU 核心温度">
                        <Thermometer
                            class="gpu-telemetry__icon"
                            :class="getTempToneClass(gpu.temperatureC)"
                            :size="11"
                            :stroke-width="2"
                            aria-hidden="true"
                        />
                        <span
                            class="gpu-telemetry__val"
                            :class="getTempToneClass(gpu.temperatureC)"
                        >
                            {{ gpu.temperatureC !== null ? `${Math.round(gpu.temperatureC)}°C` : '--' }}
                        </span>
                    </div>

                    <div class="gpu-telemetry__item gpu-telemetry__item--power" title="实时功耗 / 功耗上限">
                        <Zap
                            class="gpu-telemetry__icon"
                            :class="getPowerToneClass(gpu.powerDrawWatts, gpu.powerLimitWatts)"
                            :size="11"
                            :stroke-width="2"
                            aria-hidden="true"
                        />
                        <span
                            class="gpu-telemetry__val"
                            :class="getPowerToneClass(gpu.powerDrawWatts, gpu.powerLimitWatts)"
                        >
                            {{ formatPowerText(gpu.powerDrawWatts, gpu.powerLimitWatts) }}
                        </span>
                    </div>

                    <div
                        v-if="gpu.fanSpeedPercent !== null"
                        class="gpu-telemetry__item"
                        title="风扇转速"
                    >
                        <Fan
                            class="gpu-telemetry__icon"
                            :size="11"
                            :stroke-width="2"
                            aria-hidden="true"
                        />
                        <span class="gpu-telemetry__val">
                            {{ `${Math.round(gpu.fanSpeedPercent)}%` }}
                        </span>
                    </div>
                </div>

                <!-- 显存占用进程 -->
                <div class="gpu-procs">
                    <div class="gpu-procs__head">
                        <span class="gpu-procs__title">显存进程</span>
                        <span class="gpu-procs__count mono tabular-nums">
                            {{ gpu.processes.length }}
                        </span>
                    </div>

                    <div v-if="gpu.processes.length === 0" class="gpu-procs__empty">
                        当前无显存占用进程
                    </div>

                    <div v-else class="gpu-procs__list">
                        <NTooltip
                            v-for="proc in getVisibleProcesses(gpu)"
                            :key="`${gpu.index}-${proc.pid}`"
                            placement="bottom"
                            :delay="180"
                            :style="{ maxWidth: '380px' }"
                        >
                            <template #trigger>
                                <div
                                    class="gpu-proc-row"
                                    tabindex="0"
                                    :aria-label="`GPU ${gpu.index} 进程 ${formatProcessShortName(proc)} PID ${proc.pid}，显存 ${formatProcessMemory(proc.usedMemBytes)}`"
                                >
                                    <div class="gpu-proc-row__left">
                                        <span class="gpu-proc-row__name mono">
                                            {{ formatProcessShortName(proc) }}
                                        </span>
                                        <span class="gpu-proc-row__meta mono tabular-nums">
                                            <template v-if="proc.user">{{ proc.user }} · </template>#{{ proc.pid }}
                                        </span>
                                    </div>
                                    <span class="gpu-proc-row__mem mono tabular-nums">
                                        {{ formatProcessMemory(proc.usedMemBytes) }}
                                    </span>
                                </div>
                            </template>

                            <div class="gpu-proc-tooltip">
                                <div class="gpu-proc-tooltip__head">
                                    <span class="gpu-proc-tooltip__title mono">
                                        {{ formatProcessShortName(proc) }}
                                    </span>
                                    <NTag size="tiny" :bordered="false" type="info">
                                        PID {{ proc.pid }}
                                    </NTag>
                                </div>
                                <div class="gpu-proc-tooltip__rows">
                                    <div v-if="proc.user" class="gpu-proc-tooltip__row">
                                        <span class="gpu-proc-tooltip__label">用户</span>
                                        <span class="gpu-proc-tooltip__val mono">{{ proc.user }}</span>
                                    </div>
                                    <div class="gpu-proc-tooltip__row">
                                        <span class="gpu-proc-tooltip__label">显存占用</span>
                                        <span class="gpu-proc-tooltip__val mono tabular-nums">
                                            {{ formatProcessMemoryDetail(proc.usedMemBytes, gpu.memTotalBytes) }}
                                        </span>
                                    </div>
                                    <div v-if="proc.command || proc.processName" class="gpu-proc-tooltip__cmd-block">
                                        <span class="gpu-proc-tooltip__label">启动命令</span>
                                        <code class="gpu-proc-tooltip__cmd mono">
                                            {{ proc.command || proc.processName }}
                                        </code>
                                    </div>
                                </div>
                            </div>
                        </NTooltip>

                        <button
                            v-if="gpu.processes.length > DEFAULT_VISIBLE_PROCESSES"
                            type="button"
                            class="gpu-procs__toggle"
                            :aria-label="
                                isGpuExpanded(gpu)
                                    ? `收起 GPU ${gpu.index} 进程列表`
                                    : `展开 GPU ${gpu.index} 全部 ${gpu.processes.length} 个进程`
                            "
                            :title="isGpuExpanded(gpu) ? '收起进程列表' : '查看全部显存进程'"
                            @click="toggleGpuProcesses(gpu)"
                        >
                            <ChevronUp v-if="isGpuExpanded(gpu)" :size="12" :stroke-width="2" />
                            <ChevronDown v-else :size="12" :stroke-width="2" />
                            <span>
                                {{
                                    isGpuExpanded(gpu)
                                        ? '收起进程列表'
                                        : `展开其余 ${gpu.processes.length - DEFAULT_VISIBLE_PROCESSES} 个进程`
                                }}
                            </span>
                        </button>
                    </div>
                </div>
            </div>
        </div>
    </article>
</template>

<style scoped>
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

.metric-card__count {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
}

.gpu-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
}

.gpu-card {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 8px 9px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-surface-muted);
    border: 1px solid var(--border-faint);
}

.gpu-card__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    min-width: 0;
}

.gpu-card__identity {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1 1 auto;
}

.gpu-card__index {
    display: inline-flex;
    align-items: center;
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background-color: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent);
    font-size: 10px;
    font-weight: 700;
    line-height: 1.3;
    white-space: nowrap;
    flex-shrink: 0;
}

.gpu-card__name {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    min-width: 0;
}

.gpu-card__pstate {
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-subtle);
    color: var(--text-muted);
    font-size: 10px;
    font-weight: 600;
    line-height: 1.3;
    white-space: nowrap;
    flex-shrink: 0;
}

.gpu-metric {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.gpu-metric__row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    font-size: 11px;
}

.gpu-metric__label {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
    min-width: 0;
}

.gpu-metric__hint {
    font-size: 10px;
    color: var(--text-muted);
}

.gpu-metric__quota {
    font-size: 10.5px;
    color: var(--text-muted);
}

.gpu-metric__pct {
    font-size: 11.5px;
    font-weight: 700;
    color: var(--text-primary);
    white-space: nowrap;
    flex-shrink: 0;
}

.gpu-metric__pct.is-warn {
    color: var(--status-warn);
}

.gpu-metric__pct.is-danger {
    color: var(--status-danger);
}

.gpu-bar {
    width: 100%;
    height: 4px;
    border-radius: 999px;
    background-color: var(--bg-track);
    overflow: hidden;
}

.gpu-bar__fill {
    height: 100%;
    border-radius: 999px;
    background-color: var(--accent);
    transition: width var(--transition-base), background-color var(--transition-fast);
}

.gpu-bar__fill.is-vram {
    background-color: var(--status-info);
}

.gpu-bar__fill.is-warn {
    background-color: var(--status-warn);
}

.gpu-bar__fill.is-danger {
    background-color: var(--status-danger);
}

.gpu-telemetry {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
}

.gpu-telemetry__item {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    flex: 1 1 0;
    min-width: 68px;
    padding: 3px 6px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-card);
    border: 1px solid var(--border-faint);
    font-size: 10.5px;
    white-space: nowrap;
}

.gpu-telemetry__item--power {
    flex: 1.45 1 0;
    min-width: 96px;
}

.gpu-telemetry__icon {
    color: var(--text-muted);
    flex-shrink: 0;
}

.gpu-telemetry__val {
    color: var(--text-primary);
    font-weight: 600;
}

.gpu-telemetry__icon.is-warn,
.gpu-telemetry__val.is-warn {
    color: var(--status-warn);
}

.gpu-telemetry__icon.is-danger,
.gpu-telemetry__val.is-danger {
    color: var(--status-danger);
}

.gpu-procs {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding-top: 6px;
    border-top: 1px solid var(--border-faint);
}

.gpu-procs__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
}

.gpu-procs__title {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
}

.gpu-procs__count {
    font-size: 10px;
    color: var(--text-muted);
}

.gpu-procs__empty {
    font-size: 10.5px;
    color: var(--text-muted);
    padding: 2px 0;
}

.gpu-procs__list {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.gpu-proc-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 6px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-card);
    border: 1px solid var(--border-faint);
    cursor: default;
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
}

.gpu-proc-row:hover {
    border-color: var(--border-strong);
    background-color: var(--bg-hover);
}

.gpu-proc-row:focus-visible {
    outline: 2px solid var(--accent-border);
    outline-offset: -1px;
}

.gpu-proc-row__left {
    display: flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
    flex: 1 1 auto;
    overflow: hidden;
}

.gpu-proc-row__name {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
}

.gpu-proc-row__meta {
    font-size: 10px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
}

.gpu-proc-row__mem {
    font-size: 11px;
    font-weight: 650;
    color: var(--status-info);
    white-space: nowrap;
    flex-shrink: 0;
}

.gpu-procs__toggle {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    width: 100%;
    padding: 3px 6px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-subtle);
    border: 1px solid transparent;
    color: var(--text-secondary);
    font-size: 10.5px;
    cursor: pointer;
    transition: background-color var(--transition-fast), color var(--transition-fast), border-color var(--transition-fast);
}

.gpu-procs__toggle:hover {
    background-color: var(--bg-hover);
    border-color: var(--border-subtle);
    color: var(--text-primary);
}

.gpu-procs__toggle:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
}

.gpu-proc-tooltip {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 220px;
}

.gpu-proc-tooltip__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-bottom: 5px;
    border-bottom: 1px solid color-mix(in srgb, currentColor 14%, transparent);
}

.gpu-proc-tooltip__title {
    font-size: 11.5px;
    font-weight: 600;
    word-break: break-all;
}

.gpu-proc-tooltip__rows {
    display: flex;
    flex-direction: column;
    gap: 4px;
}

.gpu-proc-tooltip__row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 11px;
    line-height: 1.35;
}

.gpu-proc-tooltip__label {
    opacity: 0.72;
    font-size: 10.5px;
    white-space: nowrap;
    flex-shrink: 0;
}

.gpu-proc-tooltip__val {
    font-weight: 500;
    text-align: right;
    white-space: nowrap;
}

.gpu-proc-tooltip__cmd-block {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding-top: 4px;
    border-top: 1px solid color-mix(in srgb, currentColor 14%, transparent);
}

.gpu-proc-tooltip__cmd {
    font-size: 10.5px;
    line-height: 1.4;
    word-break: break-all;
    white-space: pre-wrap;
    opacity: 0.92;
}
</style>
