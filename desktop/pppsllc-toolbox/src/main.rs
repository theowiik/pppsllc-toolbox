//! PPPSLLC Toolbox: installs, updates and starts the PPPSLLC apps from the toolbox's GitHub releases.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod library;

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

use library::{Library, TOOLS, find_tool};

/// Lets one install run at a time, so two never share the staging folder.
static INSTALLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolState {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    namesake: &'static str,
    current: Option<String>,
    installed: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallProgress {
    tool_id: String,
    version: String,
    percent: u64,
}

fn text(error: impl ToString) -> String {
    error.to_string()
}

fn library(app: &AppHandle) -> Result<Library, String> {
    Ok(Library {
        data_dir: app.path().app_data_dir().map_err(text)?,
        api_origin: "https://api.github.com".into(),
    })
}

#[tauri::command]
fn list_tools(app: AppHandle) -> Result<Vec<ToolState>, String> {
    let library = library(&app)?;
    Ok(TOOLS
        .iter()
        .map(|tool| ToolState {
            id: tool.id,
            name: tool.name,
            description: tool.description,
            namesake: tool.namesake,
            current: library.current(tool),
            installed: library.installed_versions(tool),
        })
        .collect())
}

#[tauri::command]
async fn available_versions(app: AppHandle, tool_id: String) -> Result<Vec<String>, String> {
    library(&app)?
        .available_versions(find_tool(&tool_id)?)
        .await
}

#[tauri::command]
async fn install(app: AppHandle, tool_id: String, version: String) -> Result<(), String> {
    let tool = find_tool(&tool_id)?;
    let library = library(&app)?;
    let _one_at_a_time = INSTALLING.lock().await;

    let shown_percent = AtomicU64::new(u64::MAX);
    library
        .install(tool, &version, |downloaded, size| {
            let percent = downloaded * 100 / size.max(1);
            if shown_percent.swap(percent, Ordering::Relaxed) != percent {
                let progress = InstallProgress {
                    tool_id: tool_id.clone(),
                    version: version.clone(),
                    percent,
                };
                let _ = app.emit("install-progress", progress);
            }
        })
        .await
}

#[tauri::command]
fn remove(app: AppHandle, tool_id: String, version: String) -> Result<(), String> {
    let _one_at_a_time = INSTALLING
        .try_lock()
        .map_err(|_| "An installation is in progress.")?;
    library(&app)?.remove(find_tool(&tool_id)?, &version)
}

/// Starts the tool as a process of its own, then closes the toolbox.
#[tauri::command]
fn start(app: AppHandle, tool_id: String, version: String) -> Result<(), String> {
    let tool = find_tool(&tool_id)?;
    let library = library(&app)?;
    let executable = library.executable(tool, &version)?;
    Command::new(executable)
        .current_dir(library.version_dir(tool, &version)?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(text)?;
    let _ = library.set_current(tool, &version);
    app.exit(0);
    Ok(())
}

/// The updater reads `latest.json` from the latest release, which the PPPSLLC Toolbox workflow publishes.
async fn toolbox_update(
    app: &AppHandle,
    timeout: Duration,
) -> Result<Option<tauri_plugin_updater::Update>, String> {
    app.updater_builder()
        .timeout(timeout)
        .build()
        .map_err(text)?
        .check()
        .await
        .map_err(text)
}

#[tauri::command]
async fn check_toolbox_update(app: AppHandle) -> Result<Option<String>, String> {
    let update = toolbox_update(&app, Duration::from_secs(20)).await?;
    Ok(update.map(|update| update.version))
}

#[tauri::command]
async fn install_toolbox_update(app: AppHandle) -> Result<(), String> {
    let update = toolbox_update(&app, Duration::from_secs(600))
        .await?
        .ok_or("PPPSLLC Toolbox is already up to date.")?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(text)?;
    app.restart();
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            library(app.handle())?.clear_staging();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            check_toolbox_update,
            install_toolbox_update,
            list_tools,
            available_versions,
            install,
            remove,
            start
        ])
        .run(tauri::generate_context!())
        .expect("PPPSLLC Toolbox failed to start");
}
