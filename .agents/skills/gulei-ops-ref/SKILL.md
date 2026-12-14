---
name: gulei-ops-ref
description: "理解、排查或修改 gulei-ops 的 SSH 连接复用、终端 PTY、实时状态监控、工作区持久化或前后端 IPC 契约时使用。先按模块查参考，再核对源码。"
---

# gulei-ops 架构与模块参考

## 工作方式

1. 根据任务关键词从下方索引读取对应参考，再按「关键文件路径」核对源码；跨前后端改动时先核对 IPC 契约参考。
2. 涉及界面布局、配色、字体、终端外观或交互状态时使用 `gulei-ops-ui-style`。
3. 编写测试、执行静态校验、真机联调或打包 macOS `.app` 时使用 `gulei-ops-verify`。

## 模块索引

| 模块 | 任务关键词 | 参考 |
|---|---|---|
| 架构与 IPC 契约 | 22 个 Tauri 命令、Channel 事件流、错误码、私钥密码联动、关闭守卫、前后端类型对齐 | [架构与 IPC 契约](references/architecture-ipc.md) |
| SSH 配置与终端 PTY | `~/.ssh/config` 解析、SshPool 多路复用、RSA 哈希协商、ssh-agent、PTY 防死锁、启动目录 cd | [SSH 与终端 PTY](references/ssh-and-pty.md) |
| 实时监控与工作区存储 | `/proc`、`df` 与 `docker ps` 单命令采集、200ms 首次双采样、旧内核回退、`workspaces.json` 原子保存 | [实时监控与工作区存储](references/monitor-and-store.md) |

## 参考维护

- 只记录当前架构契约、影响正确性的非显然设计原因与关键文件路径。
- 具体字段定义、枚举成员和默认值直接以源码为准，不在文档里逐项抄写实现。
- 通用工程约束链接[项目规则](../../../AGENTS.md)，视觉规范链接 `gulei-ops-ui-style`；本次改动影响参考内容时同步更新。
