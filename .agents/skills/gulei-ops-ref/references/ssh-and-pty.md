# SSH 与终端 PTY

## 关键文件路径

- SSH 配置解析：`src-tauri/src/ssh_config.rs`
- 多路复用连接池：`src-tauri/src/ssh_pool.rs`
- PTY 会话管理：`src-tauri/src/terminal.rs`
- 前端终端组件：`src/components/TerminalPane.vue`

## `~/.ssh/config` 解析规则

- 解析逻辑集中在纯函数 `parse_ssh_config(content, home_dir, default_user)`，便于无外部依赖单测。
- 兼容大小写不敏感指令、`Key Value` 与 `Key=Value`、行首及引号外注释、`~/` 展开与引号剥离、单行多别名。
- 遵循 OpenSSH「首值优先」语义合并同名 `Host` 块，支持 `Host *` 作为全局默认值回退，自动忽略含 `*`/`?`/`!` 的通配符主机名及 `Match` 块。

## `SshPool` 单主机多路复用

- 按 `hostAlias` 维护活跃 `russh::client::Handle` 与引用计数；打开含多个终端与监控面板的工作区时，所有面板复用同一条 TCP/SSH 连接。
- 每个 `hostAlias` 持有独立异步锁（`connect_locks`），保证同一工作区 3 个面板并发初始化时只触发一次 SSH 握手，其余面板复用已建好的句柄。
- 连接配置开启 15 秒 keepalive（`keepalive_max = 3`）、无空闲超时、`TCP_NODELAY`。
- 认证策略：
    - 读取 `IdentityFile`（未配置时按序尝试默认密钥），对 RSA 密钥自动调用 `best_supported_rsa_hash()` 结合 `PrivateKeyWithHashAlg` 协商 `rsa-sha2-512` / `rsa-sha2-256`；
    - 兼容本机 `ssh-agent`（`SSH_AUTH_SOCK`），配置 `IdentitiesOnly yes` 时仅匹配指定密钥；
    - 识别 OpenSSH / PKCS#5 / PKCS#8 加密私钥缺密码或错密码错误，统一映射为 `PASSPHRASE_REQUIRED`。
- 生命周期：任一面板退出调用 `release` 递减引用计数，归零时断开底层连接；若底层句柄静默失效或发生传输错误，调用 `invalidate` 淘汰句柄，终端打开逻辑会自动重建连接并重试一次。

## `TerminalManager` PTY 流与启动命令

- 每个会话由独立 Tokio 任务持有 `russh::Channel`，外部 `write_terminal` / `resize_terminal` / `close_terminal` 通过 `mpsc::UnboundedSender` 发指令，避免与 `channel.wait()` 竞争锁导致死锁。
- 终端输出（`Data` 与 `ExtendedData`）以原始字节做 Base64 编码后通过 Tauri `Channel` 推给前端，前端解码为 `Uint8Array` 写入 `xterm.js`，避免中文等 UTF-8 多字节字符跨分片截断出现乱码。
- 启动目录与启动命令由 `build_startup_sequence(startup_dir, startup_cmd)` 构造：路径采用单引号安全转义（内部单引号替换为 `'\''`），生成 `cd '<dir>' && clear`，再追加可选 `startupCmd`；在收到首包提示符或 250ms 超时后仅注入一次，完整保留远程登录 shell（如 zsh、Oh My Zsh、Powerlevel10k、uv、nvm）的环境。
