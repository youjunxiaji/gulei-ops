use crate::ssh_pool::{PooledSession, SshAppError, SshPool, CODE_CHANNEL_ERROR};
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use russh::ChannelMsg;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::Channel as TauriChannel;
use tokio::sync::mpsc;
use uuid::Uuid;

const STARTUP_FALLBACK_DELAY: Duration = Duration::from_millis(250);

// 推送给前端终端组件的实时事件。
#[derive(Clone, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "event",
    content = "data"
)]
pub enum TerminalEvent {
    Connected { session_id: String },
    Output { data_base64: String },
    Closed { reason: String },
    Error { code: String, message: String },
}

enum TerminalCommand {
    Write(Vec<u8>),
    Resize { cols: u32, rows: u32 },
    Close,
}

// 打开终端面板的入参结构。
pub struct OpenTerminalOptions {
    pub host_alias: String,
    pub cols: u32,
    pub rows: u32,
    pub startup_dir: String,
    pub startup_cmd: String,
    pub passphrase: Option<String>,
}

// 管理所有活跃 PTY 终端会话的命令通道。
pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, mpsc::UnboundedSender<TerminalCommand>>>>,
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    // 建立交互式 SSH PTY 会话并启动后台读写转发任务。
    pub async fn open(
        &self,
        ssh_pool: Arc<SshPool>,
        options: OpenTerminalOptions,
        on_event: TauriChannel<TerminalEvent>,
    ) -> Result<String, String> {
        let (pooled, mut ssh_channel) = match acquire_and_open_channel(
            &ssh_pool,
            &options.host_alias,
            options.passphrase.as_deref(),
        )
        .await
        {
            Ok(pair) => pair,
            Err(err) => {
                let _ = on_event.send(TerminalEvent::Error {
                    code: err.code.to_string(),
                    message: err.message.clone(),
                });
                return Err(err.to_string());
            }
        };

        let cols = options.cols.max(1);
        let rows = options.rows.max(1);

        if let Err(err) = ssh_channel
            .request_pty(true, "xterm-256color", cols, rows, 0, 0, &[])
            .await
        {
            let _ = ssh_channel.close().await;
            ssh_pool.release(&pooled.host_alias, pooled.handle_id).await;
            let app_err = SshAppError::channel_error(format!("申请远程 PTY 失败: {err}"));
            let _ = on_event.send(TerminalEvent::Error {
                code: app_err.code.to_string(),
                message: app_err.message.clone(),
            });
            return Err(app_err.to_string());
        }

        if let Err(err) = ssh_channel.request_shell(true).await {
            let _ = ssh_channel.close().await;
            ssh_pool.release(&pooled.host_alias, pooled.handle_id).await;
            let app_err = SshAppError::channel_error(format!("启动远程 Shell 失败: {err}"));
            let _ = on_event.send(TerminalEvent::Error {
                code: app_err.code.to_string(),
                message: app_err.message.clone(),
            });
            return Err(app_err.to_string());
        }

        let session_id = Uuid::new_v4().to_string();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<TerminalCommand>();
        if let Ok(mut guard) = self.sessions.lock() {
            guard.insert(session_id.clone(), cmd_tx);
        }

        let _ = on_event.send(TerminalEvent::Connected {
            session_id: session_id.clone(),
        });

        let sessions_ref = Arc::clone(&self.sessions);
        let task_session_id = session_id.clone();
        let mut startup_seq = build_startup_sequence(&options.startup_dir, &options.startup_cmd);

        tokio::spawn(async move {
            let startup_timer = tokio::time::sleep(STARTUP_FALLBACK_DELAY);
            tokio::pin!(startup_timer);

            let mut transport_broken = false;
            let mut close_reason = "终端会话已关闭".to_string();

            loop {
                tokio::select! {
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(TerminalCommand::Write(bytes)) => {
                                if !bytes.is_empty() {
                                    if let Err(err) = ssh_channel.data(bytes.as_slice()).await {
                                        transport_broken = true;
                                        close_reason = format!("写入终端失败: {err}");
                                        break;
                                    }
                                }
                            }
                            Some(TerminalCommand::Resize { cols, rows }) => {
                                let _ = ssh_channel
                                    .window_change(cols.max(1), rows.max(1), 0, 0)
                                    .await;
                            }
                            Some(TerminalCommand::Close) | None => {
                                let _ = ssh_channel.eof().await;
                                let _ = ssh_channel.close().await;
                                close_reason = "终端会话已关闭".to_string();
                                break;
                            }
                        }
                    }
                    msg = ssh_channel.wait() => {
                        match msg {
                            Some(ChannelMsg::Data { data }) => {
                                let data_base64 = BASE64_STANDARD.encode(&data);
                                let _ = on_event.send(TerminalEvent::Output { data_base64 });

                                if let Some(seq) = startup_seq.take() {
                                    if let Err(err) = ssh_channel.data(seq.as_bytes()).await {
                                        transport_broken = true;
                                        close_reason = format!("发送启动命令失败: {err}");
                                        break;
                                    }
                                }
                            }
                            Some(ChannelMsg::ExtendedData { data, .. }) => {
                                let data_base64 = BASE64_STANDARD.encode(&data);
                                let _ = on_event.send(TerminalEvent::Output { data_base64 });
                            }
                            Some(ChannelMsg::ExitStatus { exit_status }) => {
                                close_reason = format!("远程 Shell 已退出（状态码 {exit_status}）");
                            }
                            Some(ChannelMsg::Eof) => {
                                break;
                            }
                            Some(ChannelMsg::Close) | None => {
                                if pooled.handle.is_closed() {
                                    transport_broken = true;
                                    close_reason = "SSH 连接已断开".to_string();
                                }
                                break;
                            }
                            Some(_) => {}
                        }
                    }
                    () = &mut startup_timer, if startup_seq.is_some() => {
                        if let Some(seq) = startup_seq.take() {
                            if let Err(err) = ssh_channel.data(seq.as_bytes()).await {
                                transport_broken = true;
                                close_reason = format!("发送启动命令失败: {err}");
                                break;
                            }
                        }
                    }
                }
            }

            if let Ok(mut guard) = sessions_ref.lock() {
                guard.remove(&task_session_id);
            }

            let _ = on_event.send(TerminalEvent::Closed {
                reason: close_reason,
            });

            if transport_broken || pooled.handle.is_closed() {
                ssh_pool
                    .invalidate(&pooled.host_alias, pooled.handle_id)
                    .await;
            } else {
                ssh_pool.release(&pooled.host_alias, pooled.handle_id).await;
            }
        });

        Ok(session_id)
    }

    // 向指定终端会话写入字节数据。
    pub fn write(&self, session_id: &str, bytes: Vec<u8>) -> Result<(), String> {
        let sender = self
            .sessions
            .lock()
            .map_err(|_| "终端会话表锁异常".to_string())?
            .get(session_id)
            .cloned()
            .ok_or_else(|| format!("{CODE_CHANNEL_ERROR}: 终端会话不存在或已关闭"))?;

        sender
            .send(TerminalCommand::Write(bytes))
            .map_err(|_| format!("{CODE_CHANNEL_ERROR}: 终端输入通道已关闭"))
    }

    // 调整指定终端会话的 PTY 窗口行列尺寸。
    pub fn resize(&self, session_id: &str, cols: u32, rows: u32) -> Result<(), String> {
        let sender = self
            .sessions
            .lock()
            .map_err(|_| "终端会话表锁异常".to_string())?
            .get(session_id)
            .cloned()
            .ok_or_else(|| format!("{CODE_CHANNEL_ERROR}: 终端会话不存在或已关闭"))?;

        sender
            .send(TerminalCommand::Resize { cols, rows })
            .map_err(|_| format!("{CODE_CHANNEL_ERROR}: 终端调整尺寸通道已关闭"))
    }

    // 关闭指定终端会话。
    pub fn close(&self, session_id: &str) -> Result<(), String> {
        let sender = self
            .sessions
            .lock()
            .map_err(|_| "终端会话表锁异常".to_string())?
            .remove(session_id);

        if let Some(tx) = sender {
            let _ = tx.send(TerminalCommand::Close);
        }
        Ok(())
    }

    // 在应用退出或窗口关闭时关闭全部终端会话。
    pub fn close_all(&self) {
        let senders: Vec<_> = match self.sessions.lock() {
            Ok(mut guard) => guard.drain().map(|(_, tx)| tx).collect(),
            Err(_) => return,
        };
        for tx in senders {
            let _ = tx.send(TerminalCommand::Close);
        }
    }
}

// 从连接池获取会话并打开 SSH 通道，若复用句柄已静默断开则自动淘汰重试一次。
async fn acquire_and_open_channel(
    ssh_pool: &SshPool,
    host_alias: &str,
    passphrase: Option<&str>,
) -> Result<(PooledSession, russh::Channel<russh::client::Msg>), SshAppError> {
    let pooled = ssh_pool.acquire(host_alias, passphrase).await?;
    match pooled.handle.channel_open_session().await {
        Ok(channel) => Ok((pooled, channel)),
        Err(first_err) => {
            ssh_pool.invalidate(&pooled.host_alias, pooled.handle_id).await;
            if pooled.reused {
                let fresh = ssh_pool.acquire(host_alias, passphrase).await?;
                match fresh.handle.channel_open_session().await {
                    Ok(channel) => Ok((fresh, channel)),
                    Err(second_err) => {
                        ssh_pool.invalidate(&fresh.host_alias, fresh.handle_id).await;
                        Err(SshAppError::channel_error(format!(
                            "打开 SSH 终端通道失败: {second_err}"
                        )))
                    }
                }
            } else {
                Err(SshAppError::channel_error(format!(
                    "打开 SSH 终端通道失败: {first_err}"
                )))
            }
        }
    }
}

// 构造终端首次就绪后自动执行的切换目录与启动命令序列。
pub fn build_startup_sequence(startup_dir: &str, startup_cmd: &str) -> Option<String> {
    let dir = startup_dir.trim();
    let cmd = startup_cmd.trim();
    if dir.is_empty() && cmd.is_empty() {
        return None;
    }

    let mut sequence = String::new();
    if !dir.is_empty() {
        if dir == "~" {
            sequence.push_str("cd ~ && clear\n");
        } else if let Some(rest) = dir.strip_prefix("~/") {
            let escaped = single_quote_escape(rest);
            sequence.push_str(&format!("cd ~/'{escaped}' && clear\n"));
        } else {
            let escaped = single_quote_escape(dir);
            sequence.push_str(&format!("cd '{escaped}' && clear\n"));
        }
    }
    if !cmd.is_empty() {
        sequence.push_str(cmd);
        sequence.push('\n');
    }

    Some(sequence)
}

fn single_quote_escape(input: &str) -> String {
    input.replace('\'', "'\\''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_startup_sequence_safely() {
        assert_eq!(build_startup_sequence("", ""), None);
        assert_eq!(build_startup_sequence("   ", "\t "), None);

        assert_eq!(
            build_startup_sequence("/var/log/app", ""),
            Some("cd '/var/log/app' && clear\n".to_string())
        );

        assert_eq!(
            build_startup_sequence("", "tail -f app.log"),
            Some("tail -f app.log\n".to_string())
        );

        assert_eq!(
            build_startup_sequence("/opt/it's here", "ls -la"),
            Some("cd '/opt/it'\\''s here' && clear\nls -la\n".to_string())
        );

        assert_eq!(
            build_startup_sequence("~/deploy/my'app", "docker ps"),
            Some("cd ~/'deploy/my'\\''app' && clear\ndocker ps\n".to_string())
        );

        assert_eq!(
            build_startup_sequence("~", ""),
            Some("cd ~ && clear\n".to_string())
        );
    }

    #[test]
    fn serializes_terminal_events_matching_typescript_contract() {
        let connected = serde_json::to_value(TerminalEvent::Connected {
            session_id: "sess-1".to_string(),
        })
        .unwrap();
        assert_eq!(connected["event"], "connected");
        assert_eq!(connected["data"]["sessionId"], "sess-1");

        let output = serde_json::to_value(TerminalEvent::Output {
            data_base64: "aGVsbG8=".to_string(),
        })
        .unwrap();
        assert_eq!(output["event"], "output");
        assert_eq!(output["data"]["dataBase64"], "aGVsbG8=");

        let closed = serde_json::to_value(TerminalEvent::Closed {
            reason: "eof".to_string(),
        })
        .unwrap();
        assert_eq!(closed["event"], "closed");
        assert_eq!(closed["data"]["reason"], "eof");

        let error = serde_json::to_value(TerminalEvent::Error {
            code: "PASSPHRASE_REQUIRED".to_string(),
            message: "需要密码".to_string(),
        })
        .unwrap();
        assert_eq!(error["event"], "error");
        assert_eq!(error["data"]["code"], "PASSPHRASE_REQUIRED");
        assert_eq!(error["data"]["message"], "需要密码");
    }
}
