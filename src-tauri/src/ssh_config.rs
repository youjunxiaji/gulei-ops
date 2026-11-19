use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

// 单个 SSH 主机配置项，对应 ~/.ssh/config 中的非通配符 Host 条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshHostConfig {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: u16,
    pub identity_file: Option<String>,
    pub identities_only: bool,
}

#[derive(Debug, Default, Clone)]
struct PartialHostConfig {
    hostname: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<String>,
    identities_only: Option<bool>,
}

impl PartialHostConfig {
    fn apply_directive(&mut self, key: &str, value: &str, home_dir: &Path) {
        match key.to_ascii_lowercase().as_str() {
            "hostname" => {
                if self.hostname.is_none() {
                    let cleaned = strip_quotes(value);
                    if !cleaned.is_empty() {
                        self.hostname = Some(cleaned.to_string());
                    }
                }
            }
            "user" => {
                if self.user.is_none() {
                    let cleaned = strip_quotes(value);
                    if !cleaned.is_empty() {
                        self.user = Some(cleaned.to_string());
                    }
                }
            }
            "port" => {
                if self.port.is_none() {
                    let cleaned = strip_quotes(value);
                    if let Ok(port) = cleaned.parse::<u16>() {
                        self.port = Some(port);
                    }
                }
            }
            "identityfile" => {
                if self.identity_file.is_none() {
                    let cleaned = strip_quotes(value);
                    if !cleaned.is_empty() {
                        self.identity_file = Some(expand_tilde(cleaned, home_dir));
                    }
                }
            }
            "identitiesonly" => {
                if self.identities_only.is_none() {
                    let cleaned = strip_quotes(value);
                    match cleaned.to_ascii_lowercase().as_str() {
                        "yes" | "true" => self.identities_only = Some(true),
                        "no" | "false" => self.identities_only = Some(false),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

// 读取当前用户的 ~/.ssh/config 并解析全部非通配符主机。
pub fn load_ssh_hosts() -> Result<Vec<SshHostConfig>, String> {
    let home_dir = dirs::home_dir().ok_or_else(|| "无法获取当前用户主目录".to_string())?;
    let config_path = home_dir.join(".ssh").join("config");
    if !config_path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(&config_path)
        .map_err(|err| format!("读取 {} 失败: {err}", config_path.display()))?;
    let default_user = default_system_user();
    Ok(parse_ssh_config(&content, &home_dir, &default_user))
}

// 按别名查找单个 SSH 主机配置。
pub fn find_ssh_host(alias: &str) -> Result<Option<SshHostConfig>, String> {
    let hosts = load_ssh_hosts()?;
    Ok(hosts.into_iter().find(|host| host.alias == alias))
}

// 解析 OpenSSH 配置文件文本，支持全局默认值与多别名行。
pub fn parse_ssh_config(
    content: &str,
    home_dir: &Path,
    default_user: &str,
) -> Vec<SshHostConfig> {
    let mut global_defaults = PartialHostConfig::default();
    let mut host_order: Vec<String> = Vec::new();
    let mut host_map: HashMap<String, PartialHostConfig> = HashMap::new();

    // 当前指令作用的目标：全局默认段、具体主机列表或被忽略的通配符段。
    let mut in_global_section = true;
    let mut active_aliases: Vec<String> = Vec::new();

    for raw_line in content.lines() {
        let Some(cleaned_line) = strip_comments(raw_line) else {
            continue;
        };
        let Some((key, value)) = split_directive(cleaned_line) else {
            continue;
        };

        let lower_key = key.to_ascii_lowercase();
        if lower_key == "host" {
            let patterns = split_host_patterns(value);
            in_global_section = patterns.iter().any(|pattern| pattern == "*");
            active_aliases.clear();

            for pattern in patterns {
                if is_wildcard_or_negated(&pattern) {
                    continue;
                }
                if !host_map.contains_key(&pattern) {
                    host_order.push(pattern.clone());
                    host_map.insert(pattern.clone(), PartialHostConfig::default());
                }
                active_aliases.push(pattern);
            }
            continue;
        }

        if lower_key == "match" {
            in_global_section = false;
            active_aliases.clear();
            continue;
        }

        if in_global_section {
            global_defaults.apply_directive(key, value, home_dir);
        }
        for alias in &active_aliases {
            if let Some(entry) = host_map.get_mut(alias) {
                entry.apply_directive(key, value, home_dir);
            }
        }
    }

    host_order
        .into_iter()
        .filter_map(|alias| {
            let entry = host_map.remove(&alias)?;
            let hostname = entry
                .hostname
                .or_else(|| global_defaults.hostname.clone())
                .unwrap_or_else(|| alias.clone());
            let user = entry
                .user
                .or_else(|| global_defaults.user.clone())
                .unwrap_or_else(|| default_user.to_string());
            let port = entry.port.or(global_defaults.port).unwrap_or(22);
            let identity_file = entry
                .identity_file
                .or_else(|| global_defaults.identity_file.clone());
            let identities_only = entry
                .identities_only
                .or(global_defaults.identities_only)
                .unwrap_or(false);

            Some(SshHostConfig {
                alias,
                hostname,
                user,
                port,
                identity_file,
                identities_only,
            })
        })
        .collect()
}

fn default_system_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "root".to_string())
}

// 去除行首注释及引号外的行内注释，空行返回 None。
fn strip_comments(line: &str) -> Option<&str> {
    let mut in_double_quotes = false;
    let mut prev_is_ws = true;
    let mut cut_index = line.len();

    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => {
                in_double_quotes = !in_double_quotes;
                prev_is_ws = false;
            }
            '#' if !in_double_quotes && prev_is_ws => {
                cut_index = idx;
                break;
            }
            c if c.is_whitespace() => {
                prev_is_ws = true;
            }
            _ => {
                prev_is_ws = false;
            }
        }
    }

    let trimmed = line[..cut_index].trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

// 拆分指令键与值，兼容空格分隔和等号分隔。
fn split_directive(line: &str) -> Option<(&str, &str)> {
    let sep_idx = line.find(|ch: char| ch.is_whitespace() || ch == '=')?;
    let key = &line[..sep_idx];
    let mut rest = line[sep_idx..].trim_start();
    if let Some(after_eq) = rest.strip_prefix('=') {
        rest = after_eq.trim_start();
    }
    let value = rest.trim();
    if key.is_empty() || value.is_empty() {
        None
    } else {
        Some((key, value))
    }
}

// 按空白切分 Host 行的多个别名模式，并保留引号包裹的值。
fn split_host_patterns(value: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for ch in value.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    result.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        result.push(current);
    }
    result
}

fn is_wildcard_or_negated(pattern: &str) -> bool {
    pattern.contains('*') || pattern.contains('?') || pattern.starts_with('!')
}

fn strip_quotes(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

// 展开路径开头的 ~/ 或单独的 ~。
fn expand_tilde(path: &str, home_dir: &Path) -> String {
    if path == "~" {
        return home_dir.to_string_lossy().into_owned();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        let expanded: PathBuf = home_dir.join(rest);
        return expanded.to_string_lossy().into_owned();
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hosts_with_ports_keys_comments_and_wildcards() {
        let sample = r#"
            # 全局注释与默认配置
            Host 198
                HostName 10.10.0.198
                User deploy
                IdentityFile "~/.ssh/id_ed25519"
                IdentitiesOnly yes

            Host 199 # 带自定义端口和 RSA 密钥
                hostname=10.10.0.199
                user = admin
                Port=10000
                identityfile ~/.ssh/id_rsa
                identitiesonly true

            Host app-a app-b *.internal
                HostName 10.10.0.200

            Host web-?
                HostName 10.10.0.201

            Host *
                User fallback-user
                Port 2222
                IdentityFile ~/.ssh/id_default
                IdentitiesOnly no
        "#;

        let home = Path::new("/Users/tester");
        let hosts = parse_ssh_config(sample, home, "gulei");

        assert_eq!(hosts.len(), 4);

        assert_eq!(
            hosts[0],
            SshHostConfig {
                alias: "198".to_string(),
                hostname: "10.10.0.198".to_string(),
                user: "deploy".to_string(),
                port: 2222,
                identity_file: Some("/Users/tester/.ssh/id_ed25519".to_string()),
                identities_only: true,
            }
        );

        assert_eq!(
            hosts[1],
            SshHostConfig {
                alias: "199".to_string(),
                hostname: "10.10.0.199".to_string(),
                user: "admin".to_string(),
                port: 10000,
                identity_file: Some("/Users/tester/.ssh/id_rsa".to_string()),
                identities_only: true,
            }
        );

        assert_eq!(
            hosts[2],
            SshHostConfig {
                alias: "app-a".to_string(),
                hostname: "10.10.0.200".to_string(),
                user: "fallback-user".to_string(),
                port: 2222,
                identity_file: Some("/Users/tester/.ssh/id_default".to_string()),
                identities_only: false,
            }
        );

        assert_eq!(
            hosts[3],
            SshHostConfig {
                alias: "app-b".to_string(),
                hostname: "10.10.0.200".to_string(),
                user: "fallback-user".to_string(),
                port: 2222,
                identity_file: Some("/Users/tester/.ssh/id_default".to_string()),
                identities_only: false,
            }
        );
    }

    #[test]
    fn applies_default_port_22_and_default_user_without_global_block() {
        let sample = r#"
            Host simple-box
                HostName 192.168.1.50
        "#;

        let hosts = parse_ssh_config(sample, Path::new("/Users/gulei"), "gulei");
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "simple-box");
        assert_eq!(hosts[0].hostname, "192.168.1.50");
        assert_eq!(hosts[0].user, "gulei");
        assert_eq!(hosts[0].port, 22);
        assert_eq!(hosts[0].identity_file, None);
        assert!(!hosts[0].identities_only);
    }

    #[test]
    fn merges_duplicate_host_blocks_with_first_value_winning_and_ignores_match() {
        let sample = r#"
            Host prod
                HostName 10.0.0.1
                Port 2200

            Match host prod
                Port 9999

            Host prod
                Port 3300
                User ops
        "#;

        let hosts = parse_ssh_config(sample, Path::new("/Users/gulei"), "gulei");
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].port, 2200);
        assert_eq!(hosts[0].user, "ops");
    }

    #[test]
    fn serializes_ssh_host_config_as_camel_case() {
        let cfg = SshHostConfig {
            alias: "198".to_string(),
            hostname: "10.0.0.198".to_string(),
            user: "root".to_string(),
            port: 22,
            identity_file: Some("/Users/gulei/.ssh/id_ed25519".to_string()),
            identities_only: true,
        };
        let value = serde_json::to_value(&cfg).expect("序列化 SshHostConfig 失败");
        assert_eq!(value["identityFile"], "/Users/gulei/.ssh/id_ed25519");
        assert_eq!(value["identitiesOnly"], true);
    }
}
