<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import uPlot from 'uplot';
import 'uplot/dist/uPlot.min.css';
import { themeStore } from '../stores/themeStore';
import { windowStateStore } from '../stores/windowStateStore';
import { MonitorRefreshOption, SparklinePoint } from '../types/ui';
import { formatClockTime } from '../utils/format';

interface Props {
    points: SparklinePoint[];
    secondaryPoints?: SparklinePoint[];
    maxValue?: number;
    autoScale?: boolean;
    minScaleMax?: number;
    unit?: string;
    accentColor?: string;
    secondaryAccentColor?: string;
    primaryLabel?: string;
    secondaryLabel?: string;
    dangerThreshold?: number | null;
    valueFormatter?: (value: number) => string;
    height?: number;
    sampleIntervalMs?: number;
    paused?: boolean;
    isVisible?: boolean;
}

const props = withDefaults(defineProps<Props>(), {
    secondaryPoints: undefined,
    maxValue: 100,
    autoScale: false,
    minScaleMax: 1024,
    unit: '%',
    accentColor: 'var(--accent)',
    secondaryAccentColor: 'var(--status-info)',
    primaryLabel: '',
    secondaryLabel: '',
    dangerThreshold: 85,
    valueFormatter: undefined,
    height: 76,
    sampleIntervalMs: MonitorRefreshOption.Standard,
    paused: false,
    isVisible: true,
});

interface ChartPalette {
    accent: string;
    accentGlow: string;
    secondaryAccent: string;
    secondaryAccentGlow: string;
    danger: string;
    dangerGlow: string;
    grid: string;
    cardBg: string;
}

interface GradientCacheEntry {
    ctx: CanvasRenderingContext2D;
    top: number;
    bottom: number;
    color: string;
    topAlpha: number;
    bottomAlpha: number;
    gradient: CanvasGradient;
}

interface HoveredInfo {
    timestampMs: number;
    value: number;
    secondaryValue: number | null;
}

// 可视时间窗按固定采样间隔数锁定，避免初始阶段曲线横向挤压变形
const VISIBLE_INTERVAL_COUNT = 44;
const MIN_WINDOW_MS = 10_000;
const TICK_ROW_HEIGHT = 15;
const PAD_TOP = 6;
const PAD_RIGHT = 6;
const PAD_BOTTOM = 4;
const PAD_LEFT = 4;
// 将平滑滚动限制在约 15fps，兼顾走势顺滑与低 GPU 负载
const TARGET_FRAME_INTERVAL_MS = 66;
const MAX_FRAME_DELTA_MS = 200;
const LINE_WIDTH_CSS = 1.75;
const SECONDARY_LINE_WIDTH_CSS = 1.6;
const HOVER_SNAP_MAX_PX = 36;
const AUTO_SCALE_HEADROOM = 1.15;

const containerRef = ref<HTMLElement | null>(null);
const plotHostRef = ref<HTMLElement | null>(null);
const hoveredInfo = ref<HoveredInfo | null>(null);
const tickWindowEndSec = ref<number>(0);

let chart: uPlot | null = null;
let resizeObserver: ResizeObserver | null = null;
let reducedMotionQuery: MediaQueryList | null = null;
let prefersReducedMotion = false;
let isHovering = false;
let rafId: number | null = null;
let frameTimerId: ReturnType<typeof setTimeout> | null = null;
let lastFramePerfMs = 0;
let primaryGradientCache: GradientCacheEntry | null = null;
let secondaryGradientCache: GradientCacheEntry | null = null;

let plotWidth = 280;
let displayEndMs = 0;
let dataTimestampsSec: number[] = [];
let dataValues: number[] = [];
let secondaryValues: number[] = [];
let normalizedPoints: SparklinePoint[] = [];

const palette: ChartPalette = {
    accent: '#F59E0B',
    accentGlow: 'rgba(245, 158, 11, 0.22)',
    secondaryAccent: '#38BDF8',
    secondaryAccentGlow: 'rgba(56, 189, 248, 0.22)',
    danger: '#EF4444',
    dangerGlow: 'rgba(239, 68, 68, 0.22)',
    grid: 'rgba(148, 163, 184, 0.14)',
    cardBg: '#182030',
};

const isChartRenderActive = computed<boolean>(
    () => props.isVisible && windowStateStore.isActive.value,
);

const hasSecondary = computed<boolean>(() => props.secondaryPoints !== undefined);

const plotHeight = computed<number>(() => Math.max(36, props.height - TICK_ROW_HEIGHT));

const windowDurationMs = computed<number>(() =>
    Math.max(MIN_WINDOW_MS, props.sampleIntervalMs * VISIBLE_INTERVAL_COUNT),
);

const effectiveMax = computed<number>(() => {
    let peak = props.points.reduce((max, pt) => (pt.value > max ? pt.value : max), 0);
    if (props.secondaryPoints) {
        const secondaryPeak = props.secondaryPoints.reduce(
            (max, pt) => (pt.value > max ? pt.value : max),
            0,
        );
        if (secondaryPeak > peak) {
            peak = secondaryPeak;
        }
    }
    if (props.autoScale) {
        return Math.max(props.minScaleMax, peak * AUTO_SCALE_HEADROOM, 1);
    }
    return Math.max(props.maxValue, peak, 1);
});

const latestPoint = computed<SparklinePoint | null>(() =>
    props.points.length > 0 ? props.points[props.points.length - 1] : null,
);

const isDanger = computed<boolean>(
    () =>
        props.dangerThreshold !== null &&
        latestPoint.value !== null &&
        latestPoint.value.value >= props.dangerThreshold,
);

const timeTicks = computed<{ start: string; mid: string; end: string }>(() => {
    if (props.points.length === 0 || tickWindowEndSec.value <= 0) {
        return { start: '--:--:--', mid: '', end: '--:--:--' };
    }
    const endMs = tickWindowEndSec.value * 1000;
    const startMs = endMs - windowDurationMs.value;
    const midMs = startMs + windowDurationMs.value / 2;
    return {
        start: formatClockTime(startMs),
        mid: formatClockTime(midMs),
        end: formatClockTime(endMs),
    };
});

const resolveCssColor = (raw: string, styles: CSSStyleDeclaration, fallback: string): string => {
    const trimmed = raw.trim();
    const varMatch = /^var\(\s*(--[^,\s)]+)(?:\s*,\s*([^)]+))?\s*\)$/.exec(trimmed);
    if (varMatch) {
        const resolved = styles.getPropertyValue(varMatch[1]).trim();
        if (resolved) {
            return resolved;
        }
        if (varMatch[2]) {
            return varMatch[2].trim();
        }
        return fallback;
    }
    return trimmed || fallback;
};

const withAlpha = (color: string, alpha: number): string => {
    const clampedAlpha = Math.max(0, Math.min(1, alpha));
    const trimmed = color.trim();

    if (trimmed.startsWith('#')) {
        const hex = trimmed.slice(1);
        let r = 0;
        let g = 0;
        let b = 0;
        if (hex.length === 3) {
            r = parseInt(hex[0] + hex[0], 16);
            g = parseInt(hex[1] + hex[1], 16);
            b = parseInt(hex[2] + hex[2], 16);
        } else if (hex.length >= 6) {
            r = parseInt(hex.slice(0, 2), 16);
            g = parseInt(hex.slice(2, 4), 16);
            b = parseInt(hex.slice(4, 6), 16);
        }
        return `rgba(${r}, ${g}, ${b}, ${clampedAlpha})`;
    }

    const rgbMatch = /^rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)/.exec(trimmed);
    if (rgbMatch) {
        return `rgba(${rgbMatch[1]}, ${rgbMatch[2]}, ${rgbMatch[3]}, ${clampedAlpha})`;
    }

    return trimmed;
};

const refreshPalette = (): void => {
    if (typeof window === 'undefined') {
        return;
    }
    const styles = getComputedStyle(document.documentElement);
    palette.accent = resolveCssColor(props.accentColor, styles, '#F59E0B');
    palette.accentGlow = withAlpha(palette.accent, 0.22);
    palette.secondaryAccent = resolveCssColor(props.secondaryAccentColor, styles, '#38BDF8');
    palette.secondaryAccentGlow = withAlpha(palette.secondaryAccent, 0.22);
    palette.danger = resolveCssColor('var(--status-danger)', styles, '#EF4444');
    palette.dangerGlow = withAlpha(palette.danger, 0.22);
    palette.grid = resolveCssColor('var(--chart-grid)', styles, 'rgba(148, 163, 184, 0.14)');
    palette.cardBg = resolveCssColor('var(--bg-card)', styles, '#182030');
};

const getActiveStrokeColor = (): string => (isDanger.value ? palette.danger : palette.accent);

const getActiveGlowColor = (): string =>
    isDanger.value ? palette.dangerGlow : palette.accentGlow;

const getOrCreateVerticalGradient = (
    current: GradientCacheEntry | null,
    ctx: CanvasRenderingContext2D,
    top: number,
    bottom: number,
    color: string,
    topAlpha: number,
    bottomAlpha: number,
): GradientCacheEntry => {
    if (
        current &&
        current.ctx === ctx &&
        current.top === top &&
        current.bottom === bottom &&
        current.color === color &&
        current.topAlpha === topAlpha &&
        current.bottomAlpha === bottomAlpha
    ) {
        return current;
    }
    const gradient = ctx.createLinearGradient(0, top, 0, bottom);
    gradient.addColorStop(0, withAlpha(color, topAlpha));
    gradient.addColorStop(1, withAlpha(color, bottomAlpha));
    return {
        ctx,
        top,
        bottom,
        color,
        topAlpha,
        bottomAlpha,
        gradient,
    };
};

// 使用与 uPlot.paths.spline 一致的 Fritsch-Carlson 单调三次插值求视窗右端点的值，保证末端亮点紧贴曲线
const interpolateMonotoneValue = (xs: number[], ys: number[], targetX: number): number | null => {
    const n = xs.length;
    if (n === 0) {
        return null;
    }
    if (n === 1 || targetX <= xs[0]) {
        return ys[0];
    }
    if (targetX >= xs[n - 1]) {
        return ys[n - 1];
    }

    let segIdx = n - 2;
    for (let i = n - 2; i >= 0; i -= 1) {
        if (targetX >= xs[i]) {
            segIdx = i;
            break;
        }
    }

    const x0 = xs[segIdx];
    const x1 = xs[segIdx + 1];
    const h = x1 - x0;
    if (h <= 0) {
        return ys[segIdx + 1];
    }

    const secants: number[] = new Array(n - 1);
    for (let i = 0; i < n - 1; i += 1) {
        const dx = xs[i + 1] - xs[i];
        secants[i] = dx > 0 ? (ys[i + 1] - ys[i]) / dx : 0;
    }

    const slopes: number[] = new Array(n);
    slopes[0] = secants[0];
    slopes[n - 1] = secants[n - 2];
    for (let i = 1; i < n - 1; i += 1) {
        const prev = secants[i - 1];
        const curr = secants[i];
        if (prev === 0 || curr === 0 || (prev > 0) !== (curr > 0)) {
            slopes[i] = 0;
        } else {
            const dxPrev = xs[i] - xs[i - 1];
            const dxCurr = xs[i + 1] - xs[i];
            const common = dxPrev + dxCurr;
            slopes[i] = (3 * common) / ((common + dxCurr) / prev + (common + dxPrev) / curr);
        }
    }

    const m0 = slopes[segIdx];
    const m1 = slopes[segIdx + 1];
    const t = (targetX - x0) / h;
    const t2 = t * t;
    const t3 = t2 * t;
    const h00 = 2 * t3 - 3 * t2 + 1;
    const h10 = t3 - 2 * t2 + t;
    const h01 = -2 * t3 + 3 * t2;
    const h11 = t3 - t2;

    return h00 * ys[segIdx] + h10 * h * m0 + h01 * ys[segIdx + 1] + h11 * h * m1;
};

const syncTickWindowSec = (endMs: number): void => {
    const nextSec = endMs > 0 ? Math.floor(endMs / 1000) : 0;
    if (tickWindowEndSec.value !== nextSec) {
        tickWindowEndSec.value = nextSec;
    }
};

const applyXScale = (): void => {
    if (!chart || displayEndMs <= 0) {
        return;
    }
    const maxSec = displayEndMs / 1000;
    const minSec = (displayEndMs - windowDurationMs.value) / 1000;
    chart.setScale('x', { min: minSec, max: maxSec });
    syncTickWindowSec(displayEndMs);
};

const stopAnimationLoop = (): void => {
    if (frameTimerId !== null) {
        clearTimeout(frameTimerId);
        frameTimerId = null;
    }
    if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
    }
    lastFramePerfMs = 0;
};

const canAnimate = (): boolean =>
    Boolean(chart) &&
    isChartRenderActive.value &&
    !isHovering &&
    !prefersReducedMotion &&
    normalizedPoints.length >= 2;

const scheduleNextScrollFrame = (delayMs: number): void => {
    if (frameTimerId !== null || rafId !== null) {
        return;
    }
    if (delayMs <= 0) {
        rafId = requestAnimationFrame(stepScrollFrame);
        return;
    }
    frameTimerId = setTimeout(() => {
        frameTimerId = null;
        if (!canAnimate()) {
            lastFramePerfMs = 0;
            return;
        }
        rafId = requestAnimationFrame(stepScrollFrame);
    }, delayMs);
};

const stepScrollFrame = (nowPerfMs: number): void => {
    rafId = null;
    if (!canAnimate()) {
        lastFramePerfMs = 0;
        return;
    }

    const latestTs = normalizedPoints[normalizedPoints.length - 1].timestampMs;
    const lag = latestTs - displayEndMs;
    if (lag <= 0.5) {
        if (displayEndMs !== latestTs) {
            displayEndMs = latestTs;
            applyXScale();
        }
        lastFramePerfMs = 0;
        return;
    }

    const dt =
        lastFramePerfMs > 0
            ? Math.min(MAX_FRAME_DELTA_MS, Math.max(0, nowPerfMs - lastFramePerfMs))
            : TARGET_FRAME_INTERVAL_MS;
    lastFramePerfMs = nowPerfMs;

    const interval = Math.max(250, props.sampleIntervalMs);
    let speed = 1;
    if (props.paused) {
        // 暂停时柔和滑完最后一段缓冲，让停止位置与最新采样完全对齐
        speed = 3.2;
    } else if (lag > interval * 1.15) {
        speed = 1 + Math.min(0.9, (lag - interval) / interval);
    } else if (lag < interval * 0.25) {
        speed = Math.max(0.32, lag / (interval * 0.25));
    }

    displayEndMs = Math.min(latestTs, displayEndMs + dt * speed);
    applyXScale();

    if (latestTs - displayEndMs > 0.5) {
        scheduleNextScrollFrame(TARGET_FRAME_INTERVAL_MS);
    } else {
        displayEndMs = latestTs;
        applyXScale();
        lastFramePerfMs = 0;
    }
};

const scheduleAnimationIfNeeded = (): void => {
    if (!canAnimate()) {
        stopAnimationLoop();
        return;
    }
    const latestTs = normalizedPoints[normalizedPoints.length - 1].timestampMs;
    if (latestTs - displayEndMs <= 0.5) {
        stopAnimationLoop();
        return;
    }
    if (rafId === null && frameTimerId === null) {
        lastFramePerfMs = performance.now();
        scheduleNextScrollFrame(TARGET_FRAME_INTERVAL_MS);
    }
};

const rebuildNormalizedData = (
    points: SparklinePoint[],
    secondary?: SparklinePoint[],
): void => {
    const maxVal = effectiveMax.value;
    const nextPoints: SparklinePoint[] = [];
    const nextXs: number[] = [];
    const nextYs: number[] = [];
    const nextSecondaryYs: number[] = [];

    let lastTsMs = -Infinity;
    for (let i = 0; i < points.length; i += 1) {
        const pt = points[i];
        const safeTsMs = pt.timestampMs > lastTsMs ? pt.timestampMs : lastTsMs + 1;
        lastTsMs = safeTsMs;
        const clampedVal = Math.max(0, Math.min(maxVal, pt.value));
        nextPoints.push({ timestampMs: safeTsMs, value: clampedVal });
        nextXs.push(safeTsMs / 1000);
        nextYs.push(clampedVal);

        if (secondary !== undefined) {
            const rawSec = secondary[i]?.value ?? 0;
            const clampedSec = Math.max(0, Math.min(maxVal, Number.isFinite(rawSec) ? rawSec : 0));
            nextSecondaryYs.push(clampedSec);
        }
    }

    normalizedPoints = nextPoints;
    dataTimestampsSec = nextXs;
    dataValues = nextYs;
    secondaryValues = nextSecondaryYs;
};

const buildAlignedData = (): uPlot.AlignedData =>
    hasSecondary.value
        ? [dataTimestampsSec, dataValues, secondaryValues]
        : [dataTimestampsSec, dataValues];

const buildEmptyData = (): uPlot.AlignedData =>
    hasSecondary.value ? [[], [], []] : [[], []];

const syncChartData = (
    points: SparklinePoint[],
    secondary?: SparklinePoint[],
    snapToLatest = false,
): void => {
    rebuildNormalizedData(points, secondary);

    if (!chart || !isChartRenderActive.value) {
        return;
    }

    if (normalizedPoints.length === 0) {
        stopAnimationLoop();
        displayEndMs = 0;
        hoveredInfo.value = null;
        tickWindowEndSec.value = 0;
        chart.setData(buildEmptyData(), false);
        chart.redraw(false);
        return;
    }

    const latestTs = normalizedPoints[normalizedPoints.length - 1].timestampMs;
    const prevTs =
        normalizedPoints.length >= 2
            ? normalizedPoints[normalizedPoints.length - 2].timestampMs
            : latestTs;

    if (snapToLatest || normalizedPoints.length === 1 || prefersReducedMotion) {
        displayEndMs = latestTs;
    } else if (displayEndMs <= 0 || displayEndMs > latestTs) {
        // 首次有 2 个点或切换主机后重置，从倒数第二个点开始平滑滑向最新点
        displayEndMs = prevTs;
    } else if (latestTs - displayEndMs > Math.max(props.sampleIntervalMs * 2.5, 4000)) {
        // 后台休眠或恢复采集后跳过过大延迟，仅保留 1 个采样周期的平滑缓冲
        displayEndMs = Math.max(prevTs, latestTs - props.sampleIntervalMs);
    }

    chart.batch(() => {
        chart?.setData(buildAlignedData(), false);
        chart?.setScale('y', { min: 0, max: effectiveMax.value });
        applyXScale();
    });

    scheduleAnimationIfNeeded();
};

const drawReferenceLines = (u: uPlot): void => {
    const { ctx, bbox } = u;
    if (bbox.width <= 0 || bbox.height <= 0) {
        return;
    }

    const dpr = uPlot.pxRatio;
    const ys = [
        bbox.top,
        bbox.top + bbox.height * 0.5,
        bbox.top + bbox.height,
    ];

    ctx.save();
    ctx.strokeStyle = palette.grid;
    ctx.lineWidth = Math.max(1, Math.round(dpr));
    ctx.setLineDash([2 * dpr, 3 * dpr]);

    for (let i = 0; i < ys.length; i += 1) {
        const snappedY = Math.round(ys[i]) + 0.5;
        ctx.beginPath();
        ctx.moveTo(bbox.left, snappedY);
        ctx.lineTo(bbox.left + bbox.width, snappedY);
        ctx.stroke();
    }

    ctx.restore();
};

const drawSeriesEndpointDot = (
    u: uPlot,
    values: number[],
    targetXSec: number,
    color: string,
    glowColor: string,
): void => {
    const interpVal = interpolateMonotoneValue(dataTimestampsSec, values, targetXSec);
    if (interpVal === null) {
        return;
    }

    const cx = u.valToPos(targetXSec, 'x', true);
    const cy = u.valToPos(interpVal, 'y', true);
    if (!Number.isFinite(cx) || !Number.isFinite(cy)) {
        return;
    }

    const { ctx } = u;
    const dpr = uPlot.pxRatio;

    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, 4.6 * dpr, 0, Math.PI * 2);
    ctx.fillStyle = glowColor;
    ctx.fill();

    ctx.beginPath();
    ctx.arc(cx, cy, 2.5 * dpr, 0, Math.PI * 2);
    ctx.fillStyle = color;
    ctx.fill();
    ctx.restore();
};

const drawLiveEndpoint = (u: uPlot): void => {
    if (hoveredInfo.value !== null || dataTimestampsSec.length === 0 || displayEndMs <= 0) {
        return;
    }

    const { bbox } = u;
    if (bbox.width <= 0 || bbox.height <= 0) {
        return;
    }

    const targetXSec = Math.min(displayEndMs / 1000, dataTimestampsSec[dataTimestampsSec.length - 1]);
    if (hasSecondary.value && secondaryValues.length === dataTimestampsSec.length) {
        drawSeriesEndpointDot(
            u,
            secondaryValues,
            targetXSec,
            palette.secondaryAccent,
            palette.secondaryAccentGlow,
        );
    }
    drawSeriesEndpointDot(u, dataValues, targetXSec, getActiveStrokeColor(), getActiveGlowColor());
};

const buildChartOptions = (width: number, height: number): uPlot.Options => {
    const baseSpline = uPlot.paths.spline ? uPlot.paths.spline() : undefined;
    const splineBuilder: uPlot.Series.PathBuilder | undefined = baseSpline
        ? (u: uPlot, seriesIdx: number, idx0: number, idx1: number) => {
              if (idx1 - idx0 < 1) {
                  return null;
              }
              return baseSpline(u, seriesIdx, idx0, idx1);
          }
        : undefined;

    return {
        width,
        height,
        pxAlign: 0,
        padding: [PAD_TOP, PAD_RIGHT, PAD_BOTTOM, PAD_LEFT],
        legend: {
            show: false,
        },
        select: {
            show: false,
            left: 0,
            top: 0,
            width: 0,
            height: 0,
        },
        scales: {
            x: {
                time: false,
                auto: false,
            },
            y: {
                auto: false,
                range: () => [0, effectiveMax.value],
            },
        },
        axes: [
            { show: false },
            { show: false },
        ],
        cursor: {
            show: true,
            x: true,
            y: false,
            drag: {
                x: false,
                y: false,
                setScale: false,
            },
            dataIdx: (u: uPlot, _seriesIdx: number, closestIdx: number, xValue: number) => {
                if (
                    normalizedPoints.length === 0 ||
                    displayEndMs <= 0 ||
                    closestIdx == null
                ) {
                    return null;
                }
                const minVisibleMs = displayEndMs - windowDurationMs.value;
                const maxVisibleMs = displayEndMs + 1;

                let idx = Math.max(0, Math.min(normalizedPoints.length - 1, closestIdx));
                while (idx >= 0 && normalizedPoints[idx].timestampMs > maxVisibleMs) {
                    idx -= 1;
                }
                while (idx < normalizedPoints.length && normalizedPoints[idx].timestampMs < minVisibleMs) {
                    idx += 1;
                }
                if (
                    idx < 0 ||
                    idx >= normalizedPoints.length ||
                    normalizedPoints[idx].timestampMs > maxVisibleMs
                ) {
                    return null;
                }

                const mouseX = u.valToPos(xValue, 'x', false);
                const ptX = u.valToPos(dataTimestampsSec[idx], 'x', false);
                if (Math.abs(ptX - mouseX) > HOVER_SNAP_MAX_PX) {
                    return null;
                }
                return idx;
            },
            points: {
                show: true,
                size: 7,
                width: 1.5,
                stroke: () => palette.cardBg,
                fill: (_u: uPlot, seriesIdx: number) =>
                    seriesIdx === 2 ? palette.secondaryAccent : getActiveStrokeColor(),
            },
        },
        series: [
            {},
            {
                scale: 'y',
                width: LINE_WIDTH_CSS,
                cap: 'round',
                paths: splineBuilder,
                points: { show: false },
                stroke: () => getActiveStrokeColor(),
                fill: (u: uPlot) => {
                    const color = getActiveStrokeColor();
                    const top = u.bbox.top;
                    const bottom = u.bbox.top + Math.max(1, u.bbox.height);
                    const topAlpha = hasSecondary.value ? 0.22 : 0.28;
                    primaryGradientCache = getOrCreateVerticalGradient(
                        primaryGradientCache,
                        u.ctx,
                        top,
                        bottom,
                        color,
                        topAlpha,
                        0.01,
                    );
                    return primaryGradientCache.gradient;
                },
            },
            ...(hasSecondary.value
                ? [
                      {
                          scale: 'y',
                          width: SECONDARY_LINE_WIDTH_CSS,
                          cap: 'round' as const,
                          paths: splineBuilder,
                          points: { show: false },
                          stroke: () => palette.secondaryAccent,
                          fill: (u: uPlot) => {
                              const color = palette.secondaryAccent;
                              const top = u.bbox.top;
                              const bottom = u.bbox.top + Math.max(1, u.bbox.height);
                              secondaryGradientCache = getOrCreateVerticalGradient(
                                  secondaryGradientCache,
                                  u.ctx,
                                  top,
                                  bottom,
                                  color,
                                  0.12,
                                  0,
                              );
                              return secondaryGradientCache.gradient;
                          },
                      },
                  ]
                : []),
        ],
        hooks: {
            drawAxes: [drawReferenceLines],
            draw: [drawLiveEndpoint],
            setCursor: [
                (u: uPlot) => {
                    const idx = u.cursor.idxs?.[1] ?? null;
                    const hadHover = hoveredInfo.value !== null;
                    if (
                        !isHovering ||
                        idx === null ||
                        idx < 0 ||
                        idx >= normalizedPoints.length
                    ) {
                        if (hadHover) {
                            hoveredInfo.value = null;
                            u.redraw(false);
                        }
                        return;
                    }
                    const point = normalizedPoints[idx];
                    const nextSecondary = hasSecondary.value ? (secondaryValues[idx] ?? 0) : null;
                    if (
                        !hoveredInfo.value ||
                        hoveredInfo.value.timestampMs !== point.timestampMs ||
                        hoveredInfo.value.value !== point.value ||
                        hoveredInfo.value.secondaryValue !== nextSecondary
                    ) {
                        hoveredInfo.value = {
                            timestampMs: point.timestampMs,
                            value: point.value,
                            secondaryValue: nextSecondary,
                        };
                        if (!hadHover) {
                            u.redraw(false);
                        }
                    }
                },
            ],
        },
    };
};

const syncPlotSize = (): void => {
    const el = containerRef.value;
    if (!el || !chart || !isChartRenderActive.value) {
        return;
    }
    const measured = Math.floor(el.clientWidth);
    if (measured <= 0) {
        return;
    }
    const nextHeight = plotHeight.value;
    if (measured !== plotWidth || chart.height !== nextHeight) {
        plotWidth = measured;
        chart.setSize({ width: measured, height: nextHeight });
    }
};

const handleMouseEnter = (): void => {
    isHovering = true;
    stopAnimationLoop();
    if (chart) {
        // 侧边栏折叠、分屏拖拽或面板滚动后同步画布坐标，确保十字准星精准对齐鼠标
        chart.syncRect(false);
    }
};

const handleMouseLeave = (): void => {
    isHovering = false;
    hoveredInfo.value = null;
    if (chart) {
        chart.setCursor({ left: -10, top: -10 }, false);
        if (isChartRenderActive.value) {
            chart.redraw(false);
        }
    }
    scheduleAnimationIfNeeded();
};

const handleReducedMotionChange = (event: MediaQueryListEvent): void => {
    prefersReducedMotion = event.matches;
    if (prefersReducedMotion) {
        stopAnimationLoop();
        if (normalizedPoints.length > 0 && isChartRenderActive.value) {
            displayEndMs = normalizedPoints[normalizedPoints.length - 1].timestampMs;
            applyXScale();
        }
    } else {
        scheduleAnimationIfNeeded();
    }
};

const formatValueText = (value: number): string =>
    props.valueFormatter ? props.valueFormatter(value) : `${value.toFixed(1)}${props.unit}`;

const isValueDanger = (value: number): boolean =>
    props.dangerThreshold !== null && value >= props.dangerThreshold;

watch(
    () => [props.points, props.secondaryPoints] as const,
    ([nextPoints, nextSecondary]) => {
        syncChartData(nextPoints, nextSecondary);
    },
    { flush: 'post' },
);

watch(
    () => props.sampleIntervalMs,
    () => {
        if (displayEndMs > 0 && isChartRenderActive.value) {
            applyXScale();
            scheduleAnimationIfNeeded();
        }
    },
);

watch(
    () => props.paused,
    (isPaused) => {
        if (!isPaused) {
            scheduleAnimationIfNeeded();
        } else if (normalizedPoints.length >= 2) {
            // 暂停时继续滑完剩余半周期缓冲后自动停住
            scheduleAnimationIfNeeded();
        }
    },
);

watch(isChartRenderActive, async (active: boolean) => {
    if (!active) {
        stopAnimationLoop();
        return;
    }
    await nextTick();
    if (!isChartRenderActive.value) {
        return;
    }
    refreshPalette();
    syncPlotSize();
    syncChartData(props.points, props.secondaryPoints, true);
});

watch(
    () =>
        [
            themeStore.theme.value,
            props.accentColor,
            props.secondaryAccentColor,
            isDanger.value,
        ] as const,
    () => {
        if (!isChartRenderActive.value) {
            return;
        }
        requestAnimationFrame(() => {
            if (!isChartRenderActive.value) {
                return;
            }
            refreshPalette();
            if (chart) {
                chart.redraw(false);
            }
        });
    },
);

watch(
    () => props.height,
    () => {
        syncPlotSize();
    },
);

onMounted(() => {
    if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
        reducedMotionQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
        prefersReducedMotion = reducedMotionQuery.matches;
        reducedMotionQuery.addEventListener('change', handleReducedMotionChange);
    }

    refreshPalette();

    const containerEl = containerRef.value;
    const hostEl = plotHostRef.value;
    if (!containerEl || !hostEl) {
        return;
    }

    const measuredWidth = Math.floor(containerEl.clientWidth);
    if (measuredWidth > 0) {
        plotWidth = measuredWidth;
    }

    chart = new uPlot(
        buildChartOptions(plotWidth, plotHeight.value),
        buildEmptyData(),
        hostEl,
    );

    syncChartData(props.points, props.secondaryPoints);

    resizeObserver = new ResizeObserver(() => {
        syncPlotSize();
    });
    resizeObserver.observe(containerEl);
});

onBeforeUnmount(() => {
    stopAnimationLoop();
    primaryGradientCache = null;
    secondaryGradientCache = null;
    if (resizeObserver) {
        resizeObserver.disconnect();
        resizeObserver = null;
    }
    if (reducedMotionQuery) {
        reducedMotionQuery.removeEventListener('change', handleReducedMotionChange);
        reducedMotionQuery = null;
    }
    if (chart) {
        chart.destroy();
        chart = null;
    }
});
</script>

<template>
    <div
        ref="containerRef"
        class="sparkline"
        :class="{ 'is-danger': isDanger, 'is-dual': hasSecondary }"
        :style="{
            height: `${height}px`,
            '--sparkline-primary': accentColor,
            '--sparkline-secondary': secondaryAccentColor,
        }"
        role="img"
        aria-label="实时趋势折线图"
        @mouseenter="handleMouseEnter"
        @mouseleave="handleMouseLeave"
    >
        <div v-if="hoveredInfo" class="sparkline__readout tabular-nums mono">
            <span class="sparkline__readout-time">
                {{ formatClockTime(hoveredInfo.timestampMs) }}
            </span>
            <span
                class="sparkline__readout-val"
                :class="{ 'is-danger': isValueDanger(hoveredInfo.value) }"
            >
                <template v-if="primaryLabel">{{ primaryLabel }} </template>{{ formatValueText(hoveredInfo.value) }}
            </span>
            <span
                v-if="hoveredInfo.secondaryValue !== null"
                class="sparkline__readout-val sparkline__readout-val--secondary"
            >
                <template v-if="secondaryLabel">{{ secondaryLabel }} </template>{{ formatValueText(hoveredInfo.secondaryValue) }}
            </span>
        </div>

        <span
            v-else-if="autoScale && points.length > 0"
            class="sparkline__scale-max tabular-nums mono"
            aria-hidden="true"
        >
            {{ formatValueText(effectiveMax) }}
        </span>

        <div
            ref="plotHostRef"
            class="sparkline__canvas-host"
            :style="{ height: `${plotHeight}px` }"
        />

        <div v-if="points.length === 0" class="sparkline__empty">
            等待采样...
        </div>

        <div class="sparkline__ticks tabular-nums mono" aria-hidden="true">
            <span class="sparkline__tick sparkline__tick--start">{{ timeTicks.start }}</span>
            <span class="sparkline__tick sparkline__tick--mid">{{ timeTicks.mid }}</span>
            <span class="sparkline__tick sparkline__tick--end">{{ timeTicks.end }}</span>
        </div>
    </div>
</template>

<style scoped>
.sparkline {
    position: relative;
    display: flex;
    flex-direction: column;
    width: 100%;
    overflow: hidden;
    cursor: crosshair;
}

.sparkline__canvas-host {
    position: relative;
    width: 100%;
    flex: 1 1 auto;
    min-height: 0;
}

.sparkline__canvas-host :deep(.uplot) {
    width: 100%;
    height: 100%;
    font-family: var(--font-mono);
}

.sparkline__canvas-host :deep(.u-wrap) {
    width: 100%;
    height: 100%;
}

.sparkline__canvas-host :deep(.u-cursor-x) {
    border-right: 1px dashed var(--chart-crosshair);
}

.sparkline__canvas-host :deep(.u-cursor-pt) {
    box-shadow: 0 0 0 3px var(--accent-soft);
}

.sparkline.is-dual .sparkline__canvas-host :deep(.u-cursor-pt) {
    box-shadow: 0 0 0 3px var(--bg-hover-strong);
}

.sparkline.is-danger .sparkline__canvas-host :deep(.u-cursor-pt) {
    box-shadow: 0 0 0 3px var(--status-danger-soft);
}

.sparkline__scale-max {
    position: absolute;
    top: 2px;
    left: 4px;
    padding: 0 4px;
    border-radius: var(--radius-xs);
    background-color: var(--bg-readout);
    color: var(--text-muted);
    font-size: 9.5px;
    line-height: 1.4;
    pointer-events: none;
    user-select: none;
    z-index: 2;
}

.sparkline__empty {
    position: absolute;
    inset: 0 0 15px 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    font-size: 11px;
    pointer-events: none;
}

.sparkline__ticks {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: end;
    height: 15px;
    padding: 0 4px;
    color: var(--text-muted);
    font-size: 9.5px;
    line-height: 1;
    user-select: none;
}

.sparkline__tick--start {
    text-align: left;
}

.sparkline__tick--mid {
    text-align: center;
}

.sparkline__tick--end {
    text-align: right;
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
    background-color: var(--bg-readout);
    border: 1px solid var(--border-subtle);
    font-size: 10.5px;
    pointer-events: none;
    z-index: 3;
}

.sparkline__readout-time {
    color: var(--text-secondary);
}

.sparkline__readout-val {
    color: var(--sparkline-primary, var(--accent));
    font-weight: 600;
}

.sparkline__readout-val--secondary {
    color: var(--sparkline-secondary, var(--status-info));
}

.sparkline__readout-val.is-danger {
    color: var(--status-danger);
}
</style>
