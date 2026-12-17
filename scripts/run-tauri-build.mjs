/**
 * 封装 `tauri build` 调用，在构建期动态注入版本号并保持源码与锁文件占位版本 `0.0.0` 不变。
 *
 * 版本号按 `--version X.Y.Z`、环境变量 `GULEI_OPS_VERSION`、当前 `HEAD` 精确匹配的 `vX.Y.Z` Git Tag
 * 顺序解析，并通过临时 `--config` JSON 文件覆盖 `tauri.conf.json` 的 `version`。
 * macOS 下默认设置 `CI=true` 以跳过 DMG 制作时的 Finder 弹窗（可设 `GULEI_OPS_SHOW_DMG_FINDER=1` 关闭）。
 */

import { execFileSync, spawnSync } from 'node:child_process';
import { rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const VERSION_RE = /^\d+\.\d+\.\d+$/;
const LOG_PREFIX = '[gulei-ops-build]';

export const parseCliArgs = (rawArgs) => {
    let versionArg = '';
    const passthrough = [];

    for (let i = 0; i < rawArgs.length; i += 1) {
        const token = rawArgs[i];
        if (token === '--version') {
            const nextToken = rawArgs[i + 1];
            if (!nextToken || nextToken.startsWith('-')) {
                throw new Error(`${LOG_PREFIX} 参数 --version 缺少版本号，请使用 --version X.Y.Z。`);
            }
            versionArg = nextToken;
            i += 1;
            continue;
        }
        if (token.startsWith('--version=')) {
            const inlineValue = token.slice('--version='.length);
            if (!inlineValue) {
                throw new Error(`${LOG_PREFIX} 参数 --version= 缺少版本号，请使用 --version=X.Y.Z。`);
            }
            versionArg = inlineValue;
            continue;
        }
        passthrough.push(token);
    }

    return { versionArg, passthrough };
};

export const readExactGitTagVersion = (cwd = REPO_ROOT) => {
    try {
        return execFileSync('git', ['describe', '--tags', '--exact-match', '--match', 'v[0-9]*'], {
            cwd,
            encoding: 'utf8',
            stdio: ['ignore', 'pipe', 'ignore'],
        })
            .trim()
            .replace(/^v/, '');
    } catch {
        return '';
    }
};

export const resolveBuildVersion = ({
    versionArg = '',
    envVersion = process.env.GULEI_OPS_VERSION ?? '',
    readTag = readExactGitTagVersion,
} = {}) => {
    const trimmedArg = versionArg.trim();
    const trimmedEnv = envVersion.trim();
    const tagVersion = !trimmedArg && !trimmedEnv ? readTag() : '';
    const resolved = (trimmedArg || trimmedEnv || tagVersion).trim().replace(/^v/, '');

    if (!VERSION_RE.test(resolved) || resolved === '0.0.0') {
        throw new Error(
            `${LOG_PREFIX} 缺少有效构建版本号：请传 --version X.Y.Z、设置 GULEI_OPS_VERSION，或在当前提交打 vX.Y.Z 标签。`,
        );
    }
    return resolved;
};

const run = () => {
    let versionArg;
    let passthrough;
    let version;
    try {
        ({ versionArg, passthrough } = parseCliArgs(process.argv.slice(2)));
        version = resolveBuildVersion({ versionArg });
    } catch (error) {
        console.error(error instanceof Error ? error.message : String(error));
        process.exit(1);
    }

    const env = { ...process.env, GULEI_OPS_VERSION: version };
    if (process.platform === 'darwin' && env.GULEI_OPS_SHOW_DMG_FINDER !== '1') {
        env.CI = 'true';
    }

    console.log(`${LOG_PREFIX} 构建版本：v${version}`);

    const tempOverrideConfig = join(tmpdir(), `gulei-ops-build-override-${process.pid}.json`);
    writeFileSync(tempOverrideConfig, `${JSON.stringify({ version }, null, 4)}\n`, 'utf8');

    const tauriBin = join(REPO_ROOT, 'node_modules', '.bin', 'tauri');
    const tauriArgs = ['build', ...passthrough, '--config', tempOverrideConfig];

    let exitCode = 1;
    try {
        const result = spawnSync(tauriBin, tauriArgs, {
            cwd: REPO_ROOT,
            env,
            stdio: 'inherit',
        });
        if (result.error) {
            console.error(`${LOG_PREFIX} 启动 tauri CLI 失败：${result.error.message}`);
            exitCode = 1;
        } else {
            exitCode = result.status ?? 1;
        }
    } finally {
        rmSync(tempOverrideConfig, { force: true });
    }

    process.exit(exitCode);
};

const entryPath = process.argv[1] ? resolve(process.argv[1]) : '';
if (entryPath === fileURLToPath(import.meta.url)) {
    run();
}
