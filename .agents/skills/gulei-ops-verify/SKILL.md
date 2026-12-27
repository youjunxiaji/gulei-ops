---
name: gulei-ops-verify
description: "在 gulei-ops 中编写或运行 Rust 单元测试、前端类型与构建检查、真机 SSH 联调验收或打包 macOS 原生应用时使用。"
---

# gulei-ops 验证与发布

架构与接口预期先查 [gulei-ops-ref](../gulei-ops-ref/SKILL.md)，界面标准查 [gulei-ops-ui-style](../gulei-ops-ui-style/SKILL.md)，完整命令沿用[项目规则](../../../AGENTS.md)。

## 验证分层

| 场景 | 执行方式 | 边界说明 |
|---|---|---|
| Rust 后端逻辑与契约改动 | `cargo test` + `cargo clippy --all-targets -- -D warnings` | 纯单元测试隔离运行，不连接真实远程主机 |
| Vue 前端组件、样式与状态改动 | `npm run typecheck` + `npm run build` | 检查严格类型、字体资源打包与 4 空格/`const` 箭头函数规范 |
| 真实 SSH 连接、终端交互与实时曲线验收 | 用户本地运行 `npm run tauri dev` 实测反馈 | 不启动无头浏览器自动化；按需在前端加临时日志定位，排障后清除 |
| 交付原生桌面应用 | [项目构建命令](../../../AGENTS.md#build-test-and-packaging-commands) | 按下文核对签名和资源 |

## 自动化测试规范

- Rust 单测写在对应模块 `#[cfg(test)] mod tests` 中，重点覆盖：
    - `ssh_config.rs`：通配符过滤、多别名、重名块首值优先、`~/` 路径展开、注释、自定义端口与 `Host *` 默认值；
    - `workspace_store.rs`：使用 `std::env::temp_dir()` 隔离目录测试 CRUD、旧配置无 `group` 兼容反序列化、分组首尾空白裁剪、比例更新、`reorder` 顺序持久化、`move_to_group` 跨组移动与重排、`rename_group` 重命名/合并/解散、`assign_group` 批量分配分组、`touch` 与 4 空格 JSON 格式；
    - `ssh_pool.rs`：加密私钥缺密码/错密码识别、RSA 哈希协商判定、内存密码缓存与结构化错误码前缀；
    - `terminal.rs`：启动目录与命令的单引号安全转义、`TerminalEvent` JSON 字段命名；
    - `monitor.rs`：CPU 双采样差值与逻辑核数解析、旧内核无 `MemAvailable` 与无 PSI 回退、`/proc/net/dev` 物理网卡汇总/错包丢包率与虚拟桥接过滤、`df -B1` 与 `df -k` 换算、`docker ps -a` 状态与可用性回退、`nvidia-smi` 多卡指标/显存进程合并/`ps` 命令补全/无 GPU 及 `[N/A]` 字段回退、`load1m`/`load5m`/`load15m` 及网络/PSI/GPU 字段序列化。
- 修改任何跨 IPC 字段或事件枚举时，必须同步补齐或更新 `serde_json::to_value` 断言，确保与 `src/types/ops.ts` 字节级一致。

## 真机联调与生产安全边界

- 实测连接生产机（如 `10.0.3.198-gl`）时，严格遵守 `~/Documents/gulei-servers/` 对应机器手册：仅做只读终端连接、目录切换与状态观察，**绝不擅自重启服务、修改生产文件或清理日志**。
- 真机验收清单：
    1. SSH 主机抽屉正确列出 `~/.ssh/config` 全部主机，点击刷新可热更新；
    2. 点选工作区后多面板一次 SSH 握手连上，终端自动进入 `startupDir` 且 Powerlevel10k 图标与中文正常渲染；
    3. 拖拽分屏宽度与单面板最大化时终端行列自动重适配，重启后保留分屏比例；
    4. 状态监控首帧即显示非零真实 CPU 使用率与网络下行/上行总速率趋势，有 GPU 主机自动展示各卡利用率、显存、温度、功耗与显存进程而无 GPU 主机自动隐藏，Docker 容器状态与全部磁盘挂载点列表、暂停/恢复与手动刷新正常；
    5. 多工作区标签切换不断线，关闭标签后释放对应连接。

## macOS 打包与安装

打包前依次通过[项目规则](../../../AGENTS.md#build-test-and-packaging-commands)中的前端两项和后端两项检查。
本机打包与安装遵循全局 `gulei-macos-app` Skill。

- `package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 及对应锁文件中的应用版本固定为占位值 `0.0.0`，发版时不改写。
- 统一通过 `npm run tauri:build`（即 `scripts/run-tauri-build.mjs`）执行打包，版本号按 `--version X.Y.Z` → 环境变量 `GULEI_OPS_VERSION` → 当前 `HEAD` 精确匹配的 `vX.Y.Z` Git Tag 顺序解析，必须为非零语义化版本，并通过临时 `--config` JSON 文件覆盖 `version`。
- 产物为 `src-tauri/target/release/bundle/macos/gulei-ops.app`，Bundle ID 为 `com.gulei.ops`。
- 本机安装版使用登录钥匙串中已信任的固定签名身份 `gulei-ops Local Code Sign`，并确认签名绑定 `Info.plist`，保持本地网络权限稳定。
- 核对应用图标、内置字体 `GuleiNerdMono` 和 `Info.plist` 中的 `NSLocalNetworkUsageDescription`。

## GitHub Actions 发版与同步至 gulei-home

对外分发采用 GitHub Actions 构建双架构（`aarch64` + `x64`）DMG 发布至 GitHub Release，再由本机经 `gulei-home` CLI 推送到个人下载中心的流程。

1. 推送 `vX.Y.Z` 标签触发 `.github/workflows/release.yml`，等待 `verify`、`build`（`macos-15` 与 `macos-15-intel`）与 `release` 全部通过。
2. 在临时目录拉取目标版本的双架构 `.dmg` 产物：
    ```bash
    gh release download vX.Y.Z -R youjunxiaji/gulei-ops -p '*.dmg' -D /tmp/gulei-ops-vX.Y.Z
    ```
3. 首次上架先使用 `gulei-home app create gulei-ops ... --icon src-tauri/icons/icon.png --dry-run` 演练创建，随后按常规发版先演练再推送（`--notes` 中附带未公证 `xattr -cr /Applications/gulei-ops.app` 提示）：
    ```bash
    gulei-home push gulei-ops X.Y.Z /tmp/gulei-ops-vX.Y.Z/*.dmg --notes "..." --dry-run
    gulei-home push gulei-ops X.Y.Z /tmp/gulei-ops-vX.Y.Z/*.dmg --notes "..."
    ```
4. 推送完成并确认下载页校验值后清理 `/tmp/gulei-ops-vX.Y.Z`。
