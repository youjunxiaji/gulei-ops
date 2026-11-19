<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { SparklinePoint } from '../types/ui';
import { formatClockTime } from '../utils/format';

interface Props {
    points: SparklinePoint[];
    maxValue?: number;
    unit?: string;
    accentColor?: string;
    dangerThreshold?: number;
    height?: number;
}

const props = withDefaults(defineProps<Props>(), {
    maxValue: 100,
    unit: '%',
    accentColor: 'var(--accent)',
    dangerThreshold: 85,
    height: 76,
});

const containerRef = ref<HTMLElement | null>(null);
const svgWidth = ref<number>(280);
const hoverIndex = ref<number | null>(null);

const gradientId = `spark-grad-${Math.random().toString(36).slice(2, 10)}`;

let resizeObserver: ResizeObserver | null = null;

const PAD_LEFT = 4;
const PAD_RIGHT = 4;
const PAD_TOP = 8;
const PAD_BOTTOM = 18;

const plotWidth = computed(() => Math.max(20, svgWidth.value - PAD_LEFT - PAD_RIGHT));
const plotHeight = computed(() => Math.max(16, props.height - PAD_TOP - PAD_BOTTOM));
const baselineY = computed(() => PAD_TOP + plotHeight.value);

const effectiveMax = computed(() => {
    const peak = props.points.reduce((max, pt) => (pt.value > max ? pt.value : max), 0);
    return Math.max(props.maxValue, peak, 1);
});

const latestPoint = computed<SparklinePoint | null>(() =>
    props.points.length > 0 ? props.points[props.points.length - 1] : null,
);

const isDanger = computed(() =>
    latestPoint.value !== null && latestPoint.value.value >= props.dangerThreshold,
);

const activeStrokeColor = computed(() =>
    isDanger.value ? 'var(--status-danger)' : props.accentColor,
);

interface PlotCoord {
    x: number;
    y: number;
    point: SparklinePoint;
}

const coords = computed<PlotCoord[]>(() => {
    const count = props.points.length;
    if (count === 0) {
        return [];
    }
    const maxVal = effectiveMax.value;
    return props.points.map((point, index) => {
        const clamped = Math.max(0, Math.min(maxVal, point.value));
        const x =
            count === 1
                ? PAD_LEFT + plotWidth.value
                : PAD_LEFT + (index / (count - 1)) * plotWidth.value;
        const y = PAD_TOP + plotHeight.value - (clamped / maxVal) * plotHeight.value;
        return { x, y, point };
    });
});

// 使用单调平缓的贝塞尔控制点构造曲线，避免超调越界
const linePath = computed<string>(() => {
    const list = coords.value;
    if (list.length === 0) {
        return '';
    }
    if (list.length === 1) {
        const only = list[0];
        return `M ${PAD_LEFT.toFixed(1)} ${only.y.toFixed(1)} L ${only.x.toFixed(1)} ${only.y.toFixed(1)}`;
    }
    let path = `M ${list[0].x.toFixed(1)} ${list[0].y.toFixed(1)}`;
    for (let i = 0; i < list.length - 1; i += 1) {
        const current = list[i];
        const next = list[i + 1];
        const midX = (current.x + next.x) / 2;
        path += ` C ${midX.toFixed(1)} ${current.y.toFixed(1)}, ${midX.toFixed(1)} ${next.y.toFixed(1)}, ${next.x.toFixed(1)} ${next.y.toFixed(1)}`;
    }
    return path;
});

const areaPath = computed<string>(() => {
    const list = coords.value;
    if (list.length === 0) {
        return '';
    }
    const base = baselineY.value.toFixed(1);
    if (list.length === 1) {
        const only = list[0];
        return `M ${PAD_LEFT.toFixed(1)} ${base} L ${PAD_LEFT.toFixed(1)} ${only.y.toFixed(1)} L ${only.x.toFixed(1)} ${only.y.toFixed(1)} L ${only.x.toFixed(1)} ${base} Z`;
    }
    const first = list[0];
    const last = list[list.length - 1];
    return `${linePath.value} L ${last.x.toFixed(1)} ${base} L ${first.x.toFixed(1)} ${base} Z`;
});

const referenceLines = computed(() => [
    { ratio: 0, y: PAD_TOP },
    { ratio: 0.5, y: PAD_TOP + plotHeight.value * 0.5 },
    { ratio: 1, y: baselineY.value },
]);

const timeTicks = computed(() => {
    const list = props.points;
    if (list.length === 0) {
        return { start: '--:--:--', mid: '', end: '--:--:--' };
    }
    if (list.length === 1) {
        return { start: '', mid: '', end: formatClockTime(list[0].timestampMs) };
    }
    const midIdx = Math.floor((list.length - 1) / 2);
    return {
        start: formatClockTime(list[0].timestampMs),
        mid: list.length >= 3 ? formatClockTime(list[midIdx].timestampMs) : '',
        end: formatClockTime(list[list.length - 1].timestampMs),
    };
});

const hoveredCoord = computed<PlotCoord | null>(() => {
    if (hoverIndex.value === null) {
        return null;
    }
    return coords.value[hoverIndex.value] ?? null;
});

const handleMouseMove = (event: MouseEvent): void => {
    const list = coords.value;
    const el = containerRef.value;
    if (!el || list.length === 0) {
        hoverIndex.value = null;
        return;
    }
    const rect = el.getBoundingClientRect();
    const localX = event.clientX - rect.left;

    let closestIdx = 0;
    let minDistance = Infinity;
    for (let i = 0; i < list.length; i += 1) {
        const dist = Math.abs(list[i].x - localX);
        if (dist < minDistance) {
            minDistance = dist;
            closestIdx = i;
        }
    }
    hoverIndex.value = closestIdx;
};

const handleMouseLeave = (): void => {
    hoverIndex.value = null;
};

const formatValueText = (value: number): string =>
    `${value.toFixed(1)}${props.unit}`;

onMounted(() => {
    const el = containerRef.value;
    if (!el) {
        return;
    }
    const updateWidth = (): void => {
        const measured = Math.floor(el.clientWidth);
        if (measured > 0) {
            svgWidth.value = measured;
        }
    };
    updateWidth();
    resizeObserver = new ResizeObserver(updateWidth);
    resizeObserver.observe(el);
});

onBeforeUnmount(() => {
    if (resizeObserver) {
        resizeObserver.disconnect();
        resizeObserver = null;
    }
});
</script>

<template>
    <div
        ref="containerRef"
        class="sparkline"
        :style="{ height: `${height}px` }"
        @mousemove="handleMouseMove"
        @mouseleave="handleMouseLeave"
    >
        <div v-if="hoveredCoord" class="sparkline__readout tabular-nums mono">
            <span class="sparkline__readout-time">{{ formatClockTime(hoveredCoord.point.timestampMs) }}</span>
            <span
                class="sparkline__readout-val"
                :class="{ 'is-danger': hoveredCoord.point.value >= dangerThreshold }"
            >
                {{ formatValueText(hoveredCoord.point.value) }}
            </span>
        </div>

        <svg
            class="sparkline__svg"
            :width="svgWidth"
            :height="height"
            :viewBox="`0 0 ${svgWidth} ${height}`"
            role="img"
            aria-label="实时趋势折线图"
        >
            <defs>
                <linearGradient :id="gradientId" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" :stop-color="activeStrokeColor" stop-opacity="0.28" />
                    <stop offset="100%" :stop-color="activeStrokeColor" stop-opacity="0.01" />
                </linearGradient>
            </defs>

            <!-- 水平虚线参考线（0% / 50% / 100%） -->
            <line
                v-for="refLine in referenceLines"
                :key="refLine.ratio"
                :x1="PAD_LEFT"
                :x2="svgWidth - PAD_RIGHT"
                :y1="refLine.y"
                :y2="refLine.y"
                class="sparkline__grid-line"
            />

            <template v-if="coords.length > 0">
                <path :d="areaPath" :fill="`url(#${gradientId})`" />
                <path
                    :d="linePath"
                    fill="none"
                    :stroke="activeStrokeColor"
                    stroke-width="1.75"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                />

                <!-- 最新采样亮点 -->
                <circle
                    v-if="!hoveredCoord && coords.length > 0"
                    :cx="coords[coords.length - 1].x"
                    :cy="coords[coords.length - 1].y"
                    r="2.6"
                    :fill="activeStrokeColor"
                />

                <!-- 鼠标悬停十字准星与数据点 -->
                <g v-if="hoveredCoord">
                    <line
                        :x1="hoveredCoord.x"
                        :x2="hoveredCoord.x"
                        :y1="PAD_TOP"
                        :y2="baselineY"
                        class="sparkline__crosshair"
                    />
                    <circle
                        :cx="hoveredCoord.x"
                        :cy="hoveredCoord.y"
                        r="4.5"
                        :fill="activeStrokeColor"
                        fill-opacity="0.24"
                    />
                    <circle
                        :cx="hoveredCoord.x"
                        :cy="hoveredCoord.y"
                        r="2.8"
                        :fill="activeStrokeColor"
                        stroke="var(--bg-card)"
                        stroke-width="1.2"
                    />
                </g>
            </template>

            <text
                v-else
                :x="svgWidth / 2"
                :y="PAD_TOP + plotHeight / 2 + 4"
                text-anchor="middle"
                class="sparkline__empty-text"
            >
                等待采样...
            </text>

            <!-- 底部时间刻度 -->
            <text
                v-if="timeTicks.start"
                :x="PAD_LEFT"
                :y="height - 3"
                text-anchor="start"
                class="sparkline__tick tabular-nums mono"
            >
                {{ timeTicks.start }}
            </text>
            <text
                v-if="timeTicks.mid"
                :x="svgWidth / 2"
                :y="height - 3"
                text-anchor="middle"
                class="sparkline__tick tabular-nums mono"
            >
                {{ timeTicks.mid }}
            </text>
            <text
                v-if="timeTicks.end"
                :x="svgWidth - PAD_RIGHT"
                :y="height - 3"
                text-anchor="end"
                class="sparkline__tick tabular-nums mono"
            >
                {{ timeTicks.end }}
            </text>
        </svg>
    </div>
</template>

<style scoped>
.sparkline {
    position: relative;
    width: 100%;
    overflow: hidden;
    cursor: crosshair;
}

.sparkline__svg {
    display: block;
    width: 100%;
    height: 100%;
}

.sparkline__grid-line {
    stroke: rgba(148, 163, 184, 0.14);
    stroke-width: 1;
    stroke-dasharray: 2 3;
}

.sparkline__crosshair {
    stroke: rgba(241, 245, 249, 0.36);
    stroke-width: 1;
    stroke-dasharray: 2 2;
}

.sparkline__tick {
    fill: var(--text-muted);
    font-size: 9.5px;
}

.sparkline__empty-text {
    fill: var(--text-muted);
    font-size: 11px;
}

.sparkline__readout {
    position: absolute;
    top: 2px;
    right: 4px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 6px;
    border-radius: var(--radius-xs);
    background-color: rgba(11, 15, 23, 0.88);
    border: 1px solid var(--border-subtle);
    font-size: 10.5px;
    pointer-events: none;
    z-index: 2;
}

.sparkline__readout-time {
    color: var(--text-secondary);
}

.sparkline__readout-val {
    color: var(--accent);
    font-weight: 600;
}

.sparkline__readout-val.is-danger {
    color: var(--status-danger);
}
</style>
