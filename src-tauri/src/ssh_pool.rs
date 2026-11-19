use crate::ssh_config::{self, SshHostConfig};
use russh::client;
use russh::keys::agent::client::AgentClient;
use russh::keys::{
    load_public_key, load_secret_key, Error as KeysError, HashAlg, PrivateKeyWithHashAlg,
    PublicKeyOrCertificate,
};
use russh::Disconnect;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use thiserror::Error;
use tokio::sync::Mutex as AsyncMutex;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
const KEEPALIVE_MAX: usize = 3;

// 与前端 src/types/ops.ts 中 ErrorCode 枚举一致的错误码常量。
pub const CODE_PASSPHRASE_REQUIRED: &str = "PASSPHRASE_REQUIRED";
pub const CODE_AUTH_FAILED: &str = "AUTH_FAILED";
pub const CODE_CONNECT_FAILED: &str = "CONNECT_FAILED";
pub const CODE_HOST_NOT_FOUND: &str = "HOST_NOT_FOUND";
pub const CODE_CHANNEL_ERROR: &str = "CHANNEL_ERROR";

// 带结构化错误码的 SSH 应用错误类型。
#[derive(Debug, Clone, Error)]
#[error("{code}: {message}")]
pub struct SshAppError {
    pub code: &'static str,
    pub message: String,
}

impl SshAppError {
    pub fn host_not_found(message: impl Into<String>) -> Self {
        Self {
            code: CODE_HOST_NOT_FOUND,
            message: message.into(),
        }
    }

    pub fn passphrase_required(message: impl Into<String>) -> Self {
        Self {
            code: CODE_PASSPHRASE_REQUIRED,
            message: message.into(),
        }
    }

    pub fn auth_failed(message: impl Into<String>) -> Self {
        Self {
            code: CODE_AUTH_FAILED,
            message: message.into(),
        }
    }

    pub fn connect_failed(message: impl Into<String>) -> Self {
        Self {
            code: CODE_CONNECT_FAILED,
            message: message.into(),
        }
    }

    pub fn channel_error(message: impl Into<String>) -> Self {
        Self {
            code: CODE_CHANNEL_ERROR,
            message: message.into(),
        }
    }
}

// russh 客户端回调处理器。
pub struct SshClientHandler;

impl client::Handler for SshClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

// 从连接池借出的复用 SSH 会话句柄。
#[derive(Clone)]
pub struct PooledSession {
    pub host_alias: String,
    pub handle_id: u64,
    pub handle: Arc<client::Handle<SshClientHandler>>,
    pub reused: bool,
}

struct PoolEntry {
    handle_id: u64,
    handle: Arc<client::Handle<SshClientHandler>>,
    ref_count: usize,
}

// 按 host_alias 复用的 SSH 连接池，负责并发握手去重、引用计数和私钥密码内存缓存。
pub struct SshPool {
    sessions: Mutex<HashMap<String, PoolEntry>>,
    connect_locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    passphrases: Mutex<HashMap<String, String>>,
    next_handle_id: AtomicU64,
}

impl Default for SshPool {
    fn default() -> Self {
        Self::new()
    }
}

impl SshPool {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            connect_locks: Mutex::new(HashMap::new()),
            passphrases: Mutex::new(HashMap::new()),
            next_handle_id: AtomicU64::new(1),
        }
    }

    // 获取或建立指定主机的复用 SSH 连接，同一主机的并发请求串行共享单次握手。
    pub async fn acquire(
        &self,
        host_alias: &str,
        passphrase: Option<&str>,
    ) -> Result<PooledSession, SshAppError> {
        let host_lock = self.host_connect_lock(host_alias);
        let _connect_guard = host_lock.lock().await;

        if let Some(existing) = self.try_reuse_existing(host_alias) {
            return Ok(existing);
        }

        let host = ssh_config::find_ssh_host(host_alias)
            .map_err(|err| SshAppError::connect_failed(format!("加载 SSH 配置失败: {err}")))?
            .ok_or_else(|| {
                SshAppError::host_not_found(format!("在 ~/.ssh/config 中未找到主机: {host_alias}"))
            })?;

        let explicit_passphrase = passphrase.filter(|value| !value.is_empty());
        let effective_passphrase = explicit_passphrase
            .map(|value| value.to_string())
            .or_else(|| self.get_cached_passphrase(host_alias));

        let handle = self
            .connect_and_authenticate(&host, effective_passphrase.as_deref())
            .await?;

        if let Some(pass) = explicit_passphrase {
            self.cache_passphrase(host_alias, pass);
        }

        let handle_id = self.next_handle_id.fetch_add(1, Ordering::Relaxed);
        let shared = Arc::new(handle);
        if let Ok(mut guard) = self.sessions.lock() {
            guard.insert(
                host_alias.to_string(),
                PoolEntry {
                    handle_id,
                    handle: Arc::clone(&shared),
                    ref_count: 1,
                },
            );
        }

        Ok(PooledSession {
            host_alias: host_alias.to_string(),
            handle_id,
            handle: shared,
            reused: false,
        })
    }

    // 释放一次连接引用，计数归零时断开底层 SSH 连接并移出连接池。
    pub async fn release(&self, host_alias: &str, handle_id: u64) {
        let to_disconnect = {
            let Ok(mut guard) = self.sessions.lock() else {
                return;
            };
            let should_remove = match guard.get_mut(host_alias) {
                Some(entry) if entry.handle_id == handle_id => {
                    entry.ref_count = entry.ref_count.saturating_sub(1);
                    entry.ref_count == 0
                }
                _ => false,
            };
            if should_remove {
                guard.remove(host_alias).map(|entry| entry.handle)
            } else {
                None
            }
        };

        if let Some(handle) = to_disconnect {
            let _ = handle
                .disconnect(Disconnect::ByApplication, "session released", "en")
                .await;
        }
    }

    // 在连接异常断开时立即淘汰已损坏的句柄，避免后续会话复用失效连接。
    pub async fn invalidate(&self, host_alias: &str, handle_id: u64) {
        let evicted = {
            let Ok(mut guard) = self.sessions.lock() else {
                return;
            };
            match guard.get(host_alias) {
                Some(entry) if entry.handle_id == handle_id => {
                    guard.remove(host_alias).map(|entry| entry.handle)
                }
                _ => None,
            }
        };

        if let Some(handle) = evicted {
            tokio::spawn(async move {
                let _ = handle
                    .disconnect(Disconnect::ConnectionLost, "connection invalidated", "en")
                    .await;
            });
        }
    }

    // 清除指定主机在内存中的私钥密码缓存。
    pub fn clear_host_passphrase(&self, host_alias: &str) {
        if let Ok(mut guard) = self.passphrases.lock() {
            guard.remove(host_alias);
        }
    }

    fn host_connect_lock(&self, host_alias: &str) -> Arc<AsyncMutex<()>> {
        let mut guard = self
            .connect_locks
            .lock()
            .expect("SSH 连接锁映射异常");
        guard
            .entry(host_alias.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    fn try_reuse_existing(&self, host_alias: &str) -> Option<PooledSession> {
        let mut guard = self.sessions.lock().ok()?;
        let is_dead = guard
            .get(host_alias)
            .map(|entry| entry.handle.is_closed())
            .unwrap_or(false);
        if is_dead {
            guard.remove(host_alias);
            return None;
        }

        let entry = guard.get_mut(host_alias)?;
        entry.ref_count += 1;
        Some(PooledSession {
            host_alias: host_alias.to_string(),
            handle_id: entry.handle_id,
            handle: Arc::clone(&entry.handle),
            reused: true,
        })
    }

    fn get_cached_passphrase(&self, host_alias: &str) -> Option<String> {
        self.passphrases
            .lock()
            .ok()
            .and_then(|guard| guard.get(host_alias).cloned())
    }

    fn cache_passphrase(&self, host_alias: &str, passphrase: &str) {
        if let Ok(mut guard) = self.passphrases.lock() {
            guard.insert(host_alias.to_string(), passphrase.to_string());
        }
    }

    async fn connect_and_authenticate(
        &self,
        host: &SshHostConfig,
        passphrase: Option<&str>,
    ) -> Result<client::Handle<SshClientHandler>, SshAppError> {
        let config = Arc::new(client::Config {
            keepalive_interval: Some(KEEPALIVE_INTERVAL),
            keepalive_max: KEEPALIVE_MAX,
            inactivity_timeout: None,
            nodelay: true,
            ..Default::default()
        });

        let target = (host.hostname.as_str(), host.port);
        let mut session = tokio::time::timeout(
            CONNECT_TIMEOUT,
            client::connect(config, target, SshClientHandler),
        )
        .await
        .map_err(|_| {
            SshAppError::connect_failed(format!(
                "连接 {}:{} 超时（{} 秒）",
                host.hostname,
                host.port,
                CONNECT_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|err| {
            SshAppError::connect_failed(format!(
                "无法连接 {}:{}（{}）",
                host.hostname, host.port, err
            ))
        })?;

        let rsa_hash = session
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten();

        let key_candidates = resolve_key_candidates(host);
        let mut needs_passphrase = false;
        let mut last_error_detail: Option<String> = None;

        for key_path in &key_candidates {
            if !key_path.exists() {
                last_error_detail = Some(format!("私钥文件不存在: {}", key_path.display()));
                continue;
            }

            match load_secret_key(key_path, passphrase) {
                Ok(private_key) => {
                    let hash_alg = select_rsa_hash(private_key.algorithm().is_rsa(), rsa_hash);
                    let key_with_hash = PrivateKeyWithHashAlg::new(Arc::new(private_key), hash_alg);
                    match session
                        .authenticate_publickey(&host.user, key_with_hash)
                        .await
                    {
                        Ok(result) if result.success() => return Ok(session),
                        Ok(_) => {
                            last_error_detail = Some(format!(
                                "服务器拒绝私钥认证: {}",
                                key_path.display()
                            ));
                        }
                        Err(err) => {
                            last_error_detail = Some(format!("公钥认证交互失败: {err}"));
                        }
                    }
                }
                Err(err) if is_passphrase_error(&err, key_path, passphrase.is_some()) => {
                    if passphrase.is_some() {
                        // 密码解密失败时清空旧缓存并提示重新输入。
                        self.clear_host_passphrase(&host.alias);
                        let _ = session
                            .disconnect(Disconnect::AuthCancelledByUser, "wrong passphrase", "en")
                            .await;
                        return Err(SshAppError::passphrase_required(format!(
                            "主机 {} 的私钥密码不正确，请重新输入",
                            host.alias
                        )));
                    }

                    // 优先尝试通过 ssh-agent 使用对应公钥认证，避免重复询问密码。
                    if try_authenticate_matching_agent_key(
                        &mut session,
                        &host.user,
                        key_path,
                        rsa_hash,
                    )
                    .await
                    {
                        return Ok(session);
                    }

                    needs_passphrase = true;
                    last_error_detail = Some(format!("私钥已加密: {}", key_path.display()));
                }
                Err(err) => {
                    last_error_detail =
                        Some(format!("读取私钥 {} 失败: {err}", key_path.display()));
                }
            }
        }

        // 未启用 IdentitiesOnly 或未显式指定 IdentityFile 时回退尝试 ssh-agent。
        if (!host.identities_only || host.identity_file.is_none())
            && try_authenticate_any_agent_key(&mut session, &host.user, rsa_hash).await
        {
            return Ok(session);
        }

        let _ = session
            .disconnect(Disconnect::NoMoreAuthMethodsAvailable, "auth failed", "en")
            .await;

        if needs_passphrase {
            return Err(SshAppError::passphrase_required(format!(
                "主机 {} 的私钥需要输入密码",
                host.alias
            )));
        }

        let detail = last_error_detail.unwrap_or_else(|| "未找到可用的 SSH 认证密钥".to_string());
        Err(SshAppError::auth_failed(format!(
            "主机 {}（{}@{}:{}）认证失败: {detail}",
            host.alias, host.user, host.hostname, host.port
        )))
    }
}

fn select_rsa_hash(is_rsa: bool, negotiated: Option<HashAlg>) -> Option<HashAlg> {
    if is_rsa {
        negotiated
    } else {
        None
    }
}

// 解析待尝试的私钥路径列表，优先使用 Host 配置中的 IdentityFile。
fn resolve_key_candidates(host: &SshHostConfig) -> Vec<PathBuf> {
    if let Some(path) = &host.identity_file {
        return vec![PathBuf::from(path)];
    }

    let Some(home_dir) = dirs::home_dir() else {
        return Vec::new();
    };
    let ssh_dir = home_dir.join(".ssh");
    ["id_ed25519", "id_rsa", "id_ecdsa"]
        .into_iter()
        .map(|name| ssh_dir.join(name))
        .filter(|path| path.exists())
        .collect()
}

// 判断私钥文件本身是否属于受密码保护的加密格式（兼容 OpenSSH、PKCS#5 与 PKCS#8）。
fn is_key_file_encrypted(key_path: &Path) -> bool {
    if matches!(load_secret_key(key_path, None), Err(KeysError::KeyIsEncrypted)) {
        return true;
    }
    let Ok(content) = std::fs::read_to_string(key_path) else {
        return false;
    };
    content.lines().take(6).any(|line| {
        let trimmed = line.trim();
        trimmed == "-----BEGIN ENCRYPTED PRIVATE KEY-----"
            || trimmed.contains("Proc-Type: 4,ENCRYPTED")
    })
}

// 判断密钥加载错误是否由私钥加密或提供的密码错误导致。
fn is_passphrase_error(err: &KeysError, key_path: &Path, had_passphrase: bool) -> bool {
    if matches!(
        err,
        KeysError::KeyIsEncrypted | KeysError::KeyIsCorrupt | KeysError::Unpad(_)
    ) {
        return true;
    }

    if is_key_file_encrypted(key_path) {
        return true;
    }

    if had_passphrase {
        let msg = err.to_string().to_ascii_lowercase();
        return msg.contains("encrypt")
            || msg.contains("decrypt")
            || msg.contains("passphrase")
            || msg.contains("crypto")
            || msg.contains("padding");
    }

    false
}

// 尝试在 ssh-agent 中匹配对应 .pub 文件的公钥完成签名认证。
async fn try_authenticate_matching_agent_key(
    session: &mut client::Handle<SshClientHandler>,
    user: &str,
    private_key_path: &Path,
    rsa_hash: Option<HashAlg>,
) -> bool {
    let pub_path = PathBuf::from(format!("{}.pub", private_key_path.display()));
    let Ok(expected_pub) = load_public_key(&pub_path) else {
        return false;
    };

    let Ok(mut agent) = AgentClient::connect_env().await else {
        return false;
    };
    let Ok(identities) = agent.request_identities().await else {
        return false;
    };

    for identity in identities {
        let candidate_pub = identity.public_key().into_owned();
        if candidate_pub.key_data() != expected_pub.key_data() {
            continue;
        }
        let hash_alg = select_rsa_hash(candidate_pub.algorithm().is_rsa(), rsa_hash);
        if let Ok(result) = session
            .authenticate_publickey_with(user, candidate_pub, hash_alg, &mut agent)
            .await
        {
            if result.success() {
                return true;
            }
        }
    }
    false
}

// 依次使用 ssh-agent 中已加载的公钥进行认证。
async fn try_authenticate_any_agent_key(
    session: &mut client::Handle<SshClientHandler>,
    user: &str,
    rsa_hash: Option<HashAlg>,
) -> bool {
    let Ok(mut agent) = AgentClient::connect_env().await else {
        return false;
    };
    let Ok(identities) = agent.request_identities().await else {
        return false;
    };

    for identity in identities {
        let candidate_pub = identity.public_key().into_owned();
        let hash_alg = select_rsa_hash(candidate_pub.algorithm().is_rsa(), rsa_hash);
        if let Ok(result) = session
            .authenticate_publickey_with(user, candidate_pub, hash_alg, &mut agent)
            .await
        {
            if result.success() {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passphrase_cache_stores_and_clears_per_host() {
        let pool = SshPool::new();
        assert_eq!(pool.get_cached_passphrase("198"), None);

        pool.cache_passphrase("198", "secret-123");
        pool.cache_passphrase("199", "secret-456");
        assert_eq!(
            pool.get_cached_passphrase("198").as_deref(),
            Some("secret-123")
        );

        pool.clear_host_passphrase("198");
        assert_eq!(pool.get_cached_passphrase("198"), None);
        assert_eq!(
            pool.get_cached_passphrase("199").as_deref(),
            Some("secret-456")
        );
    }

    #[test]
    fn error_display_includes_structured_code_prefix() {
        let err = SshAppError::passphrase_required("需要密码");
        assert_eq!(err.code, CODE_PASSPHRASE_REQUIRED);
        assert_eq!(err.to_string(), "PASSPHRASE_REQUIRED: 需要密码");

        let not_found = SshAppError::host_not_found("未找到");
        assert_eq!(not_found.code, CODE_HOST_NOT_FOUND);
        assert_eq!(not_found.to_string(), "HOST_NOT_FOUND: 未找到");
    }

    #[test]
    fn identifies_encrypted_key_errors_for_missing_and_wrong_passphrase() {
        let missing = Path::new("/nonexistent/key");
        assert!(is_passphrase_error(&KeysError::KeyIsEncrypted, missing, false));
        assert!(is_passphrase_error(&KeysError::KeyIsCorrupt, missing, true));
        assert!(!is_passphrase_error(&KeysError::CouldNotReadKey, missing, false));

        // 真实生成一份密码保护的 PKCS#8 PEM 私钥，验证缺密码、错密码和正确密码的行为。
        let temp_dir = std::env::temp_dir().join(format!(
            "gulei-ops-key-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let key_path = temp_dir.join("id_ed25519_enc");

        let seed = [7u8; 32];
        let keypair = russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&seed);
        let private_key = russh::keys::PrivateKey::new(
            russh::keys::ssh_key::private::KeypairData::Ed25519(keypair),
            "test-comment",
        )
        .unwrap();

        let mut pem_buf = Vec::new();
        russh::keys::encode_pkcs8_pem_encrypted(&private_key, b"correct-pass", 64, &mut pem_buf)
            .unwrap();
        std::fs::write(&key_path, &pem_buf).unwrap();

        let err_without_pass = load_secret_key(&key_path, None).unwrap_err();
        assert!(is_passphrase_error(&err_without_pass, &key_path, false));

        let err_wrong_pass = load_secret_key(&key_path, Some("wrong-pass")).unwrap_err();
        assert!(is_passphrase_error(&err_wrong_pass, &key_path, true));

        let loaded = load_secret_key(&key_path, Some("correct-pass")).unwrap();
        assert_eq!(loaded.public_key().key_data(), private_key.public_key().key_data());

        // 验证普通损坏文本不会被误判为加密密钥。
        let broken_path = temp_dir.join("broken_key");
        std::fs::write(&broken_path, "not a valid key").unwrap();
        let err_broken = load_secret_key(&broken_path, None).unwrap_err();
        assert!(!is_passphrase_error(&err_broken, &broken_path, false));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn selects_rsa_hash_only_for_rsa_keys() {
        assert_eq!(select_rsa_hash(true, Some(HashAlg::Sha512)), Some(HashAlg::Sha512));
        assert_eq!(select_rsa_hash(false, Some(HashAlg::Sha512)), None);
        assert_eq!(select_rsa_hash(true, None), None);
    }
}
