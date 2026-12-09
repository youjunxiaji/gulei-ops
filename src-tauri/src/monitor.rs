use crate::ssh_pool::{PooledSession, SshAppError, SshPool, CODE_CHANNEL_ERROR};
use russh::ChannelMsg;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::ipc::Channel as TauriChannel;
use tokio::sync::mpsc;
use uuid::Uuid;

const DEFAULT_INTERVAL_MS: u64 = 2000;
const MIN_INTERVAL_MS: u64 = 500;
const INITIAL_SAMPLE_GAP: Duration = Duration::from_millis(200);
const EXEC_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CONSECUTIVE_ERRORS: u32 = 3;

const METRICS_COMMAND: &str = concat!(
    r#"printf '===STAT===\n'; head -n 1 /proc/stat; "#,
    r#"printf '===CORES===\n'; nproc 2>/dev/null || grep -c '^processor' /proc/cpuinfo 2>/dev/null || echo 1; "#,
    r#"printf '===LOAD===\n'; cat /proc/loadavg; "#,
    r#"printf '===MEM===\n'; cat /proc/meminfo; "#,
    r#"printf '===NET===\n'; cat /proc/net/dev 2>/dev/null || true; "#,
    r#"printf '===PSI===\n'; for f in cpu memory io; do if [ -r "/proc/pressure/$f" ]; then printf '%s ' "$f"; head -n 1 "/proc/pressure/$f" 2>/dev/null; fi; done; "#,
    r#"printf '===DISK===\n'; df -P -B1 -x tmpfs -x devtmpfs -x squashfs -x overlay 2>/dev/null || df -P -k; "#,
    r#"printf '===DOCKER===\n'; "#,
    r#"if PATH="$PATH:/usr/local/bin:/usr/sbin" command -v docker >/dev/null 2>&1; then "#,
    r#"docker_out=$(PATH="$PATH:/usr/local/bin:/usr/sbin" docker ps -a --format '{{.ID}}{{"\t"}}{{.Names}}{{"\t"}}{{.Image}}{{"\t"}}{{.State}}{{"\t"}}{{.Status}}{{"\t"}}{{.Ports}}' 2>&1); "#,
    r#"docker_rc=$?; "#,
    r#"if [ "$docker_rc" -eq 0 ]; then printf 'STATUS:OK\n'; [ -n "$docker_out" ] && printf '%s\n' "$docker_out"; else printf 'STATUS:ERR\n%s\n' "$docker_out"; fi; "#,
    r#"else printf 'STATUS:NOT_INSTALLED\n'; fi; "#,
    r#"printf '===GPU===\n'; "#,
    r#"if PATH="$PATH:/usr/local/bin:/usr/sbin:/usr/lib/wsl/lib" command -v nvidia-smi >/dev/null 2>&1; then "#,
    r#"gpu_out=$(PATH="$PATH:/usr/local/bin:/usr/sbin:/usr/lib/wsl/lib" nvidia-smi --query-gpu=index,uuid,name,driver_version,utilization.gpu,utilization.memory,memory.used,memory.total,temperature.gpu,power.draw,power.limit,fan.speed,pstate --format=csv,noheader,nounits 2>/dev/null); "#,
    r#"gpu_rc=$?; "#,
    r#"if [ "$gpu_rc" -eq 0 ] && [ -n "$gpu_out" ]; then "#,
    r#"printf 'STATUS:OK\n%s\n' "$gpu_out"; "#,
    r#"printf 'GPU_SECTION:APPS\n'; "#,
    r#"apps_out=$(PATH="$PATH:/usr/local/bin:/usr/sbin:/usr/lib/wsl/lib" nvidia-smi --query-compute-apps=gpu_uuid,pid,process_name,used_gpu_memory --format=csv,noheader,nounits 2>/dev/null); "#,
    r#"if [ -n "$apps_out" ]; then "#,
    r#"printf '%s\n' "$apps_out"; "#,
    r#"printf 'GPU_SECTION:PROCS\n'; "#,
    r#"gpu_pids=$(printf '%s\n' "$apps_out" | awk -F',' '{gsub(/^[ \t]+|[ \t]+$/, "", $2); if ($2 ~ /^[0-9]+$/) { if (seen[$2]++) next; out = out (out ? "," : "") $2 }} END { print out }'); "#,
    r#"if [ -n "$gpu_pids" ]; then ps -ww -o pid=,user=,args= -p "$gpu_pids" 2>/dev/null | awk '{ if (length($0) > 280) print substr($0, 1, 280); else print }' || true; fi; "#,
    r#"fi; "#,
    r#"else printf 'STATUS:NONE\n'; fi; "#,
    r#"else printf 'STATUS:NONE\n'; fi"#,
);

// 单个磁盘挂载点使用指标。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskMetric {
    pub mount_point: String,
    pub filesystem: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
    pub usage_percent: f64,
}

// Docker 容器运行状态枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockerContainerState {
    Running,
    Restarting,
    Paused,
    Created,
    Exited,
    Dead,
    Removing,
    Unknown,
}

// 远程主机 Docker 服务可用状态枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DockerAvailability {
    Available,
    NotInstalled,
    PermissionDenied,
    DaemonUnavailable,
    Error,
}

// 单个 Docker 容器基础状态指标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerContainerMetric {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: DockerContainerState,
    pub status: String,
    pub ports: String,
}

// 远程主机 Docker 容器状态汇总。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerOverview {
    pub availability: DockerAvailability,
    pub message: String,
    pub running_count: usize,
    pub total_count: usize,
    pub containers: Vec<DockerContainerMetric>,
}

// Linux PSI（Pressure Stall Information）10 秒窗口停顿占比（%）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureMetrics {
    pub cpu_some_avg10: Option<f64>,
    pub mem_some_avg10: Option<f64>,
    pub io_some_avg10: Option<f64>,
}

// 单个占用 GPU 显存的进程指标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuProcessMetric {
    pub pid: u32,
    pub process_name: String,
    pub user: String,
    pub command: String,
    pub used_mem_bytes: Option<u64>,
}

// 单张 NVIDIA GPU 实时指标。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuDeviceMetric {
    pub index: u32,
    pub uuid: String,
    pub name: String,
    pub utilization_percent: Option<f64>,
    pub mem_utilization_percent: Option<f64>,
    pub mem_used_bytes: Option<u64>,
    pub mem_total_bytes: Option<u64>,
    pub mem_usage_percent: Option<f64>,
    pub temperature_c: Option<f64>,
    pub power_draw_watts: Option<f64>,
    pub power_limit_watts: Option<f64>,
    pub fan_speed_percent: Option<f64>,
    pub pstate: String,
    pub processes: Vec<GpuProcessMetric>,
}

// 远程主机 NVIDIA GPU 实时监控汇总（无 GPU 主机为 None）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuOverview {
    pub driver_version: String,
    pub gpus: Vec<GpuDeviceMetric>,
}

// 单次 Linux 资源采集快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorSnapshot {
    pub timestamp_ms: u64,
    pub cpu_usage_percent: f64,
    pub cpu_cores: u32,
    #[serde(rename = "load1m")]
    pub load_1m: f64,
    #[serde(rename = "load5m")]
    pub load_5m: f64,
    #[serde(rename = "load15m")]
    pub load_15m: f64,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub mem_usage_percent: f64,
    pub net_rx_bytes_per_sec: f64,
    pub net_tx_bytes_per_sec: f64,
    pub net_error_per_sec: f64,
    pub pressure: PressureMetrics,
    pub gpu: Option<GpuOverview>,
    pub docker: DockerOverview,
    pub disks: Vec<DiskMetric>,
}

// 推送给前端监控面板的实时事件。
#[derive(Clone, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "event",
    content = "data"
)]
pub enum MonitorEvent {
    Connected { monitor_id: String },
    Snapshot(Box<MonitorSnapshot>),
    Error { code: String, message: String },
    Stopped { reason: String },
}

enum MonitorCommand {
    Refresh,
    SetPaused(bool),
    Stop,
}

#[derive(Debug, Default, Clone)]
pub struct PrevMetricsState {
    cpu: Option<CpuSample>,
    net: Option<NetSample>,
}

#[derive(Debug, Clone, Copy)]
struct CpuSample {
    total: u64,
    idle: u64,
}

#[derive(Debug, Clone, Copy)]
struct NetSample {
    timestamp_ms: u64,
    rx_bytes: u64,
    tx_bytes: u64,
    error_packets: u64,
}

// 管理所有活跃监控采集任务的控制通道。
pub struct MonitorManager {
    monitors: Arc<Mutex<HashMap<String, mpsc::UnboundedSender<MonitorCommand>>>>,
}

impl Default for MonitorManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MonitorManager {
    pub fn new() -> Self {
        Self {
            monitors: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    // 启动指定主机的定时资源监控采集任务。
    pub async fn start(
        &self,
        ssh_pool: Arc<SshPool>,
        host_alias: String,
        interval_ms: Option<u64>,
        passphrase: Option<String>,
        on_event: TauriChannel<MonitorEvent>,
    ) -> Result<String, String> {
        let pooled = match ssh_pool.acquire(&host_alias, passphrase.as_deref()).await {
            Ok(session) => session,
            Err(err) => {
                let _ = on_event.send(MonitorEvent::Error {
                    code: err.code.to_string(),
                    message: err.message.clone(),
                });
                return Err(err.to_string());
            }
        };

        let monitor_id = Uuid::new_v4().to_string();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<MonitorCommand>();
        if let Ok(mut guard) = self.monitors.lock() {
            guard.insert(monitor_id.clone(), cmd_tx);
        }

        let _ = on_event.send(MonitorEvent::Connected {
            monitor_id: monitor_id.clone(),
        });

        let poll_interval = Duration::from_millis(
            interval_ms
                .unwrap_or(DEFAULT_INTERVAL_MS)
                .max(MIN_INTERVAL_MS),
        );
        let monitors_ref = Arc::clone(&self.monitors);
        let task_monitor_id = monitor_id.clone();

        tokio::spawn(async move {
            let mut prev_state = PrevMetricsState::default();
            let mut paused = false;
            let mut consecutive_errors = 0u32;
            let mut transport_broken = false;
            let mut stop_reason = "监控采集已停止".to_string();
            let mut active_session = pooled;

            // 首次连接连续采样两次（间隔 200ms），使首帧快照即展示真实 CPU 使用率。
            let baseline_ok = match collect_with_retry(&ssh_pool, &mut active_session, passphrase.as_deref()).await {
                Ok(raw) => {
                    let ts = now_epoch_ms();
                    let _ = parse_metrics_output(&raw, ts, &mut prev_state);
                    true
                }
                Err(err) => {
                    consecutive_errors += 1;
                    let _ = on_event.send(MonitorEvent::Error {
                        code: err.code.to_string(),
                        message: err.message,
                    });
                    if active_session.handle.is_closed() {
                        transport_broken = true;
                        stop_reason = "SSH 连接已断开".to_string();
                    }
                    false
                }
            };

            if !transport_broken && baseline_ok {
                let mut stopped_during_warmup = false;
                let warmup_sleep = tokio::time::sleep(INITIAL_SAMPLE_GAP);
                tokio::pin!(warmup_sleep);

                loop {
                    tokio::select! {
                        () = &mut warmup_sleep => break,
                        cmd = cmd_rx.recv() => {
                            match cmd {
                                Some(MonitorCommand::Stop) | None => {
                                    stopped_during_warmup = true;
                                    break;
                                }
                                Some(MonitorCommand::SetPaused(flag)) => {
                                    paused = flag;
                                }
                                Some(MonitorCommand::Refresh) => {
                                    break;
                                }
                            }
                        }
                    }
                }

                if stopped_during_warmup {
                    cleanup_monitor(
                        &monitors_ref,
                        &task_monitor_id,
                        &on_event,
                        stop_reason,
                        &ssh_pool,
                        &active_session,
                        transport_broken,
                    )
                    .await;
                    return;
                }

                if let Err(reason) = sample_and_emit(
                    &ssh_pool,
                    &mut active_session,
                    passphrase.as_deref(),
                    &mut prev_state,
                    &on_event,
                    &mut consecutive_errors,
                    &mut transport_broken,
                )
                .await
                {
                    stop_reason = reason;
                    cleanup_monitor(
                        &monitors_ref,
                        &task_monitor_id,
                        &on_event,
                        stop_reason,
                        &ssh_pool,
                        &active_session,
                        transport_broken,
                    )
                    .await;
                    return;
                }
            }

            if transport_broken {
                cleanup_monitor(
                    &monitors_ref,
                    &task_monitor_id,
                    &on_event,
                    stop_reason,
                    &ssh_pool,
                    &active_session,
                    transport_broken,
                )
                .await;
                return;
            }

            // 主轮询循环，支持手动刷新、暂停恢复与立即停止。
            loop {
                let mut should_sample = false;

                if paused {
                    match cmd_rx.recv().await {
                        Some(MonitorCommand::Refresh) => {
                            should_sample = true;
                        }
                        Some(MonitorCommand::SetPaused(flag)) => {
                            paused = flag;
                            if !paused {
                                should_sample = true;
                            }
                        }
                        Some(MonitorCommand::Stop) | None => {
                            break;
                        }
                    }
                } else {
                    let tick = tokio::time::sleep(poll_interval);
                    tokio::pin!(tick);
                    tokio::select! {
                        () = &mut tick => {
                            should_sample = true;
                        }
                        cmd = cmd_rx.recv() => {
                            match cmd {
                                Some(MonitorCommand::Refresh) => {
                                    should_sample = true;
                                }
                                Some(MonitorCommand::SetPaused(flag)) => {
                                    paused = flag;
                                }
                                Some(MonitorCommand::Stop) | None => {
                                    break;
                                }
                            }
                        }
                    }
                }

                if should_sample {
                    if let Err(reason) = sample_and_emit(
                        &ssh_pool,
                        &mut active_session,
                        passphrase.as_deref(),
                        &mut prev_state,
                        &on_event,
                        &mut consecutive_errors,
                        &mut transport_broken,
                    )
                    .await
                    {
                        stop_reason = reason;
                        break;
                    }
                }
            }

            cleanup_monitor(
                &monitors_ref,
                &task_monitor_id,
                &on_event,
                stop_reason,
                &ssh_pool,
                &active_session,
                transport_broken,
            )
            .await;
        });

        Ok(monitor_id)
    }

    // 触发指定监控面板立即采集一次快照。
    pub fn refresh(&self, monitor_id: &str) -> Result<(), String> {
        let sender = self
            .monitors
            .lock()
            .map_err(|_| "监控会话表锁异常".to_string())?
            .get(monitor_id)
            .cloned()
            .ok_or_else(|| format!("{CODE_CHANNEL_ERROR}: 监控会话不存在或已停止"))?;

        sender
            .send(MonitorCommand::Refresh)
            .map_err(|_| format!("{CODE_CHANNEL_ERROR}: 监控控制通道已关闭"))
    }

    // 暂停或恢复指定监控面板的周期轮询。
    pub fn set_paused(&self, monitor_id: &str, paused: bool) -> Result<(), String> {
        let sender = self
            .monitors
            .lock()
            .map_err(|_| "监控会话表锁异常".to_string())?
            .get(monitor_id)
            .cloned()
            .ok_or_else(|| format!("{CODE_CHANNEL_ERROR}: 监控会话不存在或已停止"))?;

        sender
            .send(MonitorCommand::SetPaused(paused))
            .map_err(|_| format!("{CODE_CHANNEL_ERROR}: 监控控制通道已关闭"))
    }

    // 停止指定监控面板的采集任务。
    pub fn stop(&self, monitor_id: &str) -> Result<(), String> {
        let sender = self
            .monitors
            .lock()
            .map_err(|_| "监控会话表锁异常".to_string())?
            .remove(monitor_id);

        if let Some(tx) = sender {
            let _ = tx.send(MonitorCommand::Stop);
        }
        Ok(())
    }

    // 停止所有活跃监控任务。
    pub fn stop_all(&self) {
        let senders: Vec<_> = match self.monitors.lock() {
            Ok(mut guard) => guard.drain().map(|(_, tx)| tx).collect(),
            Err(_) => return,
        };
        for tx in senders {
            let _ = tx.send(MonitorCommand::Stop);
        }
    }
}

async fn cleanup_monitor(
    monitors_ref: &Arc<Mutex<HashMap<String, mpsc::UnboundedSender<MonitorCommand>>>>,
    monitor_id: &str,
    on_event: &TauriChannel<MonitorEvent>,
    reason: String,
    ssh_pool: &SshPool,
    pooled: &PooledSession,
    transport_broken: bool,
) {
    if let Ok(mut guard) = monitors_ref.lock() {
        guard.remove(monitor_id);
    }
    let _ = on_event.send(MonitorEvent::Stopped { reason });

    if transport_broken || pooled.handle.is_closed() {
        ssh_pool.invalidate(&pooled.host_alias, pooled.handle_id).await;
    } else {
        ssh_pool.release(&pooled.host_alias, pooled.handle_id).await;
    }
}

async fn sample_and_emit(
    ssh_pool: &SshPool,
    pooled: &mut PooledSession,
    passphrase: Option<&str>,
    prev_state: &mut PrevMetricsState,
    on_event: &TauriChannel<MonitorEvent>,
    consecutive_errors: &mut u32,
    transport_broken: &mut bool,
) -> Result<(), String> {
    match collect_with_retry(ssh_pool, pooled, passphrase).await {
        Ok(raw) => {
            let ts = now_epoch_ms();
            match parse_metrics_output(&raw, ts, prev_state) {
                Ok(snapshot) => {
                    *consecutive_errors = 0;
                    let _ = on_event.send(MonitorEvent::Snapshot(Box::new(snapshot)));
                    Ok(())
                }
                Err(parse_err) => {
                    *consecutive_errors += 1;
                    let _ = on_event.send(MonitorEvent::Error {
                        code: CODE_CHANNEL_ERROR.to_string(),
                        message: format!("解析监控指标失败: {parse_err}"),
                    });
                    if *consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                        Err("连续多次解析远程指标失败".to_string())
                    } else {
                        Ok(())
                    }
                }
            }
        }
        Err(err) => {
            *consecutive_errors += 1;
            let _ = on_event.send(MonitorEvent::Error {
                code: err.code.to_string(),
                message: err.message.clone(),
            });
            if pooled.handle.is_closed() {
                *transport_broken = true;
                return Err("SSH 连接已断开".to_string());
            }
            if *consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                Err(format!("连续采集失败: {}", err.message))
            } else {
                Ok(())
            }
        }
    }
}

// 执行远程单次合并命令；当首次使用复用连接失败时自动淘汰重连一次。
async fn collect_with_retry(
    ssh_pool: &SshPool,
    pooled: &mut PooledSession,
    passphrase: Option<&str>,
) -> Result<String, SshAppError> {
    match exec_metrics_command(&pooled.handle).await {
        Ok(output) => {
            pooled.reused = false;
            Ok(output)
        }
        Err(first_err) if pooled.reused => {
            ssh_pool.invalidate(&pooled.host_alias, pooled.handle_id).await;
            let fresh = ssh_pool.acquire(&pooled.host_alias, passphrase).await?;
            *pooled = fresh;
            exec_metrics_command(&pooled.handle).await.map_err(|_| first_err)
        }
        Err(err) => Err(err),
    }
}

async fn exec_metrics_command(
    handle: &russh::client::Handle<crate::ssh_pool::SshClientHandler>,
) -> Result<String, SshAppError> {
    tokio::time::timeout(EXEC_TIMEOUT, async {
        let mut channel = handle
            .channel_open_session()
            .await
            .map_err(|err| SshAppError::channel_error(format!("打开监控通道失败: {err}")))?;
        channel
            .exec(true, METRICS_COMMAND)
            .await
            .map_err(|err| SshAppError::channel_error(format!("执行监控采集命令失败: {err}")))?;

        let mut stdout = Vec::new();
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                ChannelMsg::Eof | ChannelMsg::Close => break,
                _ => {}
            }
        }
        let _ = channel.close().await;
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    })
    .await
    .map_err(|_| SshAppError::channel_error("远程监控采集超时"))?
}

// 解析合并采集命令的标准输出，并结合上一次采样计算实时 CPU 使用率与网络吞吐速率。
pub fn parse_metrics_output(
    output: &str,
    timestamp_ms: u64,
    prev: &mut PrevMetricsState,
) -> Result<MonitorSnapshot, String> {
    let sections = split_sections(output);

    let cpu_sample = parse_cpu_stat(sections.get("STAT").copied().unwrap_or(""))?;
    let cpu_usage_percent = match prev.cpu {
        Some(prev_cpu) => compute_cpu_percent(prev_cpu, cpu_sample),
        None => 0.0,
    };
    let cpu_cores = parse_cpu_cores(sections.get("CORES").copied().unwrap_or(""));

    let (load_1m, load_5m, load_15m) =
        parse_loadavg(sections.get("LOAD").copied().unwrap_or(""))?;

    let (mem_used_bytes, mem_total_bytes, mem_usage_percent) =
        parse_meminfo(sections.get("MEM").copied().unwrap_or(""))?;

    let net_sample = parse_net_dev(sections.get("NET").copied().unwrap_or("")).map(
        |(rx_bytes, tx_bytes, error_packets)| NetSample {
            timestamp_ms,
            rx_bytes,
            tx_bytes,
            error_packets,
        },
    );
    let (net_rx_bytes_per_sec, net_tx_bytes_per_sec, net_error_per_sec) =
        match (prev.net, net_sample) {
            (Some(prev_net), Some(curr_net)) => compute_net_rates(prev_net, curr_net),
            _ => (0.0, 0.0, 0.0),
        };

    let pressure = parse_psi(sections.get("PSI").copied().unwrap_or(""));
    let disks = parse_disks(sections.get("DISK").copied().unwrap_or(""));
    let docker = parse_docker(sections.get("DOCKER").copied().unwrap_or(""));
    let gpu = parse_gpu(sections.get("GPU").copied().unwrap_or(""));

    prev.cpu = Some(cpu_sample);
    if let Some(curr_net) = net_sample {
        prev.net = Some(curr_net);
    }

    Ok(MonitorSnapshot {
        timestamp_ms,
        cpu_usage_percent,
        cpu_cores,
        load_1m,
        load_5m,
        load_15m,
        mem_used_bytes,
        mem_total_bytes,
        mem_usage_percent,
        net_rx_bytes_per_sec,
        net_tx_bytes_per_sec,
        net_error_per_sec,
        pressure,
        gpu,
        docker,
        disks,
    })
}

fn split_sections(output: &str) -> HashMap<&str, &str> {
    let mut map = HashMap::new();
    let mut current_key: Option<&str> = None;
    let mut section_start = 0usize;
    let mut offset = 0usize;

    for line in output.split_inclusive('\n') {
        let trimmed = line.trim();
        if let Some(key) = trimmed
            .strip_prefix("===")
            .and_then(|rest| rest.strip_suffix("==="))
            .filter(|candidate| {
                matches!(
                    *candidate,
                    "STAT" | "CORES" | "LOAD" | "MEM" | "NET" | "PSI" | "DISK" | "DOCKER" | "GPU"
                )
            })
        {
            if let Some(prev_key) = current_key {
                map.insert(prev_key, &output[section_start..offset]);
            }
            current_key = Some(key);
            section_start = offset + line.len();
        }
        offset += line.len();
    }

    if let Some(prev_key) = current_key {
        map.insert(prev_key, &output[section_start..]);
    }
    map
}

fn parse_cpu_stat(section: &str) -> Result<CpuSample, String> {
    let line = section
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("cpu"))
        .ok_or_else(|| "缺少 /proc/stat CPU 行".to_string())?;

    let values: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .take(8)
        .filter_map(|token| token.parse::<u64>().ok())
        .collect();

    if values.len() < 4 {
        return Err("CPU 统计字段数量不足".to_string());
    }

    let idle = values.get(3).copied().unwrap_or(0) + values.get(4).copied().unwrap_or(0);
    let total: u64 = values.iter().sum();
    Ok(CpuSample { total, idle })
}

fn compute_cpu_percent(prev: CpuSample, curr: CpuSample) -> f64 {
    let total_delta = curr.total.saturating_sub(prev.total);
    if total_delta == 0 {
        return 0.0;
    }
    let idle_delta = curr.idle.saturating_sub(prev.idle);
    let busy_delta = total_delta.saturating_sub(idle_delta);
    ((busy_delta as f64 / total_delta as f64) * 100.0).clamp(0.0, 100.0)
}

fn parse_cpu_cores(section: &str) -> u32 {
    section
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .and_then(|line| line.parse::<u32>().ok())
        .filter(|&cores| cores > 0)
        .unwrap_or(1)
}

fn parse_loadavg(section: &str) -> Result<(f64, f64, f64), String> {
    let line = section
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| "缺少 /proc/loadavg 数据".to_string())?;

    let mut parts = line.split_whitespace();
    let load_1m = parts
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .ok_or_else(|| "无法解析 1 分钟负载".to_string())?;
    let load_5m = parts
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .ok_or_else(|| "无法解析 5 分钟负载".to_string())?;
    let load_15m = parts
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .ok_or_else(|| "无法解析 15 分钟负载".to_string())?;

    Ok((load_1m, load_5m, load_15m))
}

fn parse_meminfo(section: &str) -> Result<(u64, u64, f64), String> {
    let mut map: HashMap<&str, u64> = HashMap::new();
    for line in section.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        if let Some(val) = rest
            .split_whitespace()
            .next()
            .and_then(|token| token.parse::<u64>().ok())
        {
            map.insert(key.trim(), val);
        }
    }

    let total_kb = *map
        .get("MemTotal")
        .ok_or_else(|| "缺少 /proc/meminfo MemTotal 字段".to_string())?;
    let total_bytes = total_kb.saturating_mul(1024);

    let available_kb = if let Some(&avail) = map.get("MemAvailable") {
        avail
    } else {
        map.get("MemFree").copied().unwrap_or(0)
            + map.get("Buffers").copied().unwrap_or(0)
            + map.get("Cached").copied().unwrap_or(0)
            + map.get("SReclaimable").copied().unwrap_or(0)
    };
    let available_bytes = available_kb.saturating_mul(1024);
    let used_bytes = total_bytes.saturating_sub(available_bytes);
    let usage_percent = if total_bytes > 0 {
        ((used_bytes as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    Ok((used_bytes, total_bytes, usage_percent))
}

// 汇总 /proc/net/dev 中全部非虚拟网卡的累计收发字节与错包/丢包计数，排除回环与容器虚拟桥接避免重复计费。
fn parse_net_dev(section: &str) -> Option<(u64, u64, u64)> {
    let mut primary_rx = 0u64;
    let mut primary_tx = 0u64;
    let mut primary_err = 0u64;
    let mut has_primary = false;

    let mut fallback_rx = 0u64;
    let mut fallback_tx = 0u64;
    let mut fallback_err = 0u64;
    let mut has_fallback = false;

    for line in section.lines() {
        let Some((raw_iface, raw_stats)) = line.split_once(':') else {
            continue;
        };
        let iface = raw_iface.trim();
        if iface.is_empty() || iface == "lo" {
            continue;
        }

        let cols: Vec<&str> = raw_stats.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let Some(rx_bytes) = cols[0].parse::<u64>().ok() else {
            continue;
        };
        let Some(tx_bytes) = cols[8].parse::<u64>().ok() else {
            continue;
        };
        let rx_errs = cols.get(2).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let rx_drop = cols.get(3).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let tx_errs = cols.get(10).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let tx_drop = cols.get(11).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let err_packets = rx_errs
            .saturating_add(rx_drop)
            .saturating_add(tx_errs)
            .saturating_add(tx_drop);

        fallback_rx = fallback_rx.saturating_add(rx_bytes);
        fallback_tx = fallback_tx.saturating_add(tx_bytes);
        fallback_err = fallback_err.saturating_add(err_packets);
        has_fallback = true;

        if !is_ignored_net_interface(iface) {
            primary_rx = primary_rx.saturating_add(rx_bytes);
            primary_tx = primary_tx.saturating_add(tx_bytes);
            primary_err = primary_err.saturating_add(err_packets);
            has_primary = true;
        }
    }

    if has_primary {
        Some((primary_rx, primary_tx, primary_err))
    } else if has_fallback {
        Some((fallback_rx, fallback_tx, fallback_err))
    } else {
        None
    }
}

fn is_ignored_net_interface(name: &str) -> bool {
    const IGNORED_PREFIXES: &[&str] = &[
        "docker", "br-", "veth", "virbr", "cni", "flannel", "calico", "kube-", "cilium", "podman",
        "lxcbr", "lxdbr", "incusbr", "dummy", "ifb", "sit", "ip6tnl", "gre",
    ];
    IGNORED_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

fn compute_net_rates(prev: NetSample, curr: NetSample) -> (f64, f64, f64) {
    let delta_ms = curr.timestamp_ms.saturating_sub(prev.timestamp_ms);
    if delta_ms == 0 {
        return (0.0, 0.0, 0.0);
    }
    let delta_sec = (delta_ms as f64) / 1000.0;
    let rx_delta = curr.rx_bytes.saturating_sub(prev.rx_bytes);
    let tx_delta = curr.tx_bytes.saturating_sub(prev.tx_bytes);
    let err_delta = curr.error_packets.saturating_sub(prev.error_packets);
    (
        rx_delta as f64 / delta_sec,
        tx_delta as f64 / delta_sec,
        err_delta as f64 / delta_sec,
    )
}

// 解析 /proc/pressure/{cpu,memory,io} 的 some avg10 停顿占比（%）。
fn parse_psi(section: &str) -> PressureMetrics {
    let mut metrics = PressureMetrics::default();
    for line in section.lines() {
        let mut parts = line.split_whitespace();
        let Some(kind) = parts.next() else {
            continue;
        };
        let avg10 = parts
            .find_map(|token| token.strip_prefix("avg10="))
            .and_then(|raw| raw.parse::<f64>().ok())
            .filter(|val| val.is_finite())
            .map(|val| val.clamp(0.0, 100.0));

        match kind {
            "cpu" => metrics.cpu_some_avg10 = avg10,
            "memory" => metrics.mem_some_avg10 = avg10,
            "io" => metrics.io_some_avg10 = avg10,
            _ => {}
        }
    }
    metrics
}

fn parse_disks(section: &str) -> Vec<DiskMetric> {
    let mut lines = section.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(header) = lines.next() else {
        return Vec::new();
    };

    let lower_header = header.to_ascii_lowercase();
    let unit_multiplier: u64 =
        if lower_header.contains("1024-blocks") || lower_header.contains("1k-blocks") {
            1024
        } else if lower_header.contains("512-blocks") {
            512
        } else {
            1
        };

    let mut seen_mounts = HashSet::new();
    let mut disks = Vec::new();

    for line in lines {
        let mut iter = line.split_whitespace();
        let Some(filesystem) = iter.next() else {
            continue;
        };
        let Some(total_raw) = iter.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        let Some(used_raw) = iter.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        // 跳过 Available 与 Capacity% 两列，剩余部分拼回挂载点（支持含空格路径）。
        let Some(_avail) = iter.next() else {
            continue;
        };
        let Some(_cap) = iter.next() else {
            continue;
        };
        let mount_parts: Vec<&str> = iter.collect();
        if mount_parts.is_empty() {
            continue;
        }
        let mount_point = mount_parts.join(" ");

        if is_ignored_filesystem(filesystem) || total_raw == 0 {
            continue;
        }
        if !seen_mounts.insert(mount_point.clone()) {
            continue;
        }

        let total_bytes = total_raw.saturating_mul(unit_multiplier);
        let used_bytes = used_raw.saturating_mul(unit_multiplier);
        let usage_percent = if total_bytes > 0 {
            ((used_bytes as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };

        disks.push(DiskMetric {
            mount_point,
            filesystem: filesystem.to_string(),
            used_bytes,
            total_bytes,
            usage_percent,
        });
    }

    disks.sort_by(|a, b| {
        let a_root = if a.mount_point == "/" { 0 } else { 1 };
        let b_root = if b.mount_point == "/" { 0 } else { 1 };
        a_root
            .cmp(&b_root)
            .then_with(|| a.mount_point.cmp(&b.mount_point))
    });
    disks
}

fn is_ignored_filesystem(fs_name: &str) -> bool {
    matches!(
        fs_name,
        "tmpfs" | "devtmpfs" | "squashfs" | "overlay" | "udev" | "none" | "efivarfs"
    )
}

fn parse_docker(section: &str) -> DockerOverview {
    let mut lines = section
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.trim().is_empty());

    let Some(status_line) = lines.next().map(str::trim) else {
        return DockerOverview {
            availability: DockerAvailability::Error,
            message: "未获取到 Docker 状态输出".to_string(),
            running_count: 0,
            total_count: 0,
            containers: Vec::new(),
        };
    };

    if status_line == "STATUS:NOT_INSTALLED" {
        return DockerOverview {
            availability: DockerAvailability::NotInstalled,
            message: "未检测到 Docker".to_string(),
            running_count: 0,
            total_count: 0,
            containers: Vec::new(),
        };
    }

    if status_line == "STATUS:ERR" {
        let error_lines: Vec<&str> = lines.map(str::trim).filter(|line| !line.is_empty()).collect();
        let combined_lower = error_lines.join(" ").to_ascii_lowercase();
        let (availability, message) = if combined_lower.contains("permission denied") {
            (
                DockerAvailability::PermissionDenied,
                "无权限访问 Docker daemon（请确认当前用户已加入 docker 组）".to_string(),
            )
        } else if combined_lower.contains("cannot connect to the docker daemon")
            || combined_lower.contains("is the docker daemon running")
            || combined_lower.contains("connection refused")
            || combined_lower.contains("no such file or directory")
        {
            (
                DockerAvailability::DaemonUnavailable,
                "Docker 服务未运行或无法连接".to_string(),
            )
        } else {
            let detail = error_lines
                .first()
                .copied()
                .unwrap_or("获取 Docker 容器列表失败");
            (DockerAvailability::Error, detail.to_string())
        };

        return DockerOverview {
            availability,
            message,
            running_count: 0,
            total_count: 0,
            containers: Vec::new(),
        };
    }

    if status_line != "STATUS:OK" {
        return DockerOverview {
            availability: DockerAvailability::Error,
            message: "Docker 输出格式异常".to_string(),
            running_count: 0,
            total_count: 0,
            containers: Vec::new(),
        };
    }

    let mut containers = Vec::new();
    for line in lines {
        let mut cols = line.split('\t');
        let id = cols.next().unwrap_or("").trim().to_string();
        let name = cols
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('/')
            .to_string();
        let image = cols.next().unwrap_or("").trim().to_string();
        let state_raw = cols.next().unwrap_or("").trim();
        let status = cols.next().unwrap_or("").trim().to_string();
        let ports = cols.next().unwrap_or("").trim().to_string();

        if id.is_empty() && name.is_empty() {
            continue;
        }

        let state = parse_docker_state(state_raw, &status);
        containers.push(DockerContainerMetric {
            id,
            name,
            image,
            state,
            status,
            ports,
        });
    }

    containers.sort_by(|a, b| {
        docker_state_sort_rank(a.state)
            .cmp(&docker_state_sort_rank(b.state))
            .then_with(|| a.name.cmp(&b.name))
    });

    let running_count = containers
        .iter()
        .filter(|item| item.state == DockerContainerState::Running)
        .count();
    let total_count = containers.len();

    DockerOverview {
        availability: DockerAvailability::Available,
        message: String::new(),
        running_count,
        total_count,
        containers,
    }
}

pub(crate) fn parse_docker_state(state_raw: &str, status_raw: &str) -> DockerContainerState {
    match state_raw.trim().to_ascii_lowercase().as_str() {
        "running" => DockerContainerState::Running,
        "restarting" => DockerContainerState::Restarting,
        "paused" => DockerContainerState::Paused,
        "created" => DockerContainerState::Created,
        "exited" => DockerContainerState::Exited,
        "dead" => DockerContainerState::Dead,
        "removing" => DockerContainerState::Removing,
        _ => {
            let lower_status = status_raw.trim().to_ascii_lowercase();
            if lower_status.starts_with("up ") || lower_status == "up" {
                if lower_status.contains("(paused)") {
                    DockerContainerState::Paused
                } else {
                    DockerContainerState::Running
                }
            } else if lower_status.starts_with("restarting") {
                DockerContainerState::Restarting
            } else if lower_status.starts_with("exited") {
                DockerContainerState::Exited
            } else if lower_status.starts_with("created") {
                DockerContainerState::Created
            } else if lower_status.starts_with("dead") {
                DockerContainerState::Dead
            } else {
                DockerContainerState::Unknown
            }
        }
    }
}

fn docker_state_sort_rank(state: DockerContainerState) -> u8 {
    match state {
        DockerContainerState::Running => 0,
        DockerContainerState::Restarting => 1,
        DockerContainerState::Paused => 2,
        DockerContainerState::Created => 3,
        DockerContainerState::Removing => 4,
        DockerContainerState::Dead => 5,
        DockerContainerState::Exited => 6,
        DockerContainerState::Unknown => 7,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GpuSectionStage {
    Devices,
    Apps,
    Procs,
}

// 解析 nvidia-smi 的 GPU 指标、显存进程与 ps 补充命令；无 GPU 主机返回 None。
fn parse_gpu(section: &str) -> Option<GpuOverview> {
    let mut lines = section
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.trim().is_empty());

    let status_line = lines.next().map(str::trim)?;
    if status_line != "STATUS:OK" {
        return None;
    }

    let mut stage = GpuSectionStage::Devices;
    let mut driver_version = String::new();
    let mut gpus: Vec<GpuDeviceMetric> = Vec::new();
    let mut raw_apps: Vec<(String, u32, String, Option<u64>)> = Vec::new();
    let mut proc_info_map: HashMap<u32, (String, String)> = HashMap::new();

    for line in lines {
        let trimmed = line.trim();
        if trimmed == "GPU_SECTION:APPS" {
            stage = GpuSectionStage::Apps;
            continue;
        }
        if trimmed == "GPU_SECTION:PROCS" {
            stage = GpuSectionStage::Procs;
            continue;
        }

        match stage {
            GpuSectionStage::Devices => {
                if let Some((device, dev_driver)) = parse_gpu_device_line(trimmed) {
                    if driver_version.is_empty() && !dev_driver.is_empty() {
                        driver_version = dev_driver;
                    }
                    gpus.push(device);
                }
            }
            GpuSectionStage::Apps => {
                if let Some(app) = parse_gpu_app_line(trimmed) {
                    raw_apps.push(app);
                }
            }
            GpuSectionStage::Procs => {
                if let Some((pid, user, command)) = parse_gpu_proc_line(line) {
                    proc_info_map.insert(pid, (user, command));
                }
            }
        }
    }

    if gpus.is_empty() {
        return None;
    }

    gpus.sort_by_key(|gpu| gpu.index);

    let uuid_to_pos: HashMap<String, usize> = gpus
        .iter()
        .enumerate()
        .map(|(pos, gpu)| (gpu.uuid.clone(), pos))
        .collect();

    for (gpu_uuid, pid, raw_name, used_mem_bytes) in raw_apps {
        let Some(&pos) = uuid_to_pos.get(&gpu_uuid) else {
            continue;
        };
        let (user, ps_cmd) = proc_info_map
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| (String::new(), String::new()));
        let command = if !ps_cmd.is_empty() {
            ps_cmd
        } else {
            raw_name.clone()
        };
        let process_name = if !raw_name.is_empty() {
            raw_name
        } else {
            command
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string()
        };

        let processes = &mut gpus[pos].processes;
        if let Some(existing) = processes.iter_mut().find(|item| item.pid == pid) {
            existing.used_mem_bytes = match (existing.used_mem_bytes, used_mem_bytes) {
                (Some(prev), Some(curr)) => Some(prev.saturating_add(curr)),
                (Some(prev), None) => Some(prev),
                (None, Some(curr)) => Some(curr),
                (None, None) => None,
            };
            if existing.process_name.is_empty() && !process_name.is_empty() {
                existing.process_name = process_name;
            }
            if existing.user.is_empty() && !user.is_empty() {
                existing.user = user;
            }
            if existing.command.is_empty() && !command.is_empty() {
                existing.command = command;
            }
        } else {
            processes.push(GpuProcessMetric {
                pid,
                process_name,
                user,
                command,
                used_mem_bytes,
            });
        }
    }

    for gpu in &mut gpus {
        gpu.processes.sort_by(|a, b| {
            b.used_mem_bytes
                .unwrap_or(0)
                .cmp(&a.used_mem_bytes.unwrap_or(0))
                .then_with(|| a.pid.cmp(&b.pid))
        });
    }

    Some(GpuOverview {
        driver_version,
        gpus,
    })
}

fn parse_gpu_device_line(line: &str) -> Option<(GpuDeviceMetric, String)> {
    let parts: Vec<&str> = line.split(',').collect();
    if parts.len() < 13 {
        return None;
    }

    let index = parts[0].trim().parse::<u32>().ok()?;
    let raw_uuid = clean_nvidia_text(parts[1]);
    let uuid = if raw_uuid.is_empty() {
        format!("gpu-{index}")
    } else {
        raw_uuid
    };

    let tail_start = parts.len() - 10;
    let raw_name = parts[2..tail_start].join(",");
    let name = clean_nvidia_text(&raw_name);
    let display_name = if name.is_empty() {
        format!("NVIDIA GPU {index}")
    } else {
        name
    };

    let driver_version = clean_nvidia_text(parts[tail_start]);
    let utilization_percent = parse_optional_percent(parts[tail_start + 1]);
    let mem_utilization_percent = parse_optional_percent(parts[tail_start + 2]);
    let mem_used_bytes = parse_optional_mib_to_bytes(parts[tail_start + 3]);
    let mem_total_bytes = parse_optional_mib_to_bytes(parts[tail_start + 4]);
    let mem_usage_percent = match (mem_used_bytes, mem_total_bytes) {
        (Some(used), Some(total)) if total > 0 => {
            Some(((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0))
        }
        _ => None,
    };
    let temperature_c = parse_optional_non_negative_f64(parts[tail_start + 5]);
    let power_draw_watts = parse_optional_non_negative_f64(parts[tail_start + 6]);
    let power_limit_watts = parse_optional_non_negative_f64(parts[tail_start + 7]);
    let fan_speed_percent = parse_optional_percent(parts[tail_start + 8]);
    let pstate = clean_nvidia_text(parts[tail_start + 9]);

    Some((
        GpuDeviceMetric {
            index,
            uuid,
            name: display_name,
            utilization_percent,
            mem_utilization_percent,
            mem_used_bytes,
            mem_total_bytes,
            mem_usage_percent,
            temperature_c,
            power_draw_watts,
            power_limit_watts,
            fan_speed_percent,
            pstate,
            processes: Vec::new(),
        },
        driver_version,
    ))
}

fn parse_gpu_app_line(line: &str) -> Option<(String, u32, String, Option<u64>)> {
    let parts: Vec<&str> = line.split(',').collect();
    if parts.len() < 4 {
        return None;
    }

    let gpu_uuid = clean_nvidia_text(parts[0]);
    if gpu_uuid.is_empty() {
        return None;
    }
    let pid = parts[1].trim().parse::<u32>().ok()?;
    let used_mem_bytes = parse_optional_mib_to_bytes(parts[parts.len() - 1]);
    let raw_name = parts[2..parts.len() - 1].join(",");
    let process_name = clean_nvidia_text(&raw_name);

    Some((gpu_uuid, pid, process_name, used_mem_bytes))
}

fn parse_gpu_proc_line(line: &str) -> Option<(u32, String, String)> {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let pid_end = trimmed.find(char::is_whitespace)?;
    let pid = trimmed[..pid_end].parse::<u32>().ok()?;
    let after_pid = trimmed[pid_end..].trim_start();
    if after_pid.is_empty() {
        return None;
    }
    match after_pid.find(char::is_whitespace) {
        Some(user_end) => {
            let user = after_pid[..user_end].to_string();
            let command = after_pid[user_end..].trim().to_string();
            Some((pid, user, command))
        }
        None => Some((pid, after_pid.to_string(), String::new())),
    }
}

fn clean_nvidia_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || trimmed.eq_ignore_ascii_case("n/a")
        || trimmed.eq_ignore_ascii_case("na")
    {
        return String::new();
    }
    trimmed.to_string()
}

fn parse_optional_non_negative_f64(raw: &str) -> Option<f64> {
    let cleaned = clean_nvidia_text(raw);
    if cleaned.is_empty() {
        return None;
    }
    cleaned
        .parse::<f64>()
        .ok()
        .filter(|val| val.is_finite() && *val >= 0.0)
}

fn parse_optional_percent(raw: &str) -> Option<f64> {
    parse_optional_non_negative_f64(raw).map(|val| val.clamp(0.0, 100.0))
}

fn parse_optional_mib_to_bytes(raw: &str) -> Option<u64> {
    let cleaned = clean_nvidia_text(raw);
    if cleaned.is_empty() {
        return None;
    }
    const BYTES_PER_MIB: u64 = 1024 * 1024;
    if let Ok(mib) = cleaned.parse::<u64>() {
        return Some(mib.saturating_mul(BYTES_PER_MIB));
    }
    cleaned
        .parse::<f64>()
        .ok()
        .filter(|val| val.is_finite() && *val >= 0.0)
        .map(|mib| (mib * BYTES_PER_MIB as f64).round() as u64)
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dur| dur.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_TICK_1: &str = r#"===STAT===
cpu  1000 100 500 8000 400 0 0 0 0 0
===CORES===
8
===LOAD===
0.42 0.38 0.31 1/234 12345
===MEM===
MemTotal:       16384000 kB
MemFree:         2000000 kB
MemAvailable:    8192000 kB
Buffers:          500000 kB
Cached:          4000000 kB
===NET===
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 9000000    1000    0    0    0     0          0         0  9000000    1000    0    0    0     0       0          0
  eth0: 1000000    2000    1    2    0     0          0         0   500000    1500    0    1    0     0       0          0
 ens33:  200000     400    0    0    0     0          0         0   100000     300    0    0    0     0       0          0
docker0: 5000000   5000   10   20    0     0          0         0  4000000    4000    5    5    0     0       0          0
veth12ab: 5000000  5000    0    0    0     0          0         0  4000000    4000    0    0    0     0       0          0
br-9f8e: 1200000   1000    0    0    0     0          0         0  1000000     800    0    0    0     0       0          0
===PSI===
cpu some avg10=1.25 avg60=0.80 avg300=0.50 total=12345
memory some avg10=0.40 avg60=0.20 avg300=0.10 total=222
io some avg10=12.50 avg60=6.00 avg300=3.00 total=9876
===DISK===
Filesystem     1B-blocks        Used   Available Capacity Mounted on
/dev/nvme0n1p2 500000000000 200000000000 300000000000 40% /data
/dev/nvme0n1p1 100000000000 25000000000 75000000000 25% /
/dev/nvme0n1p3 100000000000 50000000000 50000000000 50% /
===DOCKER===
STATUS:OK
11ca6ddaa0dd	redis-cache	redis:7-alpine	exited	Exited (0) 2 hours ago	
c0d39dcaeb9e	/web-gateway	nginx:1.27-alpine	running	Up 3 days (healthy)	0.0.0.0:80->80/tcp
9f2a10bc77de	worker-queue	app/worker:latest	restarting	Restarting (1) 5 seconds ago	
4c782c76408b	api-server	app/api:v2	running	Up 5 hours	
"#;

    const SAMPLE_TICK_2: &str = r#"===STAT===
cpu  1300 100 700 8400 500 0 0 0 0 0
===CORES===
8
===LOAD===
0.85 0.50 0.35 2/240 12399
===MEM===
MemTotal:       16384000 kB
MemFree:         2000000 kB
MemAvailable:    4096000 kB
===NET===
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 9999999    2000    0    0    0     0          0         0  9999999    2000    0    0    0     0       0          0
  eth0: 1400000    2500    2    5    0     0          0         0   700000    1800    1    2    0     0       0          0
 ens33:  400000     600    0    0    0     0          0         0   200000     400    0    0    0     0       0          0
docker0: 9000000   9000   99   99    0     0          0         0  8000000    8000   99   99    0     0       0          0
veth12ab: 9000000  9000    0    0    0     0          0         0  8000000    8000    0    0    0     0       0          0
===PSI===
cpu some avg10=4.50 avg60=2.10 avg300=1.00 total=22345
memory some avg10=0.00 avg60=0.00 avg300=0.00 total=222
io some avg10=18.25 avg60=9.00 avg300=4.00 total=19876
===DISK===
Filesystem     1B-blocks        Used   Available Capacity Mounted on
/dev/nvme0n1p1 100000000000 25000000000 75000000000 25% /
===DOCKER===
STATUS:OK
4c782c76408b	api-server	app/api:v2	running	Up 5 hours	127.0.0.1:8000->8000/tcp
"#;

    #[test]
    fn parses_delta_cpu_memory_network_disks_and_docker_containers() {
        let mut prev = PrevMetricsState::default();

        let snap1 = parse_metrics_output(SAMPLE_TICK_1, 1000, &mut prev).unwrap();
        assert!((snap1.cpu_usage_percent - 0.0).abs() < f64::EPSILON);
        assert_eq!(snap1.cpu_cores, 8);
        assert!((snap1.load_1m - 0.42).abs() < 1e-6);
        assert!((snap1.load_5m - 0.38).abs() < 1e-6);
        assert!((snap1.load_15m - 0.31).abs() < 1e-6);
        assert_eq!(snap1.mem_total_bytes, 16_384_000 * 1024);
        assert_eq!(snap1.mem_used_bytes, 8_192_000 * 1024);
        assert!((snap1.mem_usage_percent - 50.0).abs() < 1e-6);
        assert!((snap1.net_rx_bytes_per_sec - 0.0).abs() < f64::EPSILON);
        assert!((snap1.net_tx_bytes_per_sec - 0.0).abs() < f64::EPSILON);
        assert!((snap1.net_error_per_sec - 0.0).abs() < f64::EPSILON);
        assert_eq!(snap1.pressure.cpu_some_avg10, Some(1.25));
        assert_eq!(snap1.pressure.mem_some_avg10, Some(0.4));
        assert_eq!(snap1.pressure.io_some_avg10, Some(12.5));

        // 磁盘应去重挂载点并将根目录 / 排在首位。
        assert_eq!(snap1.disks.len(), 2);
        assert_eq!(snap1.disks[0].mount_point, "/");
        assert_eq!(snap1.disks[0].filesystem, "/dev/nvme0n1p1");
        assert!((snap1.disks[0].usage_percent - 25.0).abs() < 1e-6);
        assert_eq!(snap1.disks[1].mount_point, "/data");

        // Docker 容器应按运行中优先、重启中次之、已退出靠后，同状态按名称排序。
        assert_eq!(snap1.docker.availability, DockerAvailability::Available);
        assert_eq!(snap1.docker.running_count, 2);
        assert_eq!(snap1.docker.total_count, 4);
        assert_eq!(snap1.docker.containers.len(), 4);
        assert_eq!(snap1.docker.containers[0].name, "api-server");
        assert_eq!(snap1.docker.containers[0].state, DockerContainerState::Running);
        assert_eq!(snap1.docker.containers[0].ports, "");
        assert_eq!(snap1.docker.containers[1].name, "web-gateway");
        assert_eq!(snap1.docker.containers[1].state, DockerContainerState::Running);
        assert_eq!(snap1.docker.containers[1].ports, "0.0.0.0:80->80/tcp");
        assert_eq!(snap1.docker.containers[2].name, "worker-queue");
        assert_eq!(
            snap1.docker.containers[2].state,
            DockerContainerState::Restarting
        );
        assert_eq!(snap1.docker.containers[3].name, "redis-cache");
        assert_eq!(snap1.docker.containers[3].state, DockerContainerState::Exited);

        // 第二次采样间隔 2 秒：
        // CPU total delta = 1000，idle delta = 500，使用率应为 50%；
        // 网络仅汇总 eth0 + ens33（忽略 lo / docker0 / veth / br-）：
        // RX delta = 600_000 B -> 300_000 B/s；TX delta = 300_000 B -> 150_000 B/s
        // 错误/丢包 delta = (2 + 5 + 1 + 2) - (1 + 2 + 0 + 1) = 6 -> 3.0 /s
        let snap2 = parse_metrics_output(SAMPLE_TICK_2, 3000, &mut prev).unwrap();
        assert!((snap2.cpu_usage_percent - 50.0).abs() < 1e-6);
        assert_eq!(snap2.cpu_cores, 8);
        assert!((snap2.mem_usage_percent - 75.0).abs() < 1e-6);
        assert!((snap2.net_rx_bytes_per_sec - 300_000.0).abs() < 1e-6);
        assert!((snap2.net_tx_bytes_per_sec - 150_000.0).abs() < 1e-6);
        assert!((snap2.net_error_per_sec - 3.0).abs() < 1e-6);
        assert_eq!(snap2.pressure.cpu_some_avg10, Some(4.5));
        assert_eq!(snap2.pressure.mem_some_avg10, Some(0.0));
        assert_eq!(snap2.pressure.io_some_avg10, Some(18.25));
        assert_eq!(snap2.docker.running_count, 1);
        assert_eq!(snap2.docker.total_count, 1);
        assert_eq!(
            snap2.docker.containers[0].ports,
            "127.0.0.1:8000->8000/tcp"
        );
    }

    #[test]
    fn handles_virtual_only_net_fallback_and_rate_edge_cases() {
        // 仅存在非 lo 虚拟网卡时应自动回退汇总，并排除 lo。
        let virtual_only = r#"
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 500000     100    0    0    0     0          0         0   500000     100    0    0    0     0       0          0
veth01: 120000     200    1    2    0     0          0         0    80000     150    3    4    0     0       0          0
"#;
        assert_eq!(parse_net_dev(virtual_only), Some((120_000, 80_000, 10)));
        assert_eq!(parse_net_dev(""), None);

        // 缺少 CORES 或 PSI 时应优雅回退为 1 核与空 PSI。
        assert_eq!(parse_cpu_cores(""), 1);
        assert_eq!(parse_cpu_cores("0\n"), 1);
        assert_eq!(parse_psi(""), PressureMetrics::default());

        // 时间差为 0 或计数器回绕重置时安全返回 0。
        let prev = NetSample {
            timestamp_ms: 5000,
            rx_bytes: 1_000_000,
            tx_bytes: 500_000,
            error_packets: 20,
        };
        let same_ts = NetSample {
            timestamp_ms: 5000,
            rx_bytes: 2_000_000,
            tx_bytes: 900_000,
            error_packets: 30,
        };
        assert_eq!(compute_net_rates(prev, same_ts), (0.0, 0.0, 0.0));

        let reset_counter = NetSample {
            timestamp_ms: 7000,
            rx_bytes: 100,
            tx_bytes: 50,
            error_packets: 0,
        };
        assert_eq!(compute_net_rates(prev, reset_counter), (0.0, 0.0, 0.0));
    }

    #[test]
    fn falls_back_for_old_meminfo_and_df_k_units() {
        let raw = r#"===STAT===
cpu 100 0 100 800 0 0 0 0
===LOAD===
1.00 0.50 0.25 1/100 99
===MEM===
MemTotal:       1000 kB
MemFree:         200 kB
Buffers:         100 kB
Cached:          300 kB
SReclaimable:    100 kB
===DISK===
Filesystem     1024-blocks      Used Available Capacity Mounted on
tmpfs              1000000      1000    999000       1% /run
/dev/sda1          2000000    500000   1500000      25% /
===DOCKER===
STATUS:NOT_INSTALLED
"#;

        let mut prev = PrevMetricsState::default();
        let snap = parse_metrics_output(raw, 5000, &mut prev).unwrap();

        // 可用内存回退为 200 + 100 + 300 + 100 = 700 kB，已用 300 kB。
        assert_eq!(snap.mem_total_bytes, 1000 * 1024);
        assert_eq!(snap.mem_used_bytes, 300 * 1024);
        assert!((snap.mem_usage_percent - 30.0).abs() < 1e-6);

        // df -P -k 应乘以 1024 并过滤 tmpfs。
        assert_eq!(snap.disks.len(), 1);
        assert_eq!(snap.disks[0].mount_point, "/");
        assert_eq!(snap.disks[0].total_bytes, 2_000_000 * 1024);
        assert_eq!(snap.disks[0].used_bytes, 500_000 * 1024);

        // 未安装 Docker 时应优雅返回 NotInstalled 且不影响其余指标。
        assert_eq!(snap.docker.availability, DockerAvailability::NotInstalled);
        assert!(snap.docker.containers.is_empty());
        // 无 GPU 输出段时应自动返回 None。
        assert!(snap.gpu.is_none());
    }

    #[test]
    fn parses_nvidia_gpu_devices_processes_and_ps_metadata() {
        let gpu_section = r#"STATUS:OK
1, GPU-87f9885e, NVIDIA GeForce RTX 4090, 595.58.03, 72, 41, 18270, 24564, 66, 312.50, 450.00, 58, P2
0, GPU-dc242344, NVIDIA GeForce RTX 4090, 595.58.03, 15, 8, 9676, 24564, 38, 45.20, 450.00, 33, P8
GPU_SECTION:APPS
GPU-dc242344, 806308, VLLM::EngineCore, 9664
GPU-87f9885e, 2171518, /usr/lib/ollama/llama-server, 18000
GPU-87f9885e, 2171518, /usr/lib/ollama/llama-server, 260
GPU-87f9885e, 9001, /opt/venv/bin/python3, 512
GPU_SECTION:PROCS
 806308 wgu      VLLM::EngineCore --tensor-parallel-size 1
2171518 root     /usr/lib/ollama/llama-server --model /root/.ollama/models/gemma4 --port 38161
"#;

        let overview = parse_gpu(gpu_section).expect("应成功解析双卡 GPU 指标");
        assert_eq!(overview.driver_version, "595.58.03");
        assert_eq!(overview.gpus.len(), 2);

        // 应按 GPU 序号升序排列。
        let gpu0 = &overview.gpus[0];
        assert_eq!(gpu0.index, 0);
        assert_eq!(gpu0.uuid, "GPU-dc242344");
        assert_eq!(gpu0.name, "NVIDIA GeForce RTX 4090");
        assert_eq!(gpu0.utilization_percent, Some(15.0));
        assert_eq!(gpu0.mem_utilization_percent, Some(8.0));
        assert_eq!(gpu0.mem_used_bytes, Some(9676 * 1024 * 1024));
        assert_eq!(gpu0.mem_total_bytes, Some(24564 * 1024 * 1024));
        assert!(
            (gpu0.mem_usage_percent.unwrap() - (9676.0 / 24564.0 * 100.0)).abs() < 1e-6
        );
        assert_eq!(gpu0.temperature_c, Some(38.0));
        assert_eq!(gpu0.power_draw_watts, Some(45.2));
        assert_eq!(gpu0.power_limit_watts, Some(450.0));
        assert_eq!(gpu0.fan_speed_percent, Some(33.0));
        assert_eq!(gpu0.pstate, "P8");
        assert_eq!(gpu0.processes.len(), 1);
        assert_eq!(gpu0.processes[0].pid, 806308);
        assert_eq!(gpu0.processes[0].process_name, "VLLM::EngineCore");
        assert_eq!(gpu0.processes[0].user, "wgu");
        assert_eq!(
            gpu0.processes[0].command,
            "VLLM::EngineCore --tensor-parallel-size 1"
        );
        assert_eq!(gpu0.processes[0].used_mem_bytes, Some(9664 * 1024 * 1024));

        // GPU 1 上重复 PID 应合并累加显存，并按显存降序排列；缺少 ps 记录的进程回退使用 process_name。
        let gpu1 = &overview.gpus[1];
        assert_eq!(gpu1.index, 1);
        assert_eq!(gpu1.processes.len(), 2);
        assert_eq!(gpu1.processes[0].pid, 2171518);
        assert_eq!(gpu1.processes[0].user, "root");
        assert_eq!(
            gpu1.processes[0].command,
            "/usr/lib/ollama/llama-server --model /root/.ollama/models/gemma4 --port 38161"
        );
        assert_eq!(gpu1.processes[0].used_mem_bytes, Some(18260 * 1024 * 1024));
        assert_eq!(gpu1.processes[1].pid, 9001);
        assert_eq!(gpu1.processes[1].user, "");
        assert_eq!(gpu1.processes[1].command, "/opt/venv/bin/python3");
        assert_eq!(gpu1.processes[1].used_mem_bytes, Some(512 * 1024 * 1024));
    }

    #[test]
    fn handles_missing_gpu_and_na_fields() {
        assert!(parse_gpu("").is_none());
        assert!(parse_gpu("STATUS:NONE\n").is_none());
        assert!(parse_gpu("STATUS:OK\n").is_none());

        // 数据中心被动散热卡（无风扇/功耗不可用）与 [N/A] 字段应优雅降级为 None。
        let datacenter_gpu = r#"STATUS:OK
0, GPU-a100-01, NVIDIA A100-SXM4-80GB, 550.90.07, 88, [N/A], 40960, 81920, 52, [Not Supported], [Not Supported], [N/A], [N/A]
GPU_SECTION:APPS
GPU-a100-01, 4242, /usr/bin/python, [N/A]
"#;
        let overview = parse_gpu(datacenter_gpu).expect("应保留可用字段");
        assert_eq!(overview.driver_version, "550.90.07");
        let gpu = &overview.gpus[0];
        assert_eq!(gpu.utilization_percent, Some(88.0));
        assert_eq!(gpu.mem_utilization_percent, None);
        assert!((gpu.mem_usage_percent.unwrap() - 50.0).abs() < 1e-6);
        assert_eq!(gpu.temperature_c, Some(52.0));
        assert_eq!(gpu.power_draw_watts, None);
        assert_eq!(gpu.power_limit_watts, None);
        assert_eq!(gpu.fan_speed_percent, None);
        assert_eq!(gpu.pstate, "");
        assert_eq!(gpu.processes.len(), 1);
        assert_eq!(gpu.processes[0].used_mem_bytes, None);
    }

    #[test]
    fn parses_docker_availability_and_state_fallbacks() {
        let denied = parse_docker(
            "STATUS:ERR\npermission denied while trying to connect to the Docker daemon socket\n",
        );
        assert_eq!(denied.availability, DockerAvailability::PermissionDenied);
        assert!(denied.containers.is_empty());

        let unavailable = parse_docker(
            "STATUS:ERR\nCannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?\n",
        );
        assert_eq!(
            unavailable.availability,
            DockerAvailability::DaemonUnavailable
        );

        let other_err = parse_docker("STATUS:ERR\nunknown docker cli error\n");
        assert_eq!(other_err.availability, DockerAvailability::Error);
        assert_eq!(other_err.message, "unknown docker cli error");

        let empty_ok = parse_docker("STATUS:OK\n");
        assert_eq!(empty_ok.availability, DockerAvailability::Available);
        assert_eq!(empty_ok.running_count, 0);
        assert_eq!(empty_ok.total_count, 0);
        assert!(empty_ok.containers.is_empty());

        let inferred = parse_docker(
            "STATUS:OK\naaa111\tlegacy-app\tlegacy:1\t\tUp 2 hours (Paused)\t\nbbb222\tweb\tnginx\t\tUp 10 minutes\t\n",
        );
        assert_eq!(inferred.availability, DockerAvailability::Available);
        assert_eq!(inferred.running_count, 1);
        assert_eq!(inferred.total_count, 2);
        assert_eq!(inferred.containers[0].name, "web");
        assert_eq!(inferred.containers[0].state, DockerContainerState::Running);
        assert_eq!(inferred.containers[1].name, "legacy-app");
        assert_eq!(inferred.containers[1].state, DockerContainerState::Paused);
    }

    #[test]
    fn serializes_monitor_snapshot_and_events_with_exact_camel_case_fields() {
        let snap = MonitorSnapshot {
            timestamp_ms: 1_700_000_000_000,
            cpu_usage_percent: 33.5,
            cpu_cores: 8,
            load_1m: 0.4,
            load_5m: 0.3,
            load_15m: 0.2,
            mem_used_bytes: 1024,
            mem_total_bytes: 2048,
            mem_usage_percent: 50.0,
            net_rx_bytes_per_sec: 12_500.0,
            net_tx_bytes_per_sec: 3_400.0,
            net_error_per_sec: 0.5,
            pressure: PressureMetrics {
                cpu_some_avg10: Some(1.2),
                mem_some_avg10: Some(0.0),
                io_some_avg10: Some(3.4),
            },
            gpu: Some(GpuOverview {
                driver_version: "595.58.03".to_string(),
                gpus: vec![GpuDeviceMetric {
                    index: 0,
                    uuid: "GPU-dc242344".to_string(),
                    name: "NVIDIA GeForce RTX 4090".to_string(),
                    utilization_percent: Some(64.0),
                    mem_utilization_percent: Some(30.0),
                    mem_used_bytes: Some(12_884_901_888),
                    mem_total_bytes: Some(25_769_803_776),
                    mem_usage_percent: Some(50.0),
                    temperature_c: Some(58.0),
                    power_draw_watts: Some(210.5),
                    power_limit_watts: Some(450.0),
                    fan_speed_percent: Some(45.0),
                    pstate: "P2".to_string(),
                    processes: vec![GpuProcessMetric {
                        pid: 806308,
                        process_name: "VLLM::EngineCore".to_string(),
                        user: "wgu".to_string(),
                        command: "VLLM::EngineCore".to_string(),
                        used_mem_bytes: Some(10_737_418_240),
                    }],
                }],
            }),
            docker: DockerOverview {
                availability: DockerAvailability::Available,
                message: String::new(),
                running_count: 1,
                total_count: 2,
                containers: vec![
                    DockerContainerMetric {
                        id: "c0d39dcaeb9e".to_string(),
                        name: "nginx".to_string(),
                        image: "nginx:alpine".to_string(),
                        state: DockerContainerState::Running,
                        status: "Up 2 hours (healthy)".to_string(),
                        ports: "0.0.0.0:80->80/tcp".to_string(),
                    },
                    DockerContainerMetric {
                        id: "11ca6ddaa0dd".to_string(),
                        name: "redis".to_string(),
                        image: "redis:7".to_string(),
                        state: DockerContainerState::Exited,
                        status: "Exited (0) 1 hour ago".to_string(),
                        ports: String::new(),
                    },
                ],
            },
            disks: vec![DiskMetric {
                mount_point: "/".to_string(),
                filesystem: "/dev/sda1".to_string(),
                used_bytes: 512,
                total_bytes: 1024,
                usage_percent: 50.0,
            }],
        };

        let val = serde_json::to_value(&snap).unwrap();
        assert_eq!(val["timestampMs"], 1_700_000_000_000u64);
        assert_eq!(val["cpuUsagePercent"], 33.5);
        assert_eq!(val["cpuCores"], 8);
        assert_eq!(val["load1m"], 0.4);
        assert_eq!(val["load5m"], 0.3);
        assert_eq!(val["load15m"], 0.2);
        assert!(val.get("load_1m").is_none());
        assert_eq!(val["memUsedBytes"], 1024);
        assert_eq!(val["memTotalBytes"], 2048);
        assert_eq!(val["memUsagePercent"], 50.0);
        assert_eq!(val["netRxBytesPerSec"], 12_500.0);
        assert_eq!(val["netTxBytesPerSec"], 3_400.0);
        assert_eq!(val["netErrorPerSec"], 0.5);
        assert_eq!(val["pressure"]["cpuSomeAvg10"], 1.2);
        assert_eq!(val["pressure"]["memSomeAvg10"], 0.0);
        assert_eq!(val["pressure"]["ioSomeAvg10"], 3.4);
        assert_eq!(val["gpu"]["driverVersion"], "595.58.03");
        assert_eq!(val["gpu"]["gpus"][0]["index"], 0);
        assert_eq!(val["gpu"]["gpus"][0]["uuid"], "GPU-dc242344");
        assert_eq!(val["gpu"]["gpus"][0]["name"], "NVIDIA GeForce RTX 4090");
        assert_eq!(val["gpu"]["gpus"][0]["utilizationPercent"], 64.0);
        assert_eq!(val["gpu"]["gpus"][0]["memUtilizationPercent"], 30.0);
        assert_eq!(val["gpu"]["gpus"][0]["memUsedBytes"], 12_884_901_888u64);
        assert_eq!(val["gpu"]["gpus"][0]["memTotalBytes"], 25_769_803_776u64);
        assert_eq!(val["gpu"]["gpus"][0]["memUsagePercent"], 50.0);
        assert_eq!(val["gpu"]["gpus"][0]["temperatureC"], 58.0);
        assert_eq!(val["gpu"]["gpus"][0]["powerDrawWatts"], 210.5);
        assert_eq!(val["gpu"]["gpus"][0]["powerLimitWatts"], 450.0);
        assert_eq!(val["gpu"]["gpus"][0]["fanSpeedPercent"], 45.0);
        assert_eq!(val["gpu"]["gpus"][0]["pstate"], "P2");
        assert_eq!(val["gpu"]["gpus"][0]["processes"][0]["pid"], 806308);
        assert_eq!(
            val["gpu"]["gpus"][0]["processes"][0]["processName"],
            "VLLM::EngineCore"
        );
        assert_eq!(val["gpu"]["gpus"][0]["processes"][0]["user"], "wgu");
        assert_eq!(
            val["gpu"]["gpus"][0]["processes"][0]["command"],
            "VLLM::EngineCore"
        );
        assert_eq!(
            val["gpu"]["gpus"][0]["processes"][0]["usedMemBytes"],
            10_737_418_240u64
        );
        assert_eq!(val["docker"]["availability"], "available");
        assert_eq!(val["docker"]["runningCount"], 1);
        assert_eq!(val["docker"]["totalCount"], 2);
        assert_eq!(val["docker"]["containers"][0]["id"], "c0d39dcaeb9e");
        assert_eq!(val["docker"]["containers"][0]["name"], "nginx");
        assert_eq!(val["docker"]["containers"][0]["image"], "nginx:alpine");
        assert_eq!(val["docker"]["containers"][0]["state"], "running");
        assert_eq!(
            val["docker"]["containers"][0]["status"],
            "Up 2 hours (healthy)"
        );
        assert_eq!(
            val["docker"]["containers"][0]["ports"],
            "0.0.0.0:80->80/tcp"
        );
        assert_eq!(val["docker"]["containers"][1]["state"], "exited");
        assert_eq!(val["disks"][0]["mountPoint"], "/");
        assert_eq!(
            serde_json::to_value(DockerAvailability::NotInstalled).unwrap(),
            "notInstalled"
        );
        assert_eq!(
            serde_json::to_value(DockerAvailability::PermissionDenied).unwrap(),
            "permissionDenied"
        );
        assert_eq!(
            serde_json::to_value(DockerAvailability::DaemonUnavailable).unwrap(),
            "daemonUnavailable"
        );

        let event = serde_json::to_value(MonitorEvent::Snapshot(Box::new(snap))).unwrap();
        assert_eq!(event["event"], "snapshot");
        assert_eq!(event["data"]["load1m"], 0.4);
        assert_eq!(event["data"]["docker"]["runningCount"], 1);

        let connected = serde_json::to_value(MonitorEvent::Connected {
            monitor_id: "mon-1".to_string(),
        })
        .unwrap();
        assert_eq!(connected["event"], "connected");
        assert_eq!(connected["data"]["monitorId"], "mon-1");
    }
}
