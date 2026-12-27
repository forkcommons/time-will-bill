pub mod activity;
pub mod idle;
pub mod secure_store;
pub mod shortcuts;
pub mod tray;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_notification::NotificationExt;

use crate::idle::{IdleController, IdleEvent, ServerTimerSnapshot};
use crate::secure_store::{KeyringStore, SecretStore};
use crate::shortcuts::ShortcutConfig;
use crate::tray::{
    ID_PAUSE_TIMER, ID_QUIT, ID_RESUME_TIMER, ID_SHOW_TIMER, ID_START_TIMER, ID_STOP_TIMER,
    TrayTimerState,
};

struct AppState {
    store: Box<dyn SecretStore>,
    http: reqwest::Client,
    idle: Mutex<IdleController>,
    tray_state: Mutex<TrayTimerState>,
    data_dir: PathBuf,
}

#[derive(Debug, Deserialize)]
struct ApiProxyRequest {
    method: String,
    url: String,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
struct ApiProxyResponse {
    status: u16,
    body: String,
}

#[derive(Debug, Serialize)]
struct ActivityStatus {
    enabled: bool,
    sample_count: usize,
}

#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
async fn api_request(
    state: State<'_, AppState>,
    req: ApiProxyRequest,
) -> Result<ApiProxyResponse, String> {
    let parsed = reqwest::Url::parse(&req.url).map_err(|_| "Invalid server URL.".to_owned())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Only http:// and https:// URLs are allowed.".to_owned());
    }
    let method = reqwest::Method::from_bytes(req.method.trim().to_ascii_uppercase().as_bytes())
        .map_err(|_| "Invalid HTTP method.".to_owned())?;
    let timeout = Duration::from_millis(req.timeout_ms.unwrap_or(15_000).clamp(1_000, 60_000));
    let mut builder = state
        .http
        .request(method, parsed)
        .timeout(timeout)
        .header("Accept", "application/json")
        .header("x-twb", "1");
    if let Some(tok) = req.token.as_deref().filter(|s| !s.is_empty()) {
        builder = builder.bearer_auth(tok);
    }
    if let Some(body) = req.body {
        builder = builder
            .header("Content-Type", "application/json")
            .body(body);
    }
    let res = builder.send().await.map_err(|e| {
        if e.is_timeout() {
            "TIMEOUT: Request timed out.".to_owned()
        } else {
            format!("NETWORK: {e}")
        }
    })?;
    let status = res.status().as_u16();
    let body = res
        .text()
        .await
        .map_err(|e| format!("NETWORK: failed reading response: {e}"))?;
    Ok(ApiProxyResponse { status, body })
}

#[tauri::command]
fn notify_user(app: AppHandle, title: String, body: String) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn store_get(state: State<'_, AppState>, key: String) -> Result<Option<String>, String> {
    state.store.get(&key)
}

#[tauri::command]
fn store_set(state: State<'_, AppState>, key: String, value: String) -> Result<(), String> {
    state.store.set(&key, &value)
}

#[tauri::command]
fn store_delete(state: State<'_, AppState>, key: String) -> Result<(), String> {
    state.store.delete(&key)
}

#[tauri::command]
fn store_clear(state: State<'_, AppState>) -> Result<(), String> {
    state.store.clear()
}

#[tauri::command]
fn idle_seconds() -> Option<u64> {
    idle::system_idle_seconds()
}

#[tauri::command]
fn idle_evaluate_status(
    state: State<'_, AppState>,
    snapshot: ServerTimerSnapshot,
) -> Result<(IdleEvent, bool), String> {
    let mut ctrl = state.idle.lock().map_err(|_| "lock poisoned".to_owned())?;
    let event = ctrl.evaluate_status(&snapshot);
    let heartbeat = ctrl.should_send_heartbeat(idle::system_idle_seconds());
    Ok((event, heartbeat))
}

#[tauri::command]
fn idle_clear_grace(state: State<'_, AppState>) -> Result<(), String> {
    let mut ctrl = state.idle.lock().map_err(|_| "lock poisoned".to_owned())?;
    ctrl.clear_grace();
    Ok(())
}

#[tauri::command]
fn shortcuts_update(
    app: AppHandle,
    state: State<'_, AppState>,
    config: ShortcutConfig,
) -> Result<ShortcutConfig, String> {
    let normalized = config.normalized();
    let json = serde_json::to_string(&normalized).map_err(|e| e.to_string())?;
    state.store.set("global_shortcuts", &json)?;
    register_shortcuts(&app, &normalized);
    Ok(normalized)
}

#[tauri::command]
fn tray_update(
    app: AppHandle,
    state: State<'_, AppState>,
    timer_state: TrayTimerState,
) -> Result<(), String> {
    {
        let mut guard = state
            .tray_state
            .lock()
            .map_err(|_| "lock poisoned".to_owned())?;
        *guard = timer_state.clone();
    }
    if let Some(tray) = app.tray_by_id("main-tray") {
        let menu = build_tray_menu(&app, &timer_state).map_err(|e| e.to_string())?;
        tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
        tray.set_tooltip(Some(timer_state.tooltip()))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn activity_status(state: State<'_, AppState>) -> Result<ActivityStatus, String> {
    let enabled = state
        .store
        .get("activity_tracker_enabled")?
        .as_deref()
        .is_some_and(|v| v == "true");
    let count = activity::read_samples(&state.data_dir).len();
    Ok(ActivityStatus {
        enabled,
        sample_count: count,
    })
}

#[tauri::command]
fn activity_list(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Vec<activity::ActivitySample> {
    let mut samples = activity::read_samples(&state.data_dir);
    let take = limit.unwrap_or(50).clamp(1, 500);
    if samples.len() > take {
        samples = samples.split_off(samples.len() - take);
    }
    samples
}

#[tauri::command]
fn activity_purge(state: State<'_, AppState>) -> Result<(), String> {
    activity::purge_samples(&state.data_dir)
}

#[tauri::command]
fn window_show(app: AppHandle) {
    focus_main_window(&app);
}

#[tauri::command]
fn window_hide(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

fn focus_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn build_tray_menu(app: &AppHandle, state: &TrayTimerState) -> tauri::Result<Menu<tauri::Wry>> {
    let specs = state.menu_items();
    let menu = Menu::new(app)?;
    for (idx, item) in specs.iter().enumerate() {
        if idx == specs.len() - 1 {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        }
        let mi = MenuItem::with_id(app, item.id, item.label, item.enabled, None::<&str>)?;
        menu.append(&mi)?;
    }
    Ok(menu)
}

fn register_shortcuts(app: &AppHandle, cfg: &ShortcutConfig) {
    let _ = app.global_shortcut().unregister_all();
    let normalized = cfg.normalized();
    let toggle_key = normalized.toggle_timer.clone();
    let show_key = normalized.show_window.clone();
    let _ = app
        .global_shortcut()
        .on_shortcut(toggle_key.as_str(), |app, _sc, ev| {
            if ev.state() == ShortcutState::Pressed {
                let _ = app.emit("shortcut:toggle-timer", ());
            }
        });
    let _ = app
        .global_shortcut()
        .on_shortcut(show_key.as_str(), |app, _sc, ev| {
            if ev.state() == ShortcutState::Pressed {
                focus_main_window(app);
            }
        });
}

fn load_shortcuts(store: &dyn SecretStore) -> ShortcutConfig {
    store
        .get("global_shortcuts")
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<ShortcutConfig>(&raw).ok())
        .map(|cfg| cfg.normalized())
        .unwrap_or_default()
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            focus_main_window(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("twb-desktop"));
            let initial_tray = TrayTimerState::default();
            let store = KeyringStore;
            let shortcuts = load_shortcuts(&store);
            let http = reqwest::Client::builder()
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());
            app.manage(AppState {
                store: Box::new(store),
                http,
                idle: Mutex::new(IdleController::default()),
                tray_state: Mutex::new(initial_tray.clone()),
                data_dir,
            });

            let menu = build_tray_menu(app.handle(), &initial_tray)?;
            let mut builder = TrayIconBuilder::with_id("main-tray")
                .menu(&menu)
                .tooltip(initial_tray.tooltip())
                .on_menu_event(|app, event| match event.id().as_ref() {
                    ID_SHOW_TIMER => focus_main_window(app),
                    ID_START_TIMER => {
                        let _ = app.emit("tray:action", "start-timer");
                    }
                    ID_PAUSE_TIMER => {
                        let _ = app.emit("tray:action", "pause-timer");
                    }
                    ID_RESUME_TIMER => {
                        let _ = app.emit("tray:action", "resume-timer");
                    }
                    ID_STOP_TIMER => {
                        let _ = app.emit("tray:action", "stop-timer");
                    }
                    ID_QUIT => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        focus_main_window(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                builder = builder.icon(icon.clone());
            }
            let _ = builder.build(app)?;

            register_shortcuts(app.handle(), &shortcuts);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let minimize_to_tray = window
                    .app_handle()
                    .state::<AppState>()
                    .store
                    .get("minimize_to_tray")
                    .ok()
                    .flatten()
                    .map(|v| v != "false")
                    .unwrap_or(true);
                if minimize_to_tray {
                    let _ = window.hide();
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            api_request,
            notify_user,
            store_get,
            store_set,
            store_delete,
            store_clear,
            idle_seconds,
            idle_evaluate_status,
            idle_clear_grace,
            shortcuts_update,
            tray_update,
            activity_status,
            activity_list,
            activity_purge,
            window_show,
            window_hide,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Time Will Bill Desktop");
}
