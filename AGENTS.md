# AGENTS.md

## Project Overview

`gulei-ops` 是面向 macOS 的轻量级运维工作区桌面客户端，采用 Tauri 2（Rust）后端与 Vue 3 + TypeScript + Naive UI（按需引入）+ xterm.js + uPlot 前端。

- `src/`：Vue 3 前端界面、状态存储、样式令牌与 Tauri IPC 调用层。
- `src-tauri/`：Rust 后端，承载 SSH 配置解析、工作区持久化、SSH 连接复用池、PTY 流转发与实时状态采集。
- `.agents/skills/`：项目领域技能与模块架构参考文档。

## Build, Test, and Packaging Commands

按改动涉及的前端或后端执行；纯文档修改核对链接、规则一致性与 Skill 格式即可。

后端（在 `src-tauri/` 目录执行）：

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

前端（在项目根目录执行）：

```bash
npm run typecheck
npm run build
```

桌面联调与打包（在项目根目录执行）：

```bash
npm run tauri dev
npm run tauri build
```

本机打包安装时，`npm run tauri build` 默认仅生成 `.app`（不构建 `.dmg` 以免弹出 Finder 挂载窗口）；完成后覆盖安装到 `/Applications/gulei-ops.app`，使用本机固定自签名证书 `gulei-ops Local Code Sign` 对整个 bundle 重新签名以保持 macOS 本地网络权限稳定，最后删除 `src-tauri/target/release/bundle/` 临时产物，完整步骤见 [gulei-ops-verify](.agents/skills/gulei-ops-verify/SKILL.md)。

## Skills and Reference Routing

| 内容 | 维护位置 |
|---|---|
| 技术栈、架构边界、命名、命令与前后端约定 | 本文件（`AGENTS.md`） |
| 任务适用范围、资料路由、工作流程 | `.agents/skills/*/SKILL.md` |
| IPC 契约、SSH/PTY/监控实现细节与非显然原因 | 对应 Skill 的 `references/` |
| 字段、枚举、Props、样式常量和配置值 | 代码与配置 |

同一约定只在一处完整维护，其他位置简述并链接。
代码说明当前行为，规则约束本次开发；两者不一致时如实指出，不把旧实现当规范，也不把文档写成尚未实现的目标。
修改影响参考文档描述的 IPC 命令、状态流、SSH 复用策略、监控口径或样式约定时，同步对应参考。

| 任务 | 先读 |
|---|---|
| 理解、排查或修改 SSH 连接、终端 PTY、实时监控、工作区存储或 IPC 契约 | [gulei-ops-ref](.agents/skills/gulei-ops-ref/SKILL.md)：查对应模块参考，再核对源码 |
| 实现、修改或审查 Vue 桌面界面、分屏、终端外观、监控卡片或弹窗 | [gulei-ops-ui-style](.agents/skills/gulei-ops-ui-style/SKILL.md)：按桌面工作台标准与基准文件实现 |
| 编写测试、执行全套校验、真机联调验收或打包 macOS 安装包 | [gulei-ops-verify](.agents/skills/gulei-ops-verify/SKILL.md)：按场景选择验证与打包流程 |

## Project Boundaries and Security

- 开发端口：前端 Vite `5185`（`http://127.0.0.1:5185`）；后端走 Tauri IPC，无独立 HTTP 服务端口。
- 主机信息只读解析 `~/.ssh/config`，不重复维护独立主机表，绝不将私钥内容或密钥密码写入磁盘配置。
- 单工作区绑定单个 SSH 主机（不跨主机），工作区持久化至应用配置目录的 `workspaces.json`（macOS 为 `~/Library/Application Support/com.gulei.ops/workspaces.json`）。
- 状态监控仅在工作区打开时实时采样，不后台常驻、不落盘历史时序数据、不在目标服务器安装 Agent。

## Backend Conventions (Rust / Tauri 2)

- Rust 层保持职责薄而聚焦，只承载 SSH 配置解析、工作区持久化、SSH 连接复用池、PTY 流转发与实时状态采集，不把界面编排下沉到后端。
- 同主机的多个终端与监控面板必须经 `SshPool` 共享同一条 SSH 连接，使用每主机独立异步锁避免并发重复握手，引用计数归零时释放连接，连接异常时立即 `invalidate`。
- 高频终端输出与实时监控快照统一通过 Tauri v2 `ipc::Channel` 推送，不使用全局 `app.emit`。
- 跨 IPC 结构体与事件枚举严格对齐 `src/types/ops.ts`，`serde` 统一 `camelCase`；含数字后缀的字段（如 `load1m`、`load5m`、`load15m`）显式写 `#[serde(rename = "...")]`。
- 终端输出字节流经 Base64 传输，避免 UTF-8 / 中文字符跨 TCP 分片截断乱码；启动目录 `cd` 必须做单引号安全转义。
- `workspaces.json` 统一 4 空格缩进，采用同目录 `.tmp` 文件加 `rename` 原子替换写入。
- 所有文件解析与指标解析逻辑拆出纯函数，在对应模块内编写单元测试，测试不连接真实远程主机。

## Frontend Conventions (Vue 3 / TypeScript)

- 通用浮层、详情表、页签、标签与超长文本悬浮提示（`NTabs`、`NDrawer`、`NDescriptions`、`NTag`、`NEllipsis`、`NTooltip`、`NProgress` 等）按需引入 `naive-ui`，通过 `App.vue` 顶层 `NConfigProvider` 对接 `themeStore` 浅/暗色覆写；核心定制区（macOS 顶栏壳、分屏、`xterm.js` 终端、`uplot` 实时折线图）保持轻量原生实现。样式使用 `<style scoped>` 与 `src/styles/tokens.css` 语义变量，图标统一来自 `@lucide/vue`（不用 Emoji 当图标）。
- 前端外观默认跟随系统（浅色 / 暗色自动切换，不提供手动切换入口），CSS 通过 `src/styles/tokens.css` 的 `@media (prefers-color-scheme: light)` 适配，终端、图表与 Naive UI 主题通过 `src/stores/themeStore.ts` 同步更新。
- 跨模块数据结构与 IPC 枚举集中维护在 `src/types/ops.ts`，前端专用枚举维护在 `src/types/ui.ts`；凡已定义枚举的值一律用枚举类型，不写裸字符串或魔法数字。
- 函数统一使用 `const` 箭头函数定义，不使用 `function` 声明或表达式；全部源码与配置文件统一 4 空格缩进。
- 已打开的工作区标签与分屏单面板最大化均通过 `v-show` 保活，切换标签或放大单面板时不销毁正在运行的终端和监控会话。
- 终端使用内嵌 `GuleiNerdMono`（`src/styles/fonts.css`）承载 Powerlevel10k / Nerd Font 图标并回退 `PingFang SC`；初始化 `xterm.js` 与 `WebglAddon` 前必须先等待 `document.fonts.load` 完成。
- 顶部标签栏为 macOS Overlay 红绿灯预留左侧安全区，仅在空白拖拽区标注 `data-tauri-drag-region`，不覆盖可交互按钮与标签。
- `localStorage` 键名统一以 `gulei-ops:` 为前缀。
