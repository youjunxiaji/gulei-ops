import { MonitorSnapshot } from '../types/ops';
import {
    ServerPressureFactor,
    ServerPressureLevel,
    ServerPressureSummary,
} from '../types/ui';
import { formatBytesPerSec } from './format';

const SCORE_NORMAL_MIN = 30;
const SCORE_BUSY_MIN = 60;
const SCORE_STRAINED_MIN = 78;
const SCORE_OVERLOADED_MIN = 90;

const LOAD_WARN_RATIO = 0.7;
const LOAD_DANGER_RATIO = 1.0;

const clampScore = (score: number): number => {
    if (!Number.isFinite(score)) {
        return 0;
    }
    return Math.min(100, Math.max(0, score));
};

// 将 0~100 等效压力分映射为 5 档枚举
export const scoreToPressureLevel = (score: number): ServerPressureLevel => {
    if (score >= SCORE_OVERLOADED_MIN) {
        return ServerPressureLevel.Overloaded;
    }
    if (score >= SCORE_STRAINED_MIN) {
        return ServerPressureLevel.Strained;
    }
    if (score >= SCORE_BUSY_MIN) {
        return ServerPressureLevel.Busy;
    }
    if (score >= SCORE_NORMAL_MIN) {
        return ServerPressureLevel.Normal;
    }
    return ServerPressureLevel.Idle;
};

export const getPressureLevelLabel = (level: ServerPressureLevel): string => {
    switch (level) {
        case ServerPressureLevel.Idle:
            return '空闲';
        case ServerPressureLevel.Normal:
            return '正常';
        case ServerPressureLevel.Busy:
            return '偏忙';
        case ServerPressureLevel.Strained:
            return '吃力';
        case ServerPressureLevel.Overloaded:
            return '过载';
        default:
            return '正常';
    }
};

// 将核数归一化后的负载比（load / cores）映射为等效压力分
const computeLoadRatioScore = (ratio: number): number => {
    if (!Number.isFinite(ratio) || ratio <= 0) {
        return 0;
    }
    if (ratio <= 0.7) {
        return (ratio / 0.7) * 55;
    }
    if (ratio <= 1.0) {
        return 55 + ((ratio - 0.7) / 0.3) * 20;
    }
    if (ratio <= 1.5) {
        return 75 + ((ratio - 1.0) / 0.5) * 15;
    }
    return Math.min(100, 90 + ((ratio - 1.5) / 0.5) * 10);
};

// 将 Linux PSI some avg10 停顿占比映射为等效压力分
const computePsiStallScore = (avg10: number, warnAt: number, dangerAt: number): number => {
    if (!Number.isFinite(avg10) || avg10 <= 0) {
        return 0;
    }
    if (avg10 <= warnAt) {
        return (avg10 / warnAt) * 58;
    }
    if (avg10 <= dangerAt) {
        return 58 + ((avg10 - warnAt) / (dangerAt - warnAt)) * 22;
    }
    return Math.min(100, 80 + ((avg10 - dangerAt) / Math.max(dangerAt, 1)) * 20);
};

// 仅在磁盘空间逼近写满（>=85%）时拉高压力分，避免正常已用容量误判为系统卡顿
const computeDiskSpaceScore = (usagePercent: number): number => {
    if (!Number.isFinite(usagePercent) || usagePercent < 85) {
        return 0;
    }
    if (usagePercent < 92) {
        return 70 + ((usagePercent - 85) / 7) * 14;
    }
    return Math.min(100, 84 + ((usagePercent - 92) / 8) * 16);
};

// 将网卡持续丢包/错包率映射为压力分（遵循 USE 方法 Errors 维度）
const computeNetErrorScore = (errorPerSec: number): number => {
    if (!Number.isFinite(errorPerSec) || errorPerSec < 1) {
        return 0;
    }
    if (errorPerSec < 10) {
        return 65 + ((errorPerSec - 1) / 9) * 15;
    }
    return Math.min(95, 80 + ((errorPerSec - 10) / 20) * 15);
};

// 仅在 GPU 显存逼近上限（>=88%）时拉高压力分，避免常驻推理模型误报吃力
const computeGpuMemScore = (usagePercent: number): number => {
    if (!Number.isFinite(usagePercent) || usagePercent < 88) {
        return 0;
    }
    if (usagePercent < 95) {
        return 70 + ((usagePercent - 88) / 7) * 16;
    }
    return Math.min(100, 86 + ((usagePercent - 95) / 5) * 14);
};

// 仅在 GPU 温度偏高（>=80°C）时拉高过热压力分
const computeGpuTempScore = (tempC: number): number => {
    if (!Number.isFinite(tempC) || tempC < 80) {
        return 0;
    }
    if (tempC < 86) {
        return 65 + ((tempC - 80) / 6) * 17;
    }
    return Math.min(98, 82 + ((tempC - 86) / 10) * 16);
};

// 根据单个负载值与逻辑核数的比值返回语义样式类
export const getLoadRatioToneClass = (load: number, cpuCores: number): string => {
    const cores = Math.max(1, cpuCores || 1);
    const ratio = load / cores;
    if (ratio >= LOAD_DANGER_RATIO) {
        return 'is-danger';
    }
    if (ratio >= LOAD_WARN_RATIO) {
        return 'is-warn';
    }
    return '';
};

// 基于 USE 短板模型与 Linux PSI 综合评估服务器吃力程度并给出主导瓶颈归因
export const evaluateServerPressure = (snapshot: MonitorSnapshot): ServerPressureSummary => {
    const cpuCores = Math.max(1, snapshot.cpuCores || 1);
    const load1mRatio = snapshot.load1m / cpuCores;
    const psi = snapshot.pressure ?? {
        cpuSomeAvg10: null,
        memSomeAvg10: null,
        ioSomeAvg10: null,
    };
    const hasPsi =
        psi.cpuSomeAvg10 !== null || psi.memSomeAvg10 !== null || psi.ioSomeAvg10 !== null;

    const factors: ServerPressureFactor[] = [];

    // 1. CPU 算力占用与 PSI 调度停顿
    const cpuUsageScore = clampScore(snapshot.cpuUsagePercent);
    const cpuPsiScore =
        psi.cpuSomeAvg10 !== null ? computePsiStallScore(psi.cpuSomeAvg10, 10, 25) : 0;
    const cpuScore = Math.max(cpuUsageScore, cpuPsiScore);
    const cpuByPsi = psi.cpuSomeAvg10 !== null && cpuPsiScore > cpuUsageScore && psi.cpuSomeAvg10 >= 10;
    factors.push({
        key: 'cpu',
        label: 'CPU 算力',
        valueText:
            psi.cpuSomeAvg10 !== null
                ? `${snapshot.cpuUsagePercent.toFixed(1)}% · 停顿 ${psi.cpuSomeAvg10.toFixed(1)}%`
                : `${snapshot.cpuUsagePercent.toFixed(1)}%`,
        shortReason: cpuByPsi
            ? `CPU 停顿 ${psi.cpuSomeAvg10!.toFixed(0)}%`
            : `CPU ${snapshot.cpuUsagePercent.toFixed(0)}%`,
        score: cpuScore,
        level: scoreToPressureLevel(cpuScore),
    });

    // 2. 核数归一化负载队列
    const loadScore = clampScore(computeLoadRatioScore(load1mRatio));
    const load1mPercent = Math.round(load1mRatio * 100);
    factors.push({
        key: 'load',
        label: '系统负载',
        valueText: `${snapshot.load1m.toFixed(2)} / ${cpuCores} 核（${load1mPercent}%）`,
        shortReason: `负载 ${load1mPercent}%`,
        score: loadScore,
        level: scoreToPressureLevel(loadScore),
    });

    // 3. 内存使用率与 PSI 内存回收停顿
    const memUsageScore = clampScore(snapshot.memUsagePercent);
    const memPsiScore =
        psi.memSomeAvg10 !== null ? computePsiStallScore(psi.memSomeAvg10, 5, 15) : 0;
    const memScore = Math.max(memUsageScore, memPsiScore);
    const memByPsi = psi.memSomeAvg10 !== null && memPsiScore > memUsageScore && psi.memSomeAvg10 >= 5;
    factors.push({
        key: 'memory',
        label: '内存占用',
        valueText:
            psi.memSomeAvg10 !== null
                ? `${snapshot.memUsagePercent.toFixed(1)}% · 停顿 ${psi.memSomeAvg10.toFixed(1)}%`
                : `${snapshot.memUsagePercent.toFixed(1)}%`,
        shortReason: memByPsi
            ? `内存停顿 ${psi.memSomeAvg10!.toFixed(0)}%`
            : `内存 ${snapshot.memUsagePercent.toFixed(0)}%`,
        score: memScore,
        level: scoreToPressureLevel(memScore),
    });

    // 4. NVIDIA GPU 算力、显存峰值与温度（存在 GPU 时自动纳入）
    const gpus = snapshot.gpu?.gpus ?? [];
    if (gpus.length > 0) {
        let peakUtil = -1;
        let peakUtilIndex = gpus[0].index;
        let peakMem = -1;
        let peakMemIndex = gpus[0].index;
        let peakTemp = -1;
        let peakTempIndex = gpus[0].index;

        for (const gpu of gpus) {
            if (gpu.utilizationPercent !== null && gpu.utilizationPercent > peakUtil) {
                peakUtil = gpu.utilizationPercent;
                peakUtilIndex = gpu.index;
            }
            if (gpu.memUsagePercent !== null && gpu.memUsagePercent > peakMem) {
                peakMem = gpu.memUsagePercent;
                peakMemIndex = gpu.index;
            }
            if (gpu.temperatureC !== null && gpu.temperatureC > peakTemp) {
                peakTemp = gpu.temperatureC;
                peakTempIndex = gpu.index;
            }
        }

        const utilScore = peakUtil >= 0 ? clampScore(peakUtil) : 0;
        const gpuMemScore = peakMem >= 0 ? clampScore(computeGpuMemScore(peakMem)) : 0;
        const gpuTempScore = peakTemp >= 0 ? clampScore(computeGpuTempScore(peakTemp)) : 0;
        const gpuScore = Math.max(utilScore, gpuMemScore, gpuTempScore);

        const formatGpuTag = (index: number): string => (gpus.length > 1 ? `GPU${index}` : 'GPU');
        let shortReason = `${formatGpuTag(peakUtilIndex)} ${Math.max(0, peakUtil).toFixed(0)}%`;
        if (gpuMemScore >= utilScore && gpuMemScore >= gpuTempScore && peakMem >= 88) {
            shortReason = `${formatGpuTag(peakMemIndex)} 显存 ${peakMem.toFixed(0)}%`;
        } else if (gpuTempScore >= utilScore && gpuTempScore > gpuMemScore && peakTemp >= 80) {
            shortReason = `${formatGpuTag(peakTempIndex)} ${peakTemp.toFixed(0)}°C`;
        } else if (peakUtil >= 0) {
            shortReason = `${formatGpuTag(peakUtilIndex)} 算力 ${peakUtil.toFixed(0)}%`;
        }

        const detailParts: string[] = [];
        if (peakUtil >= 0) {
            detailParts.push(`算力 ${peakUtil.toFixed(0)}%`);
        }
        if (peakMem >= 0) {
            detailParts.push(`显存 ${peakMem.toFixed(1)}%`);
        }
        if (peakTemp >= 0) {
            detailParts.push(`${peakTemp.toFixed(0)}°C`);
        }

        factors.push({
            key: 'gpu',
            label: gpus.length > 1 ? `GPU 峰值（${gpus.length} 卡）` : 'GPU 状态',
            valueText: detailParts.length > 0 ? detailParts.join(' · ') : `${gpus.length} 张显卡`,
            shortReason,
            score: gpuScore,
            level: scoreToPressureLevel(gpuScore),
        });
    }

    // 5. Linux PSI 磁盘 I/O 停顿（支持 PSI 的内核才展示）
    if (psi.ioSomeAvg10 !== null) {
        const ioScore = clampScore(computePsiStallScore(psi.ioSomeAvg10, 10, 25));
        factors.push({
            key: 'io',
            label: '磁盘 I/O 停顿',
            valueText: `${psi.ioSomeAvg10.toFixed(1)}%（10s PSI）`,
            shortReason: `I/O 停顿 ${psi.ioSomeAvg10.toFixed(0)}%`,
            score: ioScore,
            level: scoreToPressureLevel(ioScore),
        });
    }

    // 5. 网络吞吐与错包/丢包异常（不拿裸带宽猜占比，仅在出现丢包/错包时拉高压力分）
    const netErrRate = snapshot.netErrorPerSec ?? 0;
    const netScore = clampScore(computeNetErrorScore(netErrRate));
    const netTrafficText = `↓ ${formatBytesPerSec(snapshot.netRxBytesPerSec)} · ↑ ${formatBytesPerSec(snapshot.netTxBytesPerSec)}`;
    factors.push({
        key: 'network',
        label: '网络状态',
        valueText:
            netErrRate >= 1
                ? `${netTrafficText} · 丢包 ${netErrRate.toFixed(1)}/s`
                : netTrafficText,
        shortReason: `网络丢包 ${netErrRate.toFixed(0)}/s`,
        score: netScore,
        level: scoreToPressureLevel(netScore),
    });

    // 6. 最高磁盘挂载点空间占用（仅 >=85% 参与短板告警）
    const peakDisk = snapshot.disks.reduce<(typeof snapshot.disks)[number] | null>(
        (maxDisk, disk) => (!maxDisk || disk.usagePercent > maxDisk.usagePercent ? disk : maxDisk),
        null,
    );
    if (peakDisk) {
        const diskScore = clampScore(computeDiskSpaceScore(peakDisk.usagePercent));
        factors.push({
            key: 'disk',
            label: '磁盘峰值',
            valueText: `${peakDisk.usagePercent.toFixed(1)}%（${peakDisk.mountPoint}）`,
            shortReason: `磁盘 ${peakDisk.mountPoint} ${peakDisk.usagePercent.toFixed(0)}%`,
            score: diskScore,
            level: scoreToPressureLevel(diskScore),
        });
    }

    // 短板主导：取最高压力维度作为当前吃力程度和主导瓶颈
    let dominant = factors[0];
    for (let i = 1; i < factors.length; i += 1) {
        if (factors[i].score > dominant.score) {
            dominant = factors[i];
        }
    }

    const level = scoreToPressureLevel(dominant.score);
    const bottleneckReason =
        level === ServerPressureLevel.Busy ||
        level === ServerPressureLevel.Strained ||
        level === ServerPressureLevel.Overloaded
            ? dominant.shortReason
            : null;

    return {
        level,
        label: getPressureLevelLabel(level),
        score: Math.round(dominant.score),
        bottleneckReason,
        cpuCores,
        load1mRatio,
        hasPsi,
        factors,
    };
};
