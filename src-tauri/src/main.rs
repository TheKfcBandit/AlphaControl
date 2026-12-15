// No console window behind the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod store;
mod worker;

use std::path::PathBuf;
use std::time::Duration;

use alphacontrol_core::CameraEntry;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use store::{Preset, Settings, Store};
use worker::{Command, SetResult, Snapshot, Worker};

type CommandResult<T> = Result<T, String>;

/// Name of the event that carries each new snapshot to the window.
const SNAPSHOT_EVENT: &str = "camera";

#[tauri::command]
fn get_snapshot(worker: State<'_, Worker>) -> Snapshot {
    worker.snapshot()
}

#[tauri::command(async)]
fn list_cameras() -> Vec<CameraEntry> {
    alphacontrol_core::list()
}

#[tauri::command]
async fn connect(worker: State<'_, Worker>, id: Option<String>) -> CommandResult<()> {
    worker.call(|reply| Command::Connect(id, reply)).await
}

#[tauri::command]
async fn disconnect(worker: State<'_, Worker>) -> CommandResult<()> {
    worker.call(Command::Disconnect).await
}

#[tauri::command]
async fn set_property(
    worker: State<'_, Worker>,
    code: u16,
    value: i64,
) -> CommandResult<SetResult> {
    worker
        .call(|reply| Command::Set { code, value, reply })
        .await
}

#[tauri::command]
async fn nudge_property(
    worker: State<'_, Worker>,
    code: u16,
    notches: i8,
) -> CommandResult<SetResult> {
    worker
        .call(|reply| Command::Nudge {
            code,
            notches,
            reply,
        })
        .await
}

#[tauri::command]
async fn press_button(worker: State<'_, Worker>, key: String, down: bool) -> CommandResult<()> {
    worker
        .call(|reply| Command::Button { key, down, reply })
        .await
}

#[tauri::command]
async fn toggle_movie(worker: State<'_, Worker>) -> CommandResult<bool> {
    worker.call(Command::ToggleMovie).await
}

#[tauri::command]
async fn focus_nudge(worker: State<'_, Worker>, amount: i8) -> CommandResult<()> {
    worker
        .call(|reply| Command::FocusNudge { amount, reply })
        .await
}

fn capture_dir(app: &AppHandle, settings: &Settings) -> PathBuf {
    if !settings.capture_dir.trim().is_empty() {
        return PathBuf::from(settings.capture_dir.trim());
    }
    app.path()
        .picture_dir()
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("AlphaControl")
}

#[tauri::command]
async fn capture_still(
    app: AppHandle,
    worker: State<'_, Worker>,
    store: State<'_, Store>,
) -> CommandResult<Vec<String>> {
    let dir = capture_dir(&app, &store.settings());
    worker.call(|reply| Command::Capture { dir, reply }).await
}

#[tauri::command]
fn list_presets(store: State<'_, Store>) -> Vec<Preset> {
    store.presets()
}

#[tauri::command]
async fn save_preset(
    worker: State<'_, Worker>,
    store: State<'_, Store>,
    name: String,
) -> CommandResult<Vec<Preset>> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Give the preset a name.".into());
    }
    let preset = worker
        .call(|reply| Command::CapturePreset { name, reply })
        .await?;
    if preset.values.is_empty() {
        return Err("The camera has no changeable settings to save right now.".into());
    }
    store.save_preset(preset)
}

#[tauri::command]
async fn apply_preset(
    worker: State<'_, Worker>,
    store: State<'_, Store>,
    name: String,
) -> CommandResult<Vec<String>> {
    let preset = store
        .presets()
        .into_iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("There is no preset called \"{name}\"."))?;
    worker
        .call(|reply| Command::ApplyPreset { preset, reply })
        .await
}

#[tauri::command]
fn delete_preset(store: State<'_, Store>, name: String) -> CommandResult<Vec<Preset>> {
    store.delete_preset(&name)
}

#[tauri::command]
fn get_settings(app: AppHandle, store: State<'_, Store>) -> SettingsView {
    let settings = store.settings();
    SettingsView {
        effective_capture_dir: capture_dir(&app, &settings).display().to_string(),
        settings,
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsView {
    #[serde(flatten)]
    settings: Settings,
    /// Where stills really go, with the default filled in.
    effective_capture_dir: String,
}

fn apply_settings(window: &WebviewWindow, worker: &Worker, settings: &Settings) {
    let _ = window.set_always_on_top(settings.always_on_top);
    worker.send(Command::Configure {
        auto_connect: settings.auto_connect,
        poll: Duration::from_millis(settings.poll_ms),
    });
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    window: WebviewWindow,
    worker: State<'_, Worker>,
    store: State<'_, Store>,
    settings: Settings,
) -> CommandResult<SettingsView> {
    let settings = settings.sanitized();
    store.save_settings(&settings)?;
    apply_settings(&window, &worker, &settings);
    Ok(get_settings(app, store))
}

fn main() {
    if let Ok(level) = std::env::var("ALPHACONTROL_LOG") {
        alphacontrol_core::log_to_stderr(level.parse().unwrap_or(log::LevelFilter::Debug));
    }

    tauri::Builder::default()
        .setup(|app| {
            let store = Store::new(app.path().app_config_dir()?);
            let settings = store.settings();
            let handle = app.handle().clone();
            // `ALPHACONTROL_DEMO=1` starts on the simulated camera.
            let demo = std::env::var_os("ALPHACONTROL_DEMO").is_some();
            let worker = Worker::start(
                settings.auto_connect && !demo,
                Duration::from_millis(settings.poll_ms),
                move |snapshot| {
                    let _ = handle.emit(SNAPSHOT_EVENT, snapshot);
                },
            );
            if demo {
                let (reply, _) = tokio::sync::oneshot::channel();
                worker.send(Command::Connect(
                    Some(alphacontrol_core::DEMO_ID.into()),
                    reply,
                ));
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_always_on_top(settings.always_on_top);
            }
            app.manage(store);
            app.manage(worker);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            list_cameras,
            connect,
            disconnect,
            set_property,
            nudge_property,
            press_button,
            toggle_movie,
            focus_nudge,
            capture_still,
            list_presets,
            save_preset,
            apply_preset,
            delete_preset,
            get_settings,
            update_settings,
        ])
        .run(tauri::generate_context!())
        .expect("AlphaControl failed to start");
}
