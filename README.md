# gulei-ops

轻量级 macOS 原生运维工作区客户端，基于 Tauri 2（Rust）与 Vue 3 + TypeScript + xterm.js 构建。

## 核心能力

- **直读 `~/.ssh/config`**：自动解析本机 SSH 主机配置，支持自定义端口、RSA / Ed25519 私钥、`ssh-agent` 与内存级密钥密码解锁，无需重复录入凭据。
- **工作区一键分屏与分组管理**：以项目工作区为入口，支持按自定义分组折叠归类、组内/跨组拖拽移动与整组排序；点选即打开预设分屏布局（支持 1~N 个面板，内置「前端 + 后端 + 状态」模板），终端连上后自动切换至配置的初始目录并执行可选启动命令。
- **单连接 SSH 多路复用**：同一工作区内的多个终端与状态监控共享同一条 SSH 连接，切换已打开工作区标签保持会话不断开，关闭标签自动释放连接。
- **零 Agent 实时监控**：复用 SSH 连接定时读取目标主机 `/proc/stat`、`/proc/loadavg`、`/proc/meminfo`、`/proc/net/dev`、`nvidia-smi`、`docker ps -a` 与 `df`，实时展示 CPU、负载、内存曲线、NVIDIA GPU（有卡时自动展示各卡利用率、显存、温度、功耗与显存进程，无 GPU 自动隐藏）、网络上下行总流量双曲线、Docker 容器运行状态与全部磁盘挂载点占用，仅在打开时采集、不落盘历史数据。

## 下载与安装

前往 [GitHub Releases](https://github.com/youjunxiaji/gulei-ops/releases) 或 [软件下载中心](https://youjunxiaji.cn/apps/gulei-ops/) 下载对应芯片架构的 `.dmg` 安装包：

- **Apple 芯片（M1 / M2 / M3 / M4）**：`gulei-ops_<版本号>_aarch64.dmg`
- **Intel 芯片**：`gulei-ops_<版本号>_x64.dmg`

当前公开构建包未经过 Apple 开发者公证。
将 `gulei-ops.app` 拖入「应用程序」后，若 macOS 提示“已损坏”或“无法验证开发者”，请在终端执行以下命令移除隔离属性后重新打开：

```bash
xattr -cr /Applications/gulei-ops.app
```

## 开发端口

- 前端 Vite 开发服务器端口：`5185`（`http://127.0.0.1:5185`）

## 常用命令

```bash
# 安装前端依赖
npm install

# 启动 Tauri 桌面端开发模式
npm run tauri dev

# 前端类型检查与构建
npm run typecheck
npm run build

# Rust 静态检查与单元测试
cd src-tauri && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked

# 打包 macOS 原生应用（源码固定占位版本 0.0.0，支持 --version、GULEI_OPS_VERSION 或 HEAD 的 vX.Y.Z 标签；如需 .dmg 镜像加 --bundles dmg）
npm run tauri:build -- --version X.Y.Z
```

## 发版工作流

- 推送 `vX.Y.Z` 语义化版本标签后，GitHub Actions（[release.yml](.github/workflows/release.yml)）会自动运行前端与 Rust 全量校验、分别在 `macos-15` 与 `macos-15-intel` 上构建 `aarch64` 与 `x64` 双架构 `.dmg`，并生成 `SHA256SUMS.txt` 发布至 GitHub Release。

## 配置文件位置

- SSH 主机源：`~/.ssh/config`（只读）
- 工作区配置：`~/Library/Application Support/com.gulei.ops/workspaces.json`

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
