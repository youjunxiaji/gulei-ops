use crate::monitor::{parse_docker_state, DockerContainerState};
use crate::ssh_pool::{PooledSession, SshAppError, SshPool};
use russh::ChannelMsg;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DETAIL_EXEC_TIMEOUT: Duration = Duration::from_secs(12);
const HEALTH_OUTPUT_MAX_CHARS: usize = 320;
const INSPECT_MARKER: &str = "===INSPECT===";
const STATS_MARKER: &str = "===STATS===";

// Docker 容器单条端口映射或暴露端口信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerPortBinding {
    pub container_port: String,
    pub host_ip: String,
    pub host_port: String,
}

// Docker 容器单个数据卷或路径挂载信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerMountInfo {
    pub mount_type: String,
    pub source: String,
    pub destination: String,
    pub mode: String,
    pub rw: bool,
}

// Docker 容器接入的单个网络配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerNetworkInfo {
    pub name: String,
    pub ip_address: String,
    pub gateway: String,
    pub mac_address: String,
    pub aliases: Vec<String>,
}

// Docker 容器健康检查状态与最近一次检测结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerHealthInfo {
    pub status: String,
    pub failing_streak: u64,
    pub last_output: String,
    pub last_exit_code: Option<i64>,
    pub last_checked_at: String,
}

// Docker 容器瞬时资源占用快照（来自 docker stats --no-stream）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerContainerStats {
    pub cpu_percent: f64,
    pub cpu_percent_text: String,
    pub mem_usage: String,
    pub mem_percent: f64,
    pub mem_percent_text: String,
    pub net_io: String,
    pub block_io: String,
    pub pids: String,
}

// Docker 容器只读详情汇总（按需由 docker inspect 与 docker stats 采集）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerContainerDetail {
    pub id: String,
    pub short_id: String,
    pub name: String,
    pub image: String,
    pub state: DockerContainerState,
    pub status_text: String,
    pub running: bool,
    pub oom_killed: bool,
    pub exit_code: i64,
    pub pid: i64,
    pub restart_count: u64,
    pub restart_policy: String,
    pub platform: String,
    pub created_at: String,
    pub started_at: String,
    pub finished_at: String,
    pub working_dir: String,
    pub command: String,
    pub network_mode: String,
    pub compose_project: String,
    pub compose_service: String,
    pub health: Option<DockerHealthInfo>,
    pub ports: Vec<DockerPortBinding>,
    pub mounts: Vec<DockerMountInfo>,
    pub networks: Vec<DockerNetworkInfo>,
    pub stats: Option<DockerContainerStats>,
    pub fetched_at_ms: u64,
}

// 校验并规范化远程 Docker 容器标识（容器 ID 或容器名），防止参数或命令注入。
pub fn validate_container_identifier(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_start_matches('/');
    if trimmed.is_empty() {
        return Err("容器标识不能为空".to_string());
    }
    if trimmed.len() > 256 {
        return Err("容器标识长度超出限制".to_string());
    }
    if trimmed.starts_with('-') {
        return Err("非法容器标识".to_string());
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
    {
        return Err("容器标识包含非法字符".to_string());
    }
    Ok(trimmed.to_string())
}

// 对 POSIX shell 参数执行单引号安全转义。
fn shell_single_quote(input: &str) -> String {
    format!("'{}'", input.replace('\'', "'\"'\"'"))
}

// 构造单次 SSH 往返执行的只读详情采集命令（docker inspect + 运行中容器的 docker stats）。
pub fn build_inspect_command(container_id: &str) -> Result<String, String> {
    let validated = validate_container_identifier(container_id)?;
    let quoted = shell_single_quote(&validated);
    Ok(format!(
        concat!(
            r#"PATH="$PATH:/usr/local/bin:/usr/sbin"; "#,
            r#"printf '{inspect_marker}\n'; "#,
            r#"if ! command -v docker >/dev/null 2>&1; then "#,
            r#"printf 'STATUS:NOT_INSTALLED\n'; exit 0; fi; "#,
            r#"inspect_out=$(docker inspect {quoted} 2>&1); "#,
            r#"inspect_rc=$?; "#,
            r#"if [ "$inspect_rc" -ne 0 ]; then "#,
            r#"printf 'STATUS:ERR\n%s\n' "$inspect_out"; exit 0; fi; "#,
            r#"printf 'STATUS:OK\n%s\n' "$inspect_out"; "#,
            r#"printf '{stats_marker}\n'; "#,
            r#"case "$inspect_out" in "#,
            r#"*'"Running": true'*|*'"Running":true'*) "#,
            r#"stats_out=$(docker stats --no-stream --format '{{{{.CPUPerc}}}}{{{{"\t"}}}}{{{{.MemUsage}}}}{{{{"\t"}}}}{{{{.MemPerc}}}}{{{{"\t"}}}}{{{{.NetIO}}}}{{{{"\t"}}}}{{{{.BlockIO}}}}{{{{"\t"}}}}{{{{.PIDs}}}}' {quoted} 2>&1); "#,
            r#"stats_rc=$?; "#,
            r#"if [ "$stats_rc" -eq 0 ]; then printf 'STATUS:OK\n%s\n' "$stats_out"; else printf 'STATUS:ERR\n%s\n' "$stats_out"; fi ;; "#,
            r#"*) printf 'STATUS:SKIPPED\n' ;; "#,
            r#"esac"#
        ),
        inspect_marker = INSPECT_MARKER,
        stats_marker = STATS_MARKER,
        quoted = quoted,
    ))
}

// 复用主机 SSH 连接按需采集单个 Docker 容器的只读配置详情与实时资源占用。
pub async fn inspect_docker_container(
    ssh_pool: &SshPool,
    host_alias: &str,
    container_id: &str,
    passphrase: Option<&str>,
) -> Result<DockerContainerDetail, String> {
    let command = build_inspect_command(container_id)?;
    let mut pooled = ssh_pool
        .acquire(host_alias, passphrase)
        .await
        .map_err(|err| err.to_string())?;

    let exec_result = exec_with_retry(ssh_pool, &mut pooled, passphrase, &command).await;
    let transport_broken = pooled.handle.is_closed();

    if transport_broken {
        ssh_pool.invalidate(&pooled.host_alias, pooled.handle_id).await;
    } else {
        ssh_pool.release(&pooled.host_alias, pooled.handle_id).await;
    }

    let raw_output = exec_result.map_err(|err| err.to_string())?;
    parse_docker_detail_output(&raw_output, now_unix_millis())
}

async fn exec_with_retry(
    ssh_pool: &SshPool,
    pooled: &mut PooledSession,
    passphrase: Option<&str>,
    command: &str,
) -> Result<String, SshAppError> {
    match exec_remote_command(&pooled.handle, command).await {
        Ok(output) => {
            pooled.reused = false;
            Ok(output)
        }
        Err(first_err) if pooled.reused => {
            ssh_pool.invalidate(&pooled.host_alias, pooled.handle_id).await;
            let fresh = ssh_pool.acquire(&pooled.host_alias, passphrase).await?;
            *pooled = fresh;
            exec_remote_command(&pooled.handle, command)
                .await
                .map_err(|_| first_err)
        }
        Err(err) => Err(err),
    }
}

async fn exec_remote_command(
    handle: &russh::client::Handle<crate::ssh_pool::SshClientHandler>,
    command: &str,
) -> Result<String, SshAppError> {
    tokio::time::timeout(DETAIL_EXEC_TIMEOUT, async {
        let mut channel = handle
            .channel_open_session()
            .await
            .map_err(|err| SshAppError::channel_error(format!("打开 Docker 详情通道失败: {err}")))?;
        channel
            .exec(true, command)
            .await
            .map_err(|err| SshAppError::channel_error(format!("执行 Docker 详情命令失败: {err}")))?;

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
    .map_err(|_| SshAppError::channel_error("获取 Docker 容器详情超时"))?
}

// 解析单次只读采集命令的合并输出，生成结构化的 Docker 容器详情。
pub fn parse_docker_detail_output(
    output: &str,
    fetched_at_ms: u64,
) -> Result<DockerContainerDetail, String> {
    let (inspect_section, stats_section) = split_detail_sections(output);
    let inspect_json_raw = extract_status_payload(inspect_section, "Docker 详情")?;

    let parsed: Value = serde_json::from_str(inspect_json_raw)
        .map_err(|err| format!("解析 docker inspect JSON 失败: {err}"))?;
    let item = parsed
        .as_array()
        .and_then(|arr| arr.first())
        .or_else(|| parsed.is_object().then_some(&parsed))
        .ok_or_else(|| "docker inspect 返回内容为空".to_string())?;

    let id = json_str(item, &["Id"]);
    let short_id = if id.len() > 12 {
        id.chars().take(12).collect()
    } else {
        id.clone()
    };
    let name = json_str(item, &["Name"]).trim_start_matches('/').to_string();
    let config_image = json_str(item, &["Config", "Image"]);
    let image = if !config_image.is_empty() {
        config_image
    } else {
        json_str(item, &["Image"])
    };

    let state_obj = item.get("State");
    let state_status = state_obj
        .and_then(|s| s.get("Status"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let running = state_obj
        .and_then(|s| s.get("Running"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let oom_killed = state_obj
        .and_then(|s| s.get("OOMKilled"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let exit_code = state_obj
        .and_then(|s| s.get("ExitCode"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let pid = state_obj
        .and_then(|s| s.get("Pid"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let state_error = state_obj
        .and_then(|s| s.get("Error"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let started_at = normalize_docker_timestamp(
        state_obj
            .and_then(|s| s.get("StartedAt"))
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    let finished_at = normalize_docker_timestamp(
        state_obj
            .and_then(|s| s.get("FinishedAt"))
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    let created_at = normalize_docker_timestamp(&json_str(item, &["Created"]));

    let state = parse_docker_state(&state_status, &state_status);
    let status_text = if !state_error.is_empty() {
        state_error
    } else if oom_killed {
        format!("OOMKilled (退出码 {exit_code})")
    } else {
        state_status
    };

    let restart_count = item
        .get("RestartCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let restart_policy = parse_restart_policy(item);
    let platform = json_str(item, &["Platform"]);
    let working_dir = json_str(item, &["Config", "WorkingDir"]);
    let command = parse_command(item);
    let network_mode = json_str(item, &["HostConfig", "NetworkMode"]);

    let labels = item.get("Config").and_then(|c| c.get("Labels"));
    let compose_project = labels
        .and_then(|l| l.get("com.docker.compose.project"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let compose_service = labels
        .and_then(|l| l.get("com.docker.compose.service"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let health = state_obj
        .and_then(|s| s.get("Health"))
        .and_then(parse_health_info);
    let ports = parse_ports(item);
    let mounts = parse_mounts(item);
    let networks = parse_networks(item);
    let stats = parse_stats_section(stats_section);

    Ok(DockerContainerDetail {
        id,
        short_id,
        name,
        image,
        state,
        status_text,
        running,
        oom_killed,
        exit_code,
        pid,
        restart_count,
        restart_policy,
        platform,
        created_at,
        started_at,
        finished_at,
        working_dir,
        command,
        network_mode,
        compose_project,
        compose_service,
        health,
        ports,
        mounts,
        networks,
        stats,
        fetched_at_ms,
    })
}

fn split_detail_sections(output: &str) -> (&str, &str) {
    let after_inspect = match output.find(INSPECT_MARKER) {
        Some(pos) => &output[pos + INSPECT_MARKER.len()..],
        None => output,
    };

    if let Some(stats_pos) = after_inspect.find(STATS_MARKER) {
        let inspect_part = after_inspect[..stats_pos].trim();
        let stats_part = after_inspect[stats_pos + STATS_MARKER.len()..].trim();
        (inspect_part, stats_part)
    } else {
        (after_inspect.trim(), "")
    }
}

fn extract_status_payload<'a>(section: &'a str, label: &str) -> Result<&'a str, String> {
    let trimmed = section.trim();
    if trimmed.is_empty() {
        return Err(format!("远程未返回 {label} 输出"));
    }

    let mut lines = trimmed.splitn(2, '\n');
    let first_line = lines.next().unwrap_or("").trim();
    let rest = lines.next().unwrap_or("").trim();

    match first_line {
        "STATUS:OK" => Ok(rest),
        "STATUS:NOT_INSTALLED" => Err("目标主机未安装 Docker".to_string()),
        "STATUS:ERR" => Err(classify_docker_error(rest)),
        _ => Err(format!("无法识别远程 {label} 状态输出")),
    }
}

fn classify_docker_error(raw_err: &str) -> String {
    let detail = raw_err
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("执行 docker inspect 失败");
    let lower = detail.to_ascii_lowercase();

    if lower.contains("no such object") || lower.contains("no such container") {
        "该容器已不存在或已被移除".to_string()
    } else if lower.contains("permission denied") {
        "当前 SSH 用户无权限访问 Docker Daemon".to_string()
    } else if lower.contains("cannot connect to the docker daemon")
        || lower.contains("is the docker daemon running")
        || lower.contains("connection refused")
    {
        "Docker 服务未运行或无法连接 Daemon".to_string()
    } else {
        format!("获取容器详情失败: {detail}")
    }
}

fn parse_stats_section(section: &str) -> Option<DockerContainerStats> {
    let trimmed = section.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut lines = trimmed.splitn(2, '\n');
    let header = lines.next().unwrap_or("").trim();
    if header != "STATUS:OK" {
        return None;
    }

    let data_line = lines
        .next()
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let cols: Vec<&str> = data_line.split('\t').collect();
    if cols.len() < 6 {
        return None;
    }

    let cpu_percent_text = cols[0].trim().to_string();
    let mem_usage = cols[1].trim().to_string();
    let mem_percent_text = cols[2].trim().to_string();
    let net_io = cols[3].trim().to_string();
    let block_io = cols[4].trim().to_string();
    let pids = cols[5].trim().to_string();

    Some(DockerContainerStats {
        cpu_percent: parse_percent_value(&cpu_percent_text),
        cpu_percent_text,
        mem_usage,
        mem_percent: parse_percent_value(&mem_percent_text),
        mem_percent_text,
        net_io,
        block_io,
        pids,
    })
}

fn parse_percent_value(raw: &str) -> f64 {
    let cleaned = raw.trim().trim_end_matches('%').trim();
    cleaned
        .parse::<f64>()
        .ok()
        .filter(|val| val.is_finite() && *val >= 0.0)
        .unwrap_or(0.0)
}

fn parse_restart_policy(item: &Value) -> String {
    let policy = item.get("HostConfig").and_then(|hc| hc.get("RestartPolicy"));
    let name = policy
        .and_then(|p| p.get("Name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        return "no".to_string();
    }
    let max_retry = policy
        .and_then(|p| p.get("MaximumRetryCount"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if name == "on-failure" && max_retry > 0 {
        format!("{name} (max {max_retry})")
    } else {
        name.to_string()
    }
}

fn parse_command(item: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    for key in ["Entrypoint", "Cmd"] {
        if let Some(arr) = item
            .get("Config")
            .and_then(|c| c.get(key))
            .and_then(Value::as_array)
        {
            for elem in arr {
                if let Some(text) = elem.as_str() {
                    if text.contains(char::is_whitespace) || text.is_empty() {
                        parts.push(format!("\"{}\"", text.replace('"', "\\\"")));
                    } else {
                        parts.push(text.to_string());
                    }
                }
            }
        }
    }
    parts.join(" ")
}

fn parse_health_info(health: &Value) -> Option<DockerHealthInfo> {
    let status = health
        .get("Status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if status.is_empty() || status.eq_ignore_ascii_case("none") {
        return None;
    }

    let failing_streak = health
        .get("FailingStreak")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let last_entry = health
        .get("Log")
        .and_then(Value::as_array)
        .and_then(|logs| logs.last());

    let last_output = last_entry
        .and_then(|entry| entry.get("Output"))
        .and_then(Value::as_str)
        .map(truncate_health_output)
        .unwrap_or_default();
    let last_exit_code = last_entry
        .and_then(|entry| entry.get("ExitCode"))
        .and_then(Value::as_i64);
    let last_checked_at = last_entry
        .and_then(|entry| entry.get("End"))
        .and_then(Value::as_str)
        .map(normalize_docker_timestamp)
        .unwrap_or_default();

    Some(DockerHealthInfo {
        status,
        failing_streak,
        last_output,
        last_exit_code,
        last_checked_at,
    })
}

fn truncate_health_output(raw: &str) -> String {
    let compact = raw.trim();
    if compact.chars().count() <= HEALTH_OUTPUT_MAX_CHARS {
        compact.to_string()
    } else {
        let prefix: String = compact.chars().take(HEALTH_OUTPUT_MAX_CHARS).collect();
        format!("{prefix}...")
    }
}

fn parse_ports(item: &Value) -> Vec<DockerPortBinding> {
    let mut bindings: Vec<DockerPortBinding> = Vec::new();
    let mut seen_container_ports: HashSet<String> = HashSet::new();
    let mut seen_tuples: HashSet<(String, String, String)> = HashSet::new();

    if let Some(ports_map) = item
        .get("NetworkSettings")
        .and_then(|ns| ns.get("Ports"))
        .and_then(Value::as_object)
    {
        for (container_port, target) in ports_map {
            seen_container_ports.insert(container_port.clone());
            if let Some(entries) = target.as_array() {
                if entries.is_empty() {
                    let tuple = (container_port.clone(), String::new(), String::new());
                    if seen_tuples.insert(tuple) {
                        bindings.push(DockerPortBinding {
                            container_port: container_port.clone(),
                            host_ip: String::new(),
                            host_port: String::new(),
                        });
                    }
                    continue;
                }
                for entry in entries {
                    let host_ip = entry
                        .get("HostIp")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let host_port = entry
                        .get("HostPort")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let tuple = (container_port.clone(), host_ip.clone(), host_port.clone());
                    if seen_tuples.insert(tuple) {
                        bindings.push(DockerPortBinding {
                            container_port: container_port.clone(),
                            host_ip,
                            host_port,
                        });
                    }
                }
            } else {
                let tuple = (container_port.clone(), String::new(), String::new());
                if seen_tuples.insert(tuple) {
                    bindings.push(DockerPortBinding {
                        container_port: container_port.clone(),
                        host_ip: String::new(),
                        host_port: String::new(),
                    });
                }
            }
        }
    }

    if let Some(exposed_map) = item
        .get("Config")
        .and_then(|c| c.get("ExposedPorts"))
        .and_then(Value::as_object)
    {
        for container_port in exposed_map.keys() {
            if !seen_container_ports.contains(container_port) {
                bindings.push(DockerPortBinding {
                    container_port: container_port.clone(),
                    host_ip: String::new(),
                    host_port: String::new(),
                });
            }
        }
    }

    bindings.sort_by(|a, b| {
        let a_published = !a.host_port.is_empty();
        let b_published = !b.host_port.is_empty();
        b_published
            .cmp(&a_published)
            .then_with(|| parse_port_number(&a.container_port).cmp(&parse_port_number(&b.container_port)))
            .then_with(|| a.container_port.cmp(&b.container_port))
            .then_with(|| a.host_port.cmp(&b.host_port))
            .then_with(|| a.host_ip.cmp(&b.host_ip))
    });

    bindings
}

fn parse_port_number(port_spec: &str) -> u32 {
    port_spec
        .split('/')
        .next()
        .and_then(|num| num.parse::<u32>().ok())
        .unwrap_or(u32::MAX)
}

fn parse_mounts(item: &Value) -> Vec<DockerMountInfo> {
    let Some(arr) = item.get("Mounts").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut mounts: Vec<DockerMountInfo> = arr
        .iter()
        .map(|entry| {
            let mount_type = entry
                .get("Type")
                .and_then(Value::as_str)
                .unwrap_or("bind")
                .trim()
                .to_string();
            let raw_source = entry
                .get("Source")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let source = if !raw_source.is_empty() {
                raw_source.to_string()
            } else {
                entry
                    .get("Name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            let destination = entry
                .get("Destination")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let mode = entry
                .get("Mode")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let rw = entry.get("RW").and_then(Value::as_bool).unwrap_or(true);

            DockerMountInfo {
                mount_type,
                source,
                destination,
                mode,
                rw,
            }
        })
        .collect();

    mounts.sort_by(|a, b| a.destination.cmp(&b.destination));
    mounts
}

fn parse_networks(item: &Value) -> Vec<DockerNetworkInfo> {
    let Some(map) = item
        .get("NetworkSettings")
        .and_then(|ns| ns.get("Networks"))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };

    let mut networks: Vec<DockerNetworkInfo> = map
        .iter()
        .map(|(name, net)| {
            let ip_address = net
                .get("IPAddress")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let gateway = net
                .get("Gateway")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let mac_address = net
                .get("MacAddress")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let aliases = net
                .get("Aliases")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|alias| !alias.is_empty())
                        .map(ToString::to_string)
                        .collect()
                })
                .unwrap_or_default();

            DockerNetworkInfo {
                name: name.clone(),
                ip_address,
                gateway,
                mac_address,
                aliases,
            }
        })
        .collect();

    networks.sort_by(|a, b| a.name.cmp(&b.name));
    networks
}

fn json_str(root: &Value, path: &[&str]) -> String {
    let mut current = root;
    for key in path {
        match current.get(*key) {
            Some(next) => current = next,
            None => return String::new(),
        }
    }
    current.as_str().unwrap_or("").trim().to_string()
}

fn normalize_docker_timestamp(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("0001-01-01") {
        String::new()
    } else {
        trimmed.to_string()
    }
}

fn now_unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_container_identifiers_and_rejects_injection() {
        assert_eq!(
            validate_container_identifier("1Panel-postgresql-wTwk").unwrap(),
            "1Panel-postgresql-wTwk"
        );
        assert_eq!(
            validate_container_identifier(" /abc123def456 ").unwrap(),
            "abc123def456"
        );
        assert!(validate_container_identifier("").is_err());
        assert!(validate_container_identifier("--format").is_err());
        assert!(validate_container_identifier("foo; rm -rf /").is_err());
        assert!(validate_container_identifier("foo$(whoami)").is_err());

        let cmd = build_inspect_command("1Panel-redis-P5f7").unwrap();
        assert!(cmd.contains("docker inspect '1Panel-redis-P5f7'"));
        assert!(cmd.contains("docker stats --no-stream"));
    }

    #[test]
    fn parses_running_container_inspect_and_stats_and_matches_typescript_contract() {
        let sample = r#"===INSPECT===
STATUS:OK
[
    {
        "Id": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "Created": "2026-01-15T08:12:34.123456789Z",
        "Name": "/1Panel-postgresql-wTwk",
        "RestartCount": 2,
        "Platform": "linux",
        "State": {
            "Status": "running",
            "Running": true,
            "OOMKilled": false,
            "Pid": 14820,
            "ExitCode": 0,
            "Error": "",
            "StartedAt": "2026-04-01T10:00:00.000000000Z",
            "FinishedAt": "0001-01-01T00:00:00Z",
            "Health": {
                "Status": "healthy",
                "FailingStreak": 0,
                "Log": [
                    {
                        "Start": "2026-12-01T09:00:00Z",
                        "End": "2026-12-01T09:00:01Z",
                        "ExitCode": 0,
                        "Output": "accepting connections\n"
                    }
                ]
            }
        },
        "HostConfig": {
            "NetworkMode": "1panel-network",
            "RestartPolicy": {
                "Name": "always",
                "MaximumRetryCount": 0
            }
        },
        "Mounts": [
            {
                "Type": "bind",
                "Source": "/opt/1panel/apps/postgresql/data",
                "Destination": "/var/lib/postgresql/data",
                "Mode": "rw",
                "RW": true
            },
            {
                "Type": "volume",
                "Name": "pg_wal",
                "Source": "",
                "Destination": "/pg/wal",
                "Mode": "ro",
                "RW": false
            }
        ],
        "Config": {
            "Image": "postgres:17.4-alpine",
            "WorkingDir": "/",
            "Entrypoint": ["docker-entrypoint.sh"],
            "Cmd": ["postgres", "-c", "max_connections=200"],
            "ExposedPorts": {
                "5432/tcp": {},
                "9187/tcp": {}
            },
            "Labels": {
                "com.docker.compose.project": "1panel-postgresql",
                "com.docker.compose.service": "postgresql"
            }
        },
        "NetworkSettings": {
            "Ports": {
                "5432/tcp": [
                    {
                        "HostIp": "127.0.0.1",
                        "HostPort": "5432"
                    }
                ]
            },
            "Networks": {
                "1panel-network": {
                    "IPAddress": "172.18.0.4",
                    "Gateway": "172.18.0.1",
                    "MacAddress": "02:42:ac:12:00:04",
                    "Aliases": ["postgresql", "9f86d081884c"]
                }
            }
        }
    }
]
===STATS===
STATUS:OK
1.84%	128.4MiB / 31.3GiB	0.40%	412MB / 1.09GB	56.2MB / 218MB	14
"#;

        let detail = parse_docker_detail_output(sample, 1_764_576_000_000).unwrap();
        assert_eq!(detail.short_id, "9f86d081884c");
        assert_eq!(detail.name, "1Panel-postgresql-wTwk");
        assert_eq!(detail.image, "postgres:17.4-alpine");
        assert_eq!(detail.state, DockerContainerState::Running);
        assert!(detail.running);
        assert_eq!(detail.pid, 14820);
        assert_eq!(detail.restart_count, 2);
        assert_eq!(detail.restart_policy, "always");
        assert_eq!(detail.finished_at, "");
        assert_eq!(detail.compose_project, "1panel-postgresql");
        assert_eq!(detail.compose_service, "postgresql");
        assert_eq!(
            detail.command,
            "docker-entrypoint.sh postgres -c max_connections=200"
        );

        let health = detail.health.as_ref().expect("应解析健康检查信息");
        assert_eq!(health.status, "healthy");
        assert_eq!(health.last_output, "accepting connections");
        assert_eq!(health.last_exit_code, Some(0));

        assert_eq!(detail.ports.len(), 2);
        assert_eq!(detail.ports[0].container_port, "5432/tcp");
        assert_eq!(detail.ports[0].host_ip, "127.0.0.1");
        assert_eq!(detail.ports[0].host_port, "5432");
        assert_eq!(detail.ports[1].container_port, "9187/tcp");
        assert_eq!(detail.ports[1].host_port, "");

        assert_eq!(detail.mounts.len(), 2);
        assert_eq!(detail.mounts[0].destination, "/pg/wal");
        assert_eq!(detail.mounts[0].source, "pg_wal");
        assert!(!detail.mounts[0].rw);
        assert_eq!(detail.mounts[1].destination, "/var/lib/postgresql/data");

        assert_eq!(detail.networks.len(), 1);
        assert_eq!(detail.networks[0].ip_address, "172.18.0.4");

        let stats = detail.stats.as_ref().expect("应解析容器资源统计");
        assert!((stats.cpu_percent - 1.84).abs() < 1e-6);
        assert!((stats.mem_percent - 0.40).abs() < 1e-6);
        assert_eq!(stats.mem_usage, "128.4MiB / 31.3GiB");
        assert_eq!(stats.net_io, "412MB / 1.09GB");
        assert_eq!(stats.block_io, "56.2MB / 218MB");
        assert_eq!(stats.pids, "14");

        // 校验序列化后的 camelCase 字段与 src/types/ops.ts 对齐
        let val = serde_json::to_value(&detail).unwrap();
        assert_eq!(val["shortId"], "9f86d081884c");
        assert_eq!(val["restartCount"], 2);
        assert_eq!(val["restartPolicy"], "always");
        assert_eq!(val["composeProject"], "1panel-postgresql");
        assert_eq!(val["ports"][0]["containerPort"], "5432/tcp");
        assert_eq!(val["mounts"][0]["mountType"], "volume");
        assert_eq!(val["networks"][0]["ipAddress"], "172.18.0.4");
        assert_eq!(val["stats"]["cpuPercentText"], "1.84%");
        assert_eq!(val["fetchedAtMs"], 1_764_576_000_000u64);
    }

    #[test]
    fn parses_stopped_container_with_oom_and_skipped_stats() {
        let sample = r#"===INSPECT===
STATUS:OK
[
    {
        "Id": "abcdef1234567890",
        "Created": "2026-05-01T00:00:00Z",
        "Name": "/worker-oom",
        "RestartCount": 5,
        "State": {
            "Status": "exited",
            "Running": false,
            "OOMKilled": true,
            "Pid": 0,
            "ExitCode": 137,
            "StartedAt": "2026-05-01T01:00:00Z",
            "FinishedAt": "2026-05-01T02:00:00Z"
        },
        "HostConfig": {
            "RestartPolicy": {
                "Name": "on-failure",
                "MaximumRetryCount": 5
            }
        },
        "Config": {
            "Image": "my-worker:latest"
        }
    }
]
===STATS===
STATUS:SKIPPED
"#;

        let detail = parse_docker_detail_output(sample, 1000).unwrap();
        assert_eq!(detail.state, DockerContainerState::Exited);
        assert!(!detail.running);
        assert!(detail.oom_killed);
        assert_eq!(detail.exit_code, 137);
        assert_eq!(detail.status_text, "OOMKilled (退出码 137)");
        assert_eq!(detail.restart_policy, "on-failure (max 5)");
        assert!(detail.stats.is_none());
    }

    #[test]
    fn returns_friendly_error_when_container_missing_or_permission_denied() {
        let missing = "===INSPECT===\nSTATUS:ERR\nError: No such object: deadbeef\n";
        let err = parse_docker_detail_output(missing, 0).unwrap_err();
        assert!(err.contains("不存在"));

        let denied =
            "===INSPECT===\nSTATUS:ERR\npermission denied while trying to connect to the Docker daemon socket\n";
        let err = parse_docker_detail_output(denied, 0).unwrap_err();
        assert!(err.contains("无权限"));

        let not_installed = "===INSPECT===\nSTATUS:NOT_INSTALLED\n";
        let err = parse_docker_detail_output(not_installed, 0).unwrap_err();
        assert!(err.contains("未安装"));
    }
}
