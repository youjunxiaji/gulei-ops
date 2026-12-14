# 架构与 IPC 契约

前后端全部通信走 Tauri v2 IPC（`invoke` + `ipc::Channel`），前端统一经 `src/services/tauriApi.ts` 调用，后端命令统一注册在 `src-tauri/src/lib.rs`。

## 关键文件路径

- 前端契约与枚举：`src/types/ops.ts`、`src/types/ui.ts`
- 前端 IPC 封装：`src/services/tauriApi.ts`
- 前端状态与密码广播：`src/stores/workspaceStore.ts`
- 后端入口与命令注册：`src-tauri/src/lib.rs`、`src-tauri/src/main.rs`

## 22 个 IPC 命令总览

Tauri v2 自动把 Rust `snake_case` 参数名映射为前端 `camelCase`。

| 分类 | 命令名 | 用途 |
|---|---|---|
| 主机与工作区 | `list_ssh_hosts` | 实时解析 `~/.ssh/config` 返回主机列表 |
| 主机与工作区 | `list_workspaces` | 读取 `workspaces.json` 返回全部工作区 |
| 主机与工作区 | `save_workspace` | 新增或更新工作区（空 ID 自动分配 UUID v4） |
| 主机与工作区 | `delete_workspace` | 按 ID 删除工作区 |
| 主机与工作区 | `update_panel_ratios` | 持久化分屏拖拽后的各面板宽度比例 |
| 主机与工作区 | `reorder_workspaces` | 按传入 ID 列表重排并持久化工作区自定义顺序 |
| 主机与工作区 | `move_workspace_to_group` | 原子更新指定工作区的所属分组并按传入 ID 顺序重排（空分组名表示移至未分组） |
| 主机与工作区 | `rename_workspace_group` | 批量重命名工作区分组（目标名称为空时解散分组，目标已存在时合并分组） |
| 主机与工作区 | `assign_workspace_group` | 批量将指定多个工作区归入目标分组（单次原子写盘） |
| 主机与工作区 | `touch_workspace` | 更新工作区 `lastUsedAt`（毫秒时间戳）并返回最新对象 |
| 终端 PTY | `open_terminal` | 在复用 SSH 连接上打开 PTY 会话并绑定 `TerminalEvent` Channel |
| 终端 PTY | `write_terminal` | 向 PTY 写入终端输入（UTF-8 `data`，兼容可选 `dataBase64`） |
| 终端 PTY | `resize_terminal` | 同步远程 PTY 行列尺寸 |
| 终端 PTY | `close_terminal` | 关闭终端会话并释放一次 SSH 连接引用 |
| 实时监控 | `start_monitor` | 启动复用 SSH 连接的实时指标采样流并绑定 `MonitorEvent` Channel |
| 实时监控 | `refresh_monitor` | 立即触发一次即时采样 |
| 实时监控 | `set_monitor_paused` | 暂停或恢复监控定时采样 |
| 实时监控 | `stop_monitor` | 停止采样任务并释放一次 SSH 连接引用 |
| 实时监控 | `inspect_docker_container` | 复用 SSH 连接按需只读采集单个 Docker 容器配置详情与实时资源占用 |
| 认证缓存 | `clear_host_passphrase` | 清除后端内存中指定主机的私钥密码缓存 |
| 窗口守卫 | `register_close_guard` | 注册窗口关闭与退出应用的二次确认 `CloseRequestEvent` Channel |
| 窗口守卫 | `confirm_close_app` | 用户确认后清理全部远程会话并关闭主窗口或退出应用 |

## 事件流与错误码约定

- `TerminalEvent` 与 `MonitorEvent` 在 Rust 侧均使用 `#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "event", content = "data")]`，对应前端 `event` + `data` 判别联合。
- 结构化错误码在 `src-tauri/src/ssh_pool.rs` 与 `src/types/ops.ts` 的 `ErrorCode` 保持一致：`PASSPHRASE_REQUIRED`、`AUTH_FAILED`、`CONNECT_FAILED`、`HOST_NOT_FOUND`、`CHANNEL_ERROR`。
- 连接初始阶段失败时，后端会同时向 `Channel` 发送 `error` 事件并返回带 `CODE: message` 前缀的 `Err`；前端在 `TerminalPane.vue` / `MonitorPane.vue` 中通过 `channelHandledError` 防止重复弹窗提示。
- 私钥需要密码时，用户在工作区任一面板输入后，`workspaceStore` 更新内存中的 `hostPassphrases` 并递增该主机的版本号，同工作区其他等待密码的终端/监控面板自动触发重连解锁；密码仅存内存、不写磁盘。

## 原生菜单与窗口关闭清理

- `src-tauri/src/lib.rs` 通过 `build_app_menu` 定制系统菜单，保留标准 App / File / Edit / View / Window / Help 项，移除默认绑定 `Cmd+W` 的 `PredefinedMenuItem::close_window`，改将关闭窗口绑定为 `Cmd+Shift+W`、退出绑定为 `Cmd+Q` 并统一经 `CloseRequestEvent` Channel 交由前端判断：存在已打开工作区标签时弹窗二次确认并告知受影响标签，无打开标签时立即回调 `confirm_close_app` 直接关闭退出；`Cmd+W` 则留给前端触发当前标签关闭确认。
- 当 `close_guard_channel` 已注册且尚未确认放行时，`WindowEvent::CloseRequested`（红绿灯、`Cmd+Shift+W`）、`Quit` 菜单（`Cmd+Q`）与 `RunEvent::ExitRequested`（Dock 右键退出）均会拦截并推送 `CloseRequestEvent`；若前端尚未就绪或通道失效则直接清理并放行，避免应用卡死。
- 用户确认退出调用 `confirm_close_app` 或窗口最终销毁触发 `WindowEvent::Destroyed` 时，自动调用 `terminal_manager.close_all()` 与 `monitor_manager.stop_all()`，确保所有远程 Channel 与 SSH 连接优雅断开。
