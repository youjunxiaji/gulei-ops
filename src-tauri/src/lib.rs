mod docker_detail;
mod monitor;
mod ssh_config;
mod ssh_pool;
mod terminal;
mod workspace_store;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use docker_detail::DockerContainerDetail;
use monitor::{MonitorEvent, MonitorManager};
use serde::{Deserialize, Serialize};
use ssh_config::SshHostConfig;
use ssh_pool::SshPool;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::menu::{
    AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu, HELP_SUBMENU_ID, WINDOW_SUBMENU_ID,
};
use tauri::{AppHandle, Manager, RunEvent, Runtime, State, WindowEvent};
use terminal::{OpenTerminalOptions, TerminalEvent, TerminalManager};
use workspace_store::{WorkspaceConfig, WorkspaceStore};

const MENU_CLOSE_WINDOW_ID: &str = "close-window";
const MENU_QUIT_APP_ID: &str = "quit-app";

// 关闭应用或窗口的请求来源类型，与前端 CloseRequestKind 枚举保持一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloseRequestKind {
    Window,
    Quit,
}

// 后端向前端推送的关闭二次确认事件载荷。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseRequestEvent {
    pub kind: CloseRequestKind,
}

// 全局共享的 Tauri 后端状态容器。
pub struct AppState {
    pub workspace_store: WorkspaceStore,
    pub ssh_pool: Arc<SshPool>,
    pub terminal_manager: TerminalManager,
    pub monitor_manager: MonitorManager,
    pub close_guard_channel: Mutex<Option<Channel<CloseRequestEvent>>>,
    pub allow_close: AtomicBool,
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
fn move_workspace_to_group(
    state: State<'_, AppState>,
    workspace_id: String,
    group: String,
    workspace_ids: Vec<String>,
) -> Result<Vec<WorkspaceConfig>, String> {
    state
        .workspace_store
        .move_to_group(&workspace_id, &group, &workspace_ids)
}

#[tauri::command]
fn rename_workspace_group(
    state: State<'_, AppState>,
    old_group: String,
    new_group: String,
) -> Result<Vec<WorkspaceConfig>, String> {
    state.workspace_store.rename_group(&old_group, &new_group)
}

#[tauri::command]
fn assign_workspace_group(
    state: State<'_, AppState>,
    group: String,
    workspace_ids: Vec<String>,
) -> Result<Vec<WorkspaceConfig>, String> {
    state.workspace_store.assign_group(&group, &workspace_ids)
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
async fn inspect_docker_container(
    state: State<'_, AppState>,
    host_alias: String,
    container_id: String,
    passphrase: Option<String>,
) -> Result<DockerContainerDetail, String> {
    docker_detail::inspect_docker_container(
        &state.ssh_pool,
        &host_alias,
        &container_id,
        passphrase.as_deref(),
    )
    .await
}

#[tauri::command]
fn clear_host_passphrase(state: State<'_, AppState>, host_alias: String) -> Result<(), String> {
    state.ssh_pool.clear_host_passphrase(&host_alias);
    Ok(())
}

#[tauri::command]
fn register_close_guard(
    state: State<'_, AppState>,
    on_event: Channel<CloseRequestEvent>,
) -> Result<(), String> {
    state.allow_close.store(false, Ordering::SeqCst);
    let mut guard = state
        .close_guard_channel
        .lock()
        .map_err(|_| "关闭守卫状态锁异常".to_string())?;
    *guard = Some(on_event);
    Ok(())
}

#[tauri::command]
fn confirm_close_app(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    kind: CloseRequestKind,
) -> Result<(), String> {
    state.allow_close.store(true, Ordering::SeqCst);
    state.terminal_manager.close_all();
    state.monitor_manager.stop_all();

    match kind {
        CloseRequestKind::Quit => {
            app_handle.exit(0);
        }
        CloseRequestKind::Window => {
            if let Some(window) = app_handle.get_webview_window("main") {
                let _ = window.close();
            } else {
                app_handle.exit(0);
            }
        }
    }
    Ok(())
}

// 尝试将关闭窗口或退出应用请求转交给前端弹窗确认，返回 true 表示已拦截并等待用户确认。
fn dispatch_close_request(app_handle: &AppHandle, kind: CloseRequestKind) -> bool {
    let state = app_handle.state::<AppState>();
    if state.allow_close.load(Ordering::SeqCst) {
        return false;
    }

    let channel_opt = match state.close_guard_channel.lock() {
        Ok(guard) => guard.clone(),
        Err(_) => return false,
    };

    if let Some(channel) = channel_opt {
        if channel.send(CloseRequestEvent { kind }).is_ok() {
            if let Some(window) = app_handle.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            return true;
        }
    }
    false
}

// 构建应用原生菜单：保留系统编辑与窗口项，关闭窗口绑定 Cmd+Shift+W、退出绑定 Cmd+Q 并统一走前端二次确认，把 Cmd+W 留给前端关闭标签。
fn build_app_menu<R: Runtime>(app_handle: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let pkg_info = app_handle.package_info();
    let config = app_handle.config();
    let about_metadata = AboutMetadata {
        name: Some(pkg_info.name.clone()),
        version: Some(pkg_info.version.to_string()),
        copyright: config.bundle.copyright.clone(),
        authors: config
            .bundle
            .publisher
            .clone()
            .map(|publisher| vec![publisher]),
        ..Default::default()
    };

    let close_window_item = MenuItem::with_id(
        app_handle,
        MENU_CLOSE_WINDOW_ID,
        "Close Window",
        true,
        Some("CmdOrCtrl+Shift+W"),
    )?;

    let quit_app_item = MenuItem::with_id(
        app_handle,
        MENU_QUIT_APP_ID,
        format!("Quit {}", pkg_info.name),
        true,
        Some("CmdOrCtrl+Q"),
    )?;

    let window_menu = Submenu::with_id_and_items(
        app_handle,
        WINDOW_SUBMENU_ID,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app_handle, None)?,
            &PredefinedMenuItem::maximize(app_handle, None)?,
        ],
    )?;

    let help_menu = Submenu::with_id_and_items(
        app_handle,
        HELP_SUBMENU_ID,
        "Help",
        true,
        &[
            #[cfg(not(target_os = "macos"))]
            &PredefinedMenuItem::about(app_handle, None, Some(about_metadata.clone()))?,
        ],
    )?;

    let edit_menu = Submenu::with_items(
        app_handle,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app_handle, None)?,
            &PredefinedMenuItem::redo(app_handle, None)?,
            &PredefinedMenuItem::separator(app_handle)?,
            &PredefinedMenuItem::cut(app_handle, None)?,
            &PredefinedMenuItem::copy(app_handle, None)?,
            &PredefinedMenuItem::paste(app_handle, None)?,
            &PredefinedMenuItem::select_all(app_handle, None)?,
        ],
    )?;

    let file_menu = Submenu::with_items(
        app_handle,
        "File",
        true,
        &[
            &close_window_item,
            #[cfg(not(target_os = "macos"))]
            &quit_app_item,
        ],
    )?;

    #[cfg(target_os = "macos")]
    let app_menu = Submenu::with_items(
        app_handle,
        pkg_info.name.clone(),
        true,
        &[
            &PredefinedMenuItem::about(app_handle, None, Some(about_metadata))?,
            &PredefinedMenuItem::separator(app_handle)?,
            &PredefinedMenuItem::services(app_handle, None)?,
            &PredefinedMenuItem::separator(app_handle)?,
            &PredefinedMenuItem::hide(app_handle, None)?,
            &PredefinedMenuItem::hide_others(app_handle, None)?,
            &PredefinedMenuItem::separator(app_handle)?,
            &quit_app_item,
        ],
    )?;

    #[cfg(target_os = "macos")]
    let view_menu = Submenu::with_items(
        app_handle,
        "View",
        true,
        &[&PredefinedMenuItem::fullscreen(app_handle, None)?],
    )?;

    Menu::with_items(
        app_handle,
        &[
            #[cfg(target_os = "macos")]
            &app_menu,
            &file_menu,
            &edit_menu,
            #[cfg(target_os = "macos")]
            &view_menu,
            &window_menu,
            &help_menu,
        ],
    )
}

// 启动 Tauri 2 应用，注册状态容器、原生菜单、窗口销毁清理与全部 IPC 命令。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .menu(build_app_menu)
        .on_menu_event(|app_handle, event| {
            if event.id() == MENU_CLOSE_WINDOW_ID {
                if let Some(window) = app_handle.get_webview_window("main") {
                    let _ = window.close();
                }
            } else if event.id() == MENU_QUIT_APP_ID
                && !dispatch_close_request(app_handle, CloseRequestKind::Quit)
            {
                let state = app_handle.state::<AppState>();
                state.allow_close.store(true, Ordering::SeqCst);
                state.terminal_manager.close_all();
                state.monitor_manager.stop_all();
                app_handle.exit(0);
            }
        })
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
                close_guard_channel: Mutex::new(None),
                allow_close: AtomicBool::new(false),
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                if dispatch_close_request(window.app_handle(), CloseRequestKind::Window) {
                    api.prevent_close();
                } else {
                    let state = window.app_handle().state::<AppState>();
                    state.terminal_manager.close_all();
                    state.monitor_manager.stop_all();
                }
            }
            WindowEvent::Destroyed => {
                let state = window.app_handle().state::<AppState>();
                state.terminal_manager.close_all();
                state.monitor_manager.stop_all();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            list_ssh_hosts,
            list_workspaces,
            save_workspace,
            delete_workspace,
            update_panel_ratios,
            reorder_workspaces,
            move_workspace_to_group,
            rename_workspace_group,
            assign_workspace_group,
            touch_workspace,
            open_terminal,
            write_terminal,
            resize_terminal,
            close_terminal,
            start_monitor,
            refresh_monitor,
            set_monitor_paused,
            stop_monitor,
            inspect_docker_container,
            clear_host_passphrase,
            register_close_guard,
            confirm_close_app,
        ])
        .build(tauri::generate_context!())
        .expect("构建 gulei-ops 桌面应用失败")
        .run(|app_handle, event| {
            if let RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() && dispatch_close_request(app_handle, CloseRequestKind::Quit) {
                    api.prevent_exit();
                } else {
                    let state = app_handle.state::<AppState>();
                    state.terminal_manager.close_all();
                    state.monitor_manager.stop_all();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_close_request_event_matching_typescript_contract() {
        let win_val = serde_json::to_value(CloseRequestEvent {
            kind: CloseRequestKind::Window,
        })
        .expect("序列化 Window 关闭请求失败");
        assert_eq!(win_val["kind"], "window");

        let quit_val = serde_json::to_value(CloseRequestEvent {
            kind: CloseRequestKind::Quit,
        })
        .expect("序列化 Quit 关闭请求失败");
        assert_eq!(quit_val["kind"], "quit");
    }
}
