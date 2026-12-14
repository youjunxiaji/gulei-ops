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
| 交付原生桌面应用 | `npm run tauri build` | 默认仅生成 macOS `.app`（避免 `.dmg` 弹出 Finder 挂载窗口）；需分发镜像时加 `-- --bundles dmg` |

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

## macOS 打包发布

1. 打包前依次通过 `npm run typecheck`、`npm run build`、`cargo test`、`cargo clippy --all-targets -- -D warnings`。
2. 在项目根目录执行 `npm run tauri build`，默认仅生成 `.app`（位于 `src-tauri/target/release/bundle/macos/gulei-ops.app`），不触发 `.dmg` 的 Finder 挂载排版窗口；如需对外分发镜像再执行 `npm run tauri build -- --bundles dmg`。
3. 确认应用图标（`src-tauri/icons/`）、内置字体（`src/assets/fonts/`）与 `src-tauri/Info.plist` 中的 `NSLocalNetworkUsageDescription` 已随打包生效。
4. 使用 `rm -rf /Applications/gulei-ops.app && ditto src-tauri/target/release/bundle/macos/gulei-ops.app /Applications/gulei-ops.app` 覆盖安装到本机 `/Applications/` 目录。
5. 使用本机登录钥匙串中已信任的固定自签名证书对整个 `.app` 重新签名，绑定 `Info.plist` 与稳定的 Bundle ID 身份（避免每次重打包后 macOS 撤销同网段局域网 SSH 所需的本地网络权限）：
    ```bash
    codesign --force --deep --sign "gulei-ops Local Code Sign" /Applications/gulei-ops.app
    codesign --verify --deep --strict --verbose=2 /Applications/gulei-ops.app
    ```
    若更换新开发机尚未创建该证书，可先通过 `security find-identity -v -p codesigning` 核对；不存在时使用 `/usr/bin/openssl` 生成 `CN=gulei-ops Local Code Sign`（带 `codeSigning` 扩展）的自签名证书，经 `security import` 导入登录钥匙串并以 `security add-trusted-cert -r trustRoot -p codeSign` 设为代码签名信任后再执行签名。
6. 确认 `/Applications/gulei-ops.app/Contents/MacOS` 与签名状态完好（`codesign -dvvv /Applications/gulei-ops.app` 显示 `Identifier=com.gulei.ops` 且 `Info.plist` 已绑定）后，删除临时产物目录 `src-tauri/target/release/bundle/`（保留 `target/release/` 编译缓存），避免 Spotlight、LaunchServices 与清理工具重复扫描。
