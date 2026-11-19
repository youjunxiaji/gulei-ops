mod monitor;
mod ssh_config;
mod ssh_pool;
mod terminal;
mod workspace_store;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use monitor::{MonitorEvent, MonitorManager};
use ssh_config::SshHostConfig;
use ssh_pool::SshPool;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{Manager, State, WindowEvent};
use terminal::{OpenTerminalOptions, TerminalEvent, TerminalManager};
use workspace_store::{WorkspaceConfig, WorkspaceStore};

// 全局共享的 Tauri 后端状态容器。
pub struct AppState {
    pub workspace_store: WorkspaceStore,
    pub ssh_pool: Arc<SshPool>,
    pub terminal_manager: TerminalManager,
    pub monitor_manager: MonitorManager,
}

#[tauri::command]
fn list_ssh_hosts() -> Result<Vec<SshHostConfig>, String> {
    ssh_config::load_ssh_hosts()
}

#[tauri::command]
fn list_workspaces(state: State<'_, AppState>) -> Result<Vec<WorkspaceConfig>, String> {
    state.workspace_store.list()
}

#[tauri::command]
fn save_workspace(
    state: State<'_, AppState>,
    workspace: WorkspaceConfig,
) -> Result<WorkspaceConfig, String> {
    state.workspace_store.save(workspace)
}

#[tauri::command]
fn delete_workspace(state: State<'_, AppState>, workspace_id: String) -> Result<(), String> {
    state.workspace_store.delete(&workspace_id)
}

#[tauri::command]
fn update_panel_ratios(
    state: State<'_, AppState>,
    workspace_id: String,
    ratios: HashMap<String, f64>,
) -> Result<(), String> {
    state
        .workspace_store
        .update_panel_ratios(&workspace_id, ratios)
}

#[tauri::command]
fn reorder_workspaces(
    state: State<'_, AppState>,
    workspace_ids: Vec<String>,
) -> Result<Vec<WorkspaceConfig>, String> {
    state.workspace_store.reorder(&workspace_ids)
}

#[tauri::command]
fn touch_workspace(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<WorkspaceConfig, String> {
    state.workspace_store.touch(&workspace_id)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn open_terminal(
    state: State<'_, AppState>,
    host_alias: String,
    cols: u32,
    rows: u32,
    startup_dir: Option<String>,
    startup_cmd: Option<String>,
    passphrase: Option<String>,
    on_event: Channel<TerminalEvent>,
) -> Result<String, String> {
    let options = OpenTerminalOptions {
        host_alias,
        cols,
        rows,
        startup_dir: startup_dir.unwrap_or_default(),
        startup_cmd: startup_cmd.unwrap_or_default(),
        passphrase,
    };
    state
        .terminal_manager
        .open(Arc::clone(&state.ssh_pool), options, on_event)
        .await
}

#[tauri::command]
fn write_terminal(
    state: State<'_, AppState>,
    session_id: String,
    data: Option<String>,
    data_base64: Option<String>,
) -> Result<(), String> {
    let bytes = if let Some(text) = data {
        text.into_bytes()
    } else if let Some(encoded) = data_base64 {
        BASE64_STANDARD
            .decode(encoded)
            .map_err(|err| format!("终端输入 Base64 解码失败: {err}"))?
    } else {
        return Ok(());
    };
    state.terminal_manager.write(&session_id, bytes)
}

#[tauri::command]
fn resize_terminal(
    state: State<'_, AppState>,
    session_id: String,
    cols: u32,
    rows: u32,
) -> Result<(), String> {
    state.terminal_manager.resize(&session_id, cols, rows)
}

#[tauri::command]
fn close_terminal(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    state.terminal_manager.close(&session_id)
}

#[tauri::command]
async fn start_monitor(
    state: State<'_, AppState>,
    host_alias: String,
    interval_ms: Option<u64>,
    refresh_interval_ms: Option<u64>,
    passphrase: Option<String>,
    on_event: Channel<MonitorEvent>,
) -> Result<String, String> {
    let effective_interval = interval_ms.or(refresh_interval_ms);
    state
        .monitor_manager
        .start(
            Arc::clone(&state.ssh_pool),
            host_alias,
            effective_interval,
            passphrase,
            on_event,
        )
        .await
}

#[tauri::command]
fn refresh_monitor(state: State<'_, AppState>, monitor_id: String) -> Result<(), String> {
    state.monitor_manager.refresh(&monitor_id)
}

#[tauri::command]
fn set_monitor_paused(
    state: State<'_, AppState>,
    monitor_id: String,
    paused: bool,
) -> Result<(), String> {
    state.monitor_manager.set_paused(&monitor_id, paused)
}

#[tauri::command]
fn stop_monitor(state: State<'_, AppState>, monitor_id: String) -> Result<(), String> {
    state.monitor_manager.stop(&monitor_id)
}

#[tauri::command]
fn clear_host_passphrase(state: State<'_, AppState>, host_alias: String) -> Result<(), String> {
    state.ssh_pool.clear_host_passphrase(&host_alias);
    Ok(())
}

// 启动 Tauri 2 应用，注册状态容器、窗口销毁清理与全部 IPC 命令。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let config_dir = app
                .path()
                .app_config_dir()
                .ok()
                .or_else(|| dirs::config_dir().map(|dir| dir.join("com.gulei.ops")))
                .unwrap_or_else(|| PathBuf::from("."));
            let store_path = config_dir.join("workspaces.json");

            app.manage(AppState {
                workspace_store: WorkspaceStore::new(store_path),
                ssh_pool: Arc::new(SshPool::new()),
                terminal_manager: TerminalManager::new(),
                monitor_manager: MonitorManager::new(),
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(
                event,
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed
            ) {
                let state = window.app_handle().state::<AppState>();
                state.terminal_manager.close_all();
                state.monitor_manager.stop_all();
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_ssh_hosts,
            list_workspaces,
            save_workspace,
            delete_workspace,
            update_panel_ratios,
            reorder_workspaces,
            touch_workspace,
            open_terminal,
            write_terminal,
            resize_terminal,
            close_terminal,
            start_monitor,
            refresh_monitor,
            set_monitor_paused,
            stop_monitor,
            clear_host_passphrase,
        ])
        .run(tauri::generate_context!())
        .expect("启动 gulei-ops 桌面应用失败");
}
