#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use snb_core::anticheat::{
    self, Finding, GuardHistoryEntry, GuardPolicy, GuardPolicyView, GuardReport, QuarantineEntry,
    Severity,
};
use snb_core::automodpack::ensure_automodpack;
use snb_core::backups::{create_backup, list_backups, restore_backup};
use snb_core::catalog::{self, CatalogHit, CatalogVersion};
use snb_core::config::{AutomodpackOverride, RuntimeConfig};
use snb_core::http::Downloader;
use snb_core::diagnostics::create_diagnostics_archive;
use snb_core::distant_horizons::{self, DistantHorizonsSync, SyncProgress};
use snb_core::error::{AppError, UserError};
use snb_core::instance::GamePaths;
use snb_core::installer::{install, InstallMode, InstallReport};
use snb_core::launch::{build_launch_plan, spawn_game};
use snb_core::logging::Logger;
use snb_core::readiness::{check_readiness, ReadinessReport};
use snb_core::remote::{RemoteLoader, RemoteSnapshot};
use snb_core::server::{ping, update_server_entry, ServerStatus};
use snb_core::settings::Settings;
use snb_core::updater::{check as check_update, download_update, write_health_marker, UpdateCheck};
use snb_core::util::{format_compact_utc, now_ms, sha256_file, write_json_atomic};
use tauri::{AppHandle, Emitter, Manager, State};

/// The custom AutoModpack build is compiled into the launcher, so every player
/// gets the exact server-matched JAR without downloading it. A newer JAR can
/// still be published in `launcher.json` (see `AutomodpackOverride`).
const BUNDLED_AUTOMODPACK: &[u8] =
    include_bytes!("../resources/AutoModpack-Custom-1.21.1-neoforge.jar");

struct AppState {
    data_dir: PathBuf,
    runtime: Arc<RuntimeConfig>,
    settings: Arc<Mutex<Settings>>,
    logger: Arc<Logger>,
    remote: Arc<Mutex<RemoteSnapshot>>,
    loader: Arc<RemoteLoader>,
    game_running: Arc<AtomicBool>,
    installing: Arc<AtomicBool>,
    install_cancel: Arc<AtomicBool>,
    dh_syncing: Arc<AtomicBool>,
    update_run_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PathsSummary {
    data_dir: String,
    game_dir: String,
    logs_dir: String,
    backups_dir: String,
    mods_dir: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BootstrapPayload {
    launcher_version: String,
    settings: Settings,
    total_memory_mb: u64,
    runtime: RuntimeConfig,
    remote: RemoteSnapshot,
    readiness: ReadinessReport,
    server_status: ServerStatus,
    game_running: bool,
    paths: PathsSummary,
    update: UpdateCheck,
    update_run_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GuardPayload {
    report: GuardReport,
    policy: GuardPolicyView,
    quarantine: Vec<QuarantineEntry>,
    history: Vec<GuardHistoryEntry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogInstall {
    file_name: String,
    version: String,
    size: u64,
    compatible: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModView {
    file_name: String,
    enabled: bool,
    size: u64,
    managed: bool,
    version: Option<String>,
    name: Option<String>,
    mod_id: Option<String>,
    authors: Option<String>,
    description: Option<String>,
    icon: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ContentView {
    name: String,
    size: u64,
    directory: bool,
}

fn user(error: AppError) -> UserError {
    error.into_user()
}

fn io_error(error: std::io::Error) -> UserError {
    UserError::with_detail("file_error", error.to_string())
}

/// Native dialogs follow the language resolved by the frontend.
fn prefers_french(language: Option<&str>) -> bool {
    language
        .map(|value| value.trim().to_ascii_lowercase().starts_with("fr"))
        .unwrap_or(false)
}

fn settings_path(state: &AppState) -> PathBuf {
    state.data_dir.join("settings.json")
}

fn current_settings(state: &AppState) -> Settings {
    state
        .settings
        .lock()
        .map(|settings| settings.clone())
        .unwrap_or_default()
}

fn save_settings_file(state: &AppState, settings: &Settings) -> Result<(), UserError> {
    write_json_atomic(&settings_path(state), settings).map_err(user)
}

fn game_paths(state: &AppState, settings: &Settings) -> GamePaths {
    GamePaths::new(&settings.effective_game_dir(), &state.runtime)
}

/// Guard rules published by the owner in `config/launcher.json`.
fn guard_rules(state: &AppState) -> Option<snb_core::GuardRemoteRules> {
    state
        .remote
        .lock()
        .ok()
        .map(|remote| remote.launcher.anticheat.clone())
}

fn run_guard(
    paths: &GamePaths,
    remote: Option<&snb_core::GuardRemoteRules>,
    settings: &Settings,
) -> GuardPayload {
    let report = anticheat::scan(paths, remote, &settings.jvm_args, &settings.game_args);
    let _ = anticheat::write_report(paths, &report);
    let policy = GuardPolicy::from_remote(remote);
    GuardPayload {
        report,
        policy: policy.view(),
        quarantine: anticheat::list_quarantine(paths),
        history: anticheat::read_history(paths),
    }
}

fn endpoint(state: &AppState) -> Option<snb_core::ServerEndpoint> {
    state
        .remote
        .lock()
        .ok()
        .and_then(|remote| remote.server.endpoint.clone())
}

#[tauri::command]
fn launcher_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
async fn bootstrap(state: State<'_, AppState>) -> Result<BootstrapPayload, UserError> {
    let settings = current_settings(&state);
    let runtime = state.runtime.clone();
    let paths = GamePaths::new(&settings.effective_game_dir(), &runtime);
    let snapshot = state.loader.load();
    if let Some(endpoint) = &snapshot.server.endpoint {
        if paths.root.is_dir() {
            let _ = update_server_entry(&paths.root, &runtime.server_entry_name, endpoint, &state.logger);
        }
    }
    // Keep the pinned AutoModpack build in sync before readiness is computed:
    // a published JAR is downloaded and verified, otherwise the bundled JAR
    // replaces any older or modified AutoModpack copy.
    if paths.root.is_dir() {
        let published = snapshot.launcher.automodpack.clone();
        let cancel = AtomicBool::new(false);
        match ensure_automodpack(
            &runtime,
            published.as_ref(),
            BUNDLED_AUTOMODPACK,
            &paths,
            &cancel,
            &state.logger,
            &mut |_, _| {},
        ) {
            Ok(status) => state.logger.info(
                "automodpack",
                format!(
                    "AutoModpack {} verified",
                    status.pinned_version
                ),
            ),
            Err(error) => state.logger.warn(
                "automodpack",
                format!("AutoModpack could not be synchronised: {error}"),
            ),
        }
    }
    let server_status = snapshot
        .server
        .endpoint
        .as_ref()
        .map(|endpoint| ping(endpoint, Duration::from_secs(4)))
        .unwrap_or_else(ServerStatus::unknown);
    let readiness = check_readiness(&runtime, &paths, &settings, snapshot.server.endpoint.as_ref());
    let update = check_update(env!("CARGO_PKG_VERSION"), &runtime, &state.logger);
    if let Ok(mut remote) = state.remote.lock() {
        *remote = snapshot.clone();
    }
    Ok(BootstrapPayload {
        launcher_version: env!("CARGO_PKG_VERSION").to_string(),
        settings,
        total_memory_mb: snb_core::util::total_physical_memory_mb().unwrap_or(0),
        runtime: (*runtime).clone(),
        remote: snapshot,
        readiness,
        server_status,
        game_running: state.game_running.load(Ordering::Relaxed),
        paths: PathsSummary {
            data_dir: state.data_dir.to_string_lossy().to_string(),
            game_dir: paths.root.to_string_lossy().to_string(),
            logs_dir: state.logger.logs_dir().to_string_lossy().to_string(),
            backups_dir: paths.backups.to_string_lossy().to_string(),
            mods_dir: paths.mods.to_string_lossy().to_string(),
        },
        update,
        update_run_id: state.update_run_id.clone(),
    })
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, AppState>, mut settings: Settings) -> Result<Settings, UserError> {
    // The machine's real RAM, never this process's working set.
    let total = snb_core::util::total_physical_memory_mb().unwrap_or(0);
    settings.normalize_loaded(total);
    settings.validate(total).map_err(user)?;
    save_settings_file(&state, &settings)?;
    if let Ok(mut current) = state.settings.lock() {
        *current = settings.clone();
    }
    state.logger.info("settings", "Preferences saved");
    let _ = app.emit("settings-changed", &settings);
    Ok(settings)
}

#[tauri::command]
async fn pick_directory(language: Option<String>) -> Option<String> {
    let title = if prefers_french(language.as_deref()) {
        "Choisir le dossier de l'instance Sky & Beyond"
    } else {
        "Choose the Sky & Beyond instance directory"
    };
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title(title)
            .pick_folder()
            .map(|path| path.to_string_lossy().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn pick_java_path(language: Option<String>) -> Option<String> {
    let french = prefers_french(language.as_deref());
    tauri::async_runtime::spawn_blocking(move || {
        let title = match (french, cfg!(windows)) {
            (true, true) => "Choisir java.exe",
            (true, false) => "Choisir l'exécutable Java",
            (false, true) => "Choose java.exe",
            (false, false) => "Choose the Java executable",
        };
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if cfg!(windows) {
            dialog = dialog.add_filter(
                if french { "Exécutable Java" } else { "Java executable" },
                &["exe"],
            );
        }
        dialog
            .pick_file()
            .map(|path| path.to_string_lossy().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
fn refresh_remote(state: State<'_, AppState>) -> Result<RemoteSnapshot, UserError> {
    let snapshot = state.loader.load();
    if let Ok(mut remote) = state.remote.lock() {
        *remote = snapshot.clone();
    }
    Ok(snapshot)
}

#[tauri::command]
async fn install_game(app: AppHandle, state: State<'_, AppState>, repair: bool) -> Result<InstallReport, UserError> {
    if state.game_running.load(Ordering::Relaxed) {
        return Err(UserError::new("game_running"));
    }
    if state
        .installing
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(UserError::new("installation_in_progress"));
    }
    state.install_cancel.store(false, Ordering::Relaxed);
    let settings = current_settings(&state);
    let mut working = settings.clone();
    let runtime = state.runtime.clone();
    let logger = state.logger.clone();
    let paths = game_paths(&state, &settings);
    let cancel = state.install_cancel.clone();
    let endpoint = endpoint(&state);
    let published_automodpack: Option<AutomodpackOverride> = state
        .remote
        .lock()
        .ok()
        .and_then(|remote| remote.launcher.automodpack.clone());
    // The installation always owns the Distant Horizons cache while it runs.
    // If the startup sync is still downloading, wait for it to release the
    // lock so a first installation never finishes without the LOD data.
    let distant_horizons_data = state
        .remote
        .lock()
        .ok()
        .and_then(|remote| remote.server.distant_horizons.clone());
    let dh_syncing = state.dh_syncing.clone();
    let emit_handle = app.clone();
    let installed = tauri::async_runtime::spawn_blocking(move || {
        let mut owns_dh_sync = false;
        while !cancel.load(Ordering::Relaxed) {
            if dh_syncing
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                owns_dh_sync = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let report = install(
            &runtime,
            published_automodpack.as_ref(),
            BUNDLED_AUTOMODPACK,
            &paths,
            &mut working,
            endpoint.as_ref(),
            if owns_dh_sync {
                distant_horizons_data.as_ref()
            } else {
                None
            },
            if repair { InstallMode::Repair } else { InstallMode::Install },
            &cancel,
            &logger,
            &mut |report| {
                let _ = emit_handle.emit("install-progress", report);
            },
        );
        if owns_dh_sync {
            dh_syncing.store(false, Ordering::SeqCst);
        }
        (report, working)
    })
    .await;
    let (result, working) = installed
        .map_err(|error| UserError::with_detail("installation_failed", error.to_string()))?;
    // The install only owns the detected Java path: writing its whole start-up
    // snapshot back would undo preferences changed while it was running.
    let merged = {
        let mut current = current_settings(&state);
        current.java_path = working.java_path.clone();
        current
    };
    if let Ok(mut current) = state.settings.lock() {
        *current = merged.clone();
    }
    let _ = save_settings_file(&state, &merged);
    let _ = app.emit("settings-changed", &merged);
    state.installing.store(false, Ordering::SeqCst);
    let _ = app.emit("install-finished", &result);
    Ok(result)
}

#[tauri::command]
fn cancel_install(state: State<'_, AppState>) {
    state.install_cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn repair_game(app: AppHandle, state: State<'_, AppState>) -> Result<(), UserError> {
    if state.installing.load(Ordering::Relaxed) {
        return Err(UserError::new("installation_in_progress"));
    }
    if state.game_running.load(Ordering::Relaxed) {
        return Err(UserError::new("game_running"));
    }
    let _ = app.emit("open-repair", ());
    Ok(())
}

#[tauri::command]
async fn launch_game(app: AppHandle, state: State<'_, AppState>) -> Result<(), UserError> {
    if state.game_running.load(Ordering::Relaxed) {
        return Err(UserError::new("game_running"));
    }
    if state.installing.load(Ordering::Relaxed) {
        return Err(UserError::new("installation_in_progress"));
    }
    let settings = current_settings(&state);
    let runtime = state.runtime.clone();
    let logger = state.logger.clone();
    let paths = game_paths(&state, &settings);
    let endpoint = endpoint(&state);
    let readiness = check_readiness(&runtime, &paths, &settings, endpoint.as_ref());
    if !readiness.ready {
        return Err(UserError::with_detail(
            "installation_not_ready",
            readiness.issues.join(", "),
        ));
    }
    if let Some(endpoint) = &endpoint {
        update_server_entry(&paths.root, &runtime.server_entry_name, endpoint, &logger).map_err(user)?;
    }
    // Integrity gate: scan the instance, then either block the launch or (in
    // quarantine mode) remove the flagged files and continue if the rescan is
    // clean. Monitor mode only records the report.
    let guard_remote = guard_rules(&state);
    let mut guard_report = {
        let scan_paths = paths.clone();
        let rules = guard_remote.clone();
        let jvm_args = settings.jvm_args.clone();
        let game_args = settings.game_args.clone();
        tauri::async_runtime::spawn_blocking(move || {
            anticheat::scan(&scan_paths, rules.as_ref(), &jvm_args, &game_args)
        })
        .await
        .map_err(|error| UserError::with_detail("guard_failed", error.to_string()))?
    };
    let _ = anticheat::write_report(&paths, &guard_report);
    if guard_report.blocking {
        if guard_report.enforcement == "quarantine" {
            let moved = anticheat::quarantine_findings(&paths, &guard_report);
            if !moved.is_empty() {
                logger.info(
                    "guard",
                    format!("Quarantined {} flagged file(s) before launch", moved.len()),
                );
                guard_report = {
                    let scan_paths = paths.clone();
                    let rules = guard_remote.clone();
                    let jvm_args = settings.jvm_args.clone();
                    let game_args = settings.game_args.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        anticheat::scan(&scan_paths, rules.as_ref(), &jvm_args, &game_args)
                    })
                    .await
                    .map_err(|error| UserError::with_detail("guard_failed", error.to_string()))?
                };
                let _ = anticheat::write_report(&paths, &guard_report);
            }
        }
        if guard_report.blocking {
            let blocked: Vec<String> = guard_report
                .findings
                .iter()
                .filter(|finding| finding.severity >= guard_report.block_severity)
                .map(|finding| finding.target.clone())
                .take(6)
                .collect();
            logger.warn("guard", format!("Launch blocked: {}", blocked.join(", ")));
            return Err(UserError::with_detail("anticheat_blocked", blocked.join(", ")));
        }
        logger.info("guard", "Flagged files were quarantined; launch allowed");
    } else if !guard_report.findings.is_empty() {
        logger.warn(
            "guard",
            format!(
                "{} advisory integrity finding(s)",
                guard_report.findings.len()
            ),
        );
    }
    if settings.backup_is_due(now_ms()) {
        match create_backup(&paths, "auto", false, settings.backup_retention, &logger) {
            Ok(_) => {
                if let Ok(mut current) = state.settings.lock() {
                    current.mark_backup_done(now_ms());
                    let _ = save_settings_file(&state, &current);
                }
            }
            Err(error) => logger.warn("backup", format!("Automatic backup failed: {error}")),
        }
    }
    let java_path = PathBuf::from(settings.java_path.clone());
    let plan = build_launch_plan(&runtime, &paths, &settings, &java_path, env!("CARGO_PKG_VERSION"), &logger)
        .map_err(user)?;
    let child = spawn_game(&plan).map_err(user)?;
    state.game_running.store(true, Ordering::SeqCst);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.minimize();
    }
    let _ = app.emit("game-started", &plan);
    // Keep watching the mods folders while the game runs: a cheat dropped in
    // after the launch scan raises an alert in the launcher and a log entry.
    {
        let watch_paths = paths.clone();
        let watch_rules = guard_remote.clone();
        let watch_running = state.game_running.clone();
        let watch_handle = app.clone();
        let watch_logger = logger.clone();
        std::thread::spawn(move || {
            let mut signature = anticheat::mods_signature(&watch_paths);
            let mut alerted: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            while watch_running.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(8));
                if !watch_running.load(Ordering::Relaxed) {
                    break;
                }
                let next = anticheat::mods_signature(&watch_paths);
                if next == signature {
                    continue;
                }
                signature = next;
                let report = anticheat::scan(&watch_paths, watch_rules.as_ref(), "", "");
                let _ = anticheat::write_report(&watch_paths, &report);
                let fresh: Vec<Finding> = report
                    .findings
                    .iter()
                    .filter(|finding| finding.severity >= Severity::High)
                    .filter(|finding| alerted.insert(format!("{}|{}", finding.code, finding.target)))
                    .cloned()
                    .collect();
                if !fresh.is_empty() {
                    let names: Vec<String> = fresh.iter().map(|finding| finding.target.clone()).collect();
                    watch_logger.warn(
                        "guard",
                        format!("Suspicious change while playing: {}", names.join(", ")),
                    );
                    let _ = watch_handle.emit("anticheat-alert", &fresh);
                }
            }
        });
    }
    let running = state.game_running.clone();
    let handle = app.clone();
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
        running.store(false, Ordering::SeqCst);
        if let Some(window) = handle.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
        let _ = handle.emit("game-exited", ());
    });
    Ok(())
}

#[tauri::command]
fn open_settings_window(app: AppHandle) -> Result<(), UserError> {
    let window = app
        .get_webview_window("settings")
        .ok_or_else(|| UserError::new("settings_window_unavailable"))?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    // The settings window stays warm while hidden, so ask it to reload the
    // current preferences instead of saving a stale start-up snapshot back.
    let _ = app.emit("settings-refresh", ());
    Ok(())
}

#[tauri::command]
fn mark_update_ready(state: State<'_, AppState>) -> Result<(), UserError> {
    if let Some(run_id) = &state.update_run_id {
        write_health_marker(&state.data_dir, run_id, env!("CARGO_PKG_VERSION"))
            .map_err(user)?;
    }
    Ok(())
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), UserError> {
    if state.game_running.load(Ordering::Relaxed) || state.installing.load(Ordering::Relaxed) {
        return Err(UserError::new("activity_in_progress"));
    }
    let runtime = state.runtime.clone();
    let logger = state.logger.clone();
    let data_dir = state.data_dir.clone();
    let check_logger = logger.clone();
    let update = tauri::async_runtime::spawn_blocking(move || {
        check_update(env!("CARGO_PKG_VERSION"), &runtime, &check_logger)
    })
    .await
    .map_err(|error| UserError::with_detail("update_failed", error.to_string()))?;
    if let Some(error) = update.error {
        return Err(UserError::with_detail("update_unavailable", error));
    }
    let decision = update.decision.ok_or_else(|| UserError::new("update_not_required"))?;
    let expected_version = decision.latest_version.clone();
    let public_key = state.runtime.update.public_key.clone();
    let updates_dir = state.data_dir.join("updates");
    let cancel = Arc::new(AtomicBool::new(false));
    let emit_handle = app.clone();
    let logger_for_download = logger.clone();
    let staged = tauri::async_runtime::spawn_blocking(move || {
        download_update(
            &decision,
            &updates_dir,
            &public_key,
            &cancel,
            &logger_for_download,
            &mut |current, total| {
                let _ = emit_handle.emit("update-progress", serde_json::json!({ "current": current, "total": total }));
            },
        )
    })
    .await
    .map_err(|error| UserError::with_detail("update_failed", error.to_string()))?
    .map_err(user)?;
    let exe = std::env::current_exe()
        .map_err(|error| UserError::with_detail("update_failed", error.to_string()))?;
    let app_dir = exe
        .parent()
        .ok_or_else(|| UserError::new("update_failed"))?
        .to_path_buf();
    let helper_name = if cfg!(windows) { "snb-updater.exe" } else { "snb-updater" };
    let helper = std::env::var_os("SNB_UPDATER_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| app_dir.join(helper_name));
    if !helper.is_file() {
        return Err(UserError::with_detail(
            "update_helper_missing",
            helper.to_string_lossy().to_string(),
        ));
    }
    let run_id = format!("{}-{}", now_ms(), std::process::id());
    let log_path = state.logger.logs_dir().join("updater.log");
    let backup_dir = snb_core::updater::backup_root(&data_dir);
    // On Linux the launcher runs from a read-only AppImage mount. The helper
    // needs the real `.AppImage` file path, which the AppImage runtime exports
    // in APPIMAGE, to replace it in place.
    let app_image = if cfg!(target_os = "linux") {
        std::env::var_os("APPIMAGE")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_file())
    } else {
        None
    };
    let mut updater = std::process::Command::new(&helper);
    updater
        .arg("--installer").arg(&staged)
        .arg("--app-exe").arg(&exe)
        .arg("--app-dir").arg(&app_dir)
        .arg("--data-dir").arg(&data_dir)
        .arg("--backup-dir").arg(&backup_dir)
        .arg("--run-id").arg(&run_id)
        .arg("--expected-version").arg(&expected_version)
        .arg("--log").arg(&log_path);
    if let Some(app_image) = &app_image {
        updater.arg("--app-image").arg(app_image);
    }
    updater
        .spawn()
        .map_err(|error| UserError::with_detail("update_helper_failed", error.to_string()))?;
    logger.info("update", "Transactional updater started; closing the current launcher");
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn refresh_server(state: State<'_, AppState>) -> ServerStatus {
    endpoint(&state)
        .map(|endpoint| ping(&endpoint, Duration::from_secs(4)))
        .unwrap_or_else(ServerStatus::unknown)
}

/// Reports whether Mojang's public metadata endpoint answers. The legacy
/// status.mojang.com feed is retired, so the launcher probes the same metadata
/// host it already depends on instead of inventing a status.
#[tauri::command]
async fn mojang_status() -> String {
    tauri::async_runtime::spawn_blocking(|| {
        const URL: &str =
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
        match snb_core::http::Downloader::new() {
            Ok(downloader) if downloader.probe(URL, Duration::from_secs(6)) => {
                "operational".to_string()
            }
            _ => "unavailable".to_string(),
        }
    })
    .await
    .unwrap_or_else(|_| "unknown".to_string())
}

struct ModMetadata {
    name: Option<String>,
    mod_id: Option<String>,
    version: Option<String>,
    authors: Option<String>,
    description: Option<String>,
    icon: Option<String>,
}

fn read_mod_metadata(path: &Path) -> ModMetadata {
    let Ok(file) = fs::File::open(path) else {
        return ModMetadata { name: None, mod_id: None, version: None, authors: None, description: None, icon: None };
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return ModMetadata { name: None, mod_id: None, version: None, authors: None, description: None, icon: None };
    };
    let mut text = None;
    for candidate in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Ok(entry) = archive.by_name(candidate) {
            let mut buffer = String::new();
            if entry.take(2 * 1024 * 1024).read_to_string(&mut buffer).is_ok() {
                text = Some(buffer);
                break;
            }
        }
    }
    let Some(text) = text else {
        return ModMetadata { name: None, mod_id: None, version: None, authors: None, description: None, icon: None };
    };
    let Ok(value) = text.parse::<toml::Value>() else {
        return ModMetadata { name: None, mod_id: None, version: None, authors: None, description: None, icon: None };
    };
    let Some(module) = value.get("mods").and_then(|mods| mods.as_array()).and_then(|mods| mods.first()) else {
        return ModMetadata { name: None, mod_id: None, version: None, authors: None, description: None, icon: None };
    };
    let get = |key: &str| module.get(key).and_then(|value| value.as_str()).map(str::to_string);
    let authors = module.get("authors").and_then(|value| {
        value.as_str().map(str::to_string).or_else(|| {
            value.as_array().map(|values| values.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", "))
        })
    }).filter(|value| !value.is_empty());
    let logo = get("logoFile");
    let icon = logo.and_then(|logo| {
        let mut entry = archive.by_name(&logo).ok()?;
        if entry.size() > 256 * 1024 { return None; }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).ok()?;
        use base64::Engine;
        let mime = if logo.to_ascii_lowercase().ends_with(".jpg") || logo.to_ascii_lowercase().ends_with(".jpeg") { "image/jpeg" } else if logo.to_ascii_lowercase().ends_with(".webp") { "image/webp" } else { "image/png" };
        Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    });
    ModMetadata {
        name: get("displayName"),
        mod_id: get("modId"),
        version: get("version"),
        authors,
        description: get("description").map(|value| value.chars().take(240).collect()),
        icon,
    }
}

fn mod_version(name: &str) -> Option<String> {
    let stem = name.trim_end_matches(".jar");
    stem.rsplit_once('-')
        .map(|(_, version)| version.to_string())
        .filter(|version| version.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
}

fn is_managed_mod(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("automodpack-")
}

fn add_jar(source: &Path, destination: &Path) -> Result<(), UserError> {
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| UserError::new("invalid_file_name"))?;
    if !name.to_ascii_lowercase().ends_with(".jar") {
        return Err(UserError::new("mod_invalid"));
    }
    fs::create_dir_all(destination).map_err(io_error)?;
    let target = destination.join(name);
    if target.exists() {
        return Err(UserError::new("mod_exists").param("name", name));
    }
    let temp = destination.join(format!(".{name}.{}.tmp", now_ms()));
    fs::copy(source, &temp).map_err(io_error)?;
    fs::rename(temp, target).map_err(io_error)?;
    Ok(())
}

/// Scan the instance for known cheat mods, tampered files, X-Ray packs and
/// unsafe launch arguments. Never writes to the instance except the report.
#[tauri::command]
async fn anticheat_scan(state: State<'_, AppState>) -> Result<GuardPayload, UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let remote = guard_rules(&state);
    tauri::async_runtime::spawn_blocking(move || run_guard(&paths, remote.as_ref(), &settings))
        .await
        .map_err(|error| UserError::with_detail("guard_failed", error.to_string()))
}

/// Move every blocking file to the launcher's quarantine, then rescan.
#[tauri::command]
async fn anticheat_quarantine(state: State<'_, AppState>) -> Result<GuardPayload, UserError> {
    if state.game_running.load(Ordering::Relaxed) {
        return Err(UserError::new("game_running"));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let remote = guard_rules(&state);
    let logger = state.logger.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let report = anticheat::scan(&paths, remote.as_ref(), &settings.jvm_args, &settings.game_args);
        let moved = anticheat::quarantine_findings(&paths, &report);
        logger.info(
            "guard",
            format!("Quarantined {} flagged file(s)", moved.len()),
        );
        run_guard(&paths, remote.as_ref(), &settings)
    })
    .await
    .map_err(|error| UserError::with_detail("guard_failed", error.to_string()))
}

#[tauri::command]
async fn anticheat_restore(
    state: State<'_, AppState>,
    id: String,
) -> Result<GuardPayload, UserError> {
    if state.game_running.load(Ordering::Relaxed) {
        return Err(UserError::new("game_running"));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let remote = guard_rules(&state);
    tauri::async_runtime::spawn_blocking(move || {
        anticheat::restore_quarantine(&paths, &id).map_err(user)?;
        Ok::<GuardPayload, UserError>(run_guard(&paths, remote.as_ref(), &settings))
    })
    .await
    .map_err(|error| UserError::with_detail("guard_failed", error.to_string()))?
}

/// Export the current report for server staff. Nothing is uploaded.
#[tauri::command]
async fn anticheat_export(
    state: State<'_, AppState>,
    language: Option<String>,
) -> Result<Option<String>, UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let remote = guard_rules(&state);
    let dialog_title = if prefers_french(language.as_deref()) {
        "Exporter le rapport du bouclier"
    } else {
        "Export guard report"
    };
    tauri::async_runtime::spawn_blocking(move || {
        let report = anticheat::scan(&paths, remote.as_ref(), &settings.jvm_args, &settings.game_args);
        let _ = anticheat::write_report(&paths, &report);
        let default_name = format!(
            "sky-and-beyond-guard-{}.json",
            format_compact_utc(now_ms())
        );
        let Some(output) = rfd::FileDialog::new()
            .set_title(dialog_title)
            .set_file_name(&default_name)
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            return Ok(None);
        };
        let bytes = serde_json::to_vec_pretty(&report)
            .map_err(|error| UserError::with_detail("guard_failed", error.to_string()))?;
        fs::write(&output, bytes).map_err(io_error)?;
        Ok(Some(output.to_string_lossy().to_string()))
    })
    .await
    .map_err(|error| UserError::with_detail("guard_failed", error.to_string()))?
}

/// Download the server's published Distant Horizons LOD data into the
/// multiplayer cache. Runs silently in the background at startup and returns
/// "unconfigured" when the owner has not published an archive yet. Progress is
/// emitted as `dh-progress` events for the main window.
#[tauri::command]
async fn sync_distant_horizons(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DistantHorizonsSync, UserError> {
    if state.game_running.load(Ordering::Relaxed) {
        return Err(UserError::new("game_running"));
    }
    if state.installing.load(Ordering::Relaxed) {
        return Ok(DistantHorizonsSync {
            status: "busy".to_string(),
            version: String::new(),
            folder: String::new(),
            files: 0,
            bytes: 0,
            replaced: 0,
        });
    }
    let Some(config) = state
        .remote
        .lock()
        .ok()
        .and_then(|remote| remote.server.distant_horizons.clone())
    else {
        return Ok(DistantHorizonsSync::unconfigured());
    };
    if state
        .dh_syncing
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(DistantHorizonsSync::busy(
            config.folder.clone(),
            config.version.clone(),
        ));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let logger = state.logger.clone();
    let syncing = state.dh_syncing.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let emit = app.clone();
        let outcome = Downloader::new()
            .and_then(|downloader| {
                let cancel = AtomicBool::new(false);
                distant_horizons::sync(
                    &downloader,
                    &config,
                    false,
                    &paths,
                    &cancel,
                    &logger,
                    &mut |event: SyncProgress| {
                        let _ = emit.emit("dh-progress", event);
                    },
                )
            })
            .map_err(user);
        let _ = app.emit("dh-progress", dh_progress_done());
        syncing.store(false, Ordering::SeqCst);
        outcome
    })
    .await;
    match result {
        Ok(inner) => inner,
        Err(error) => {
            state.dh_syncing.store(false, Ordering::SeqCst);
            Err(UserError::with_detail("catalog_failed", error.to_string()))
        }
    }
}

/// Final `dh-progress` event that clears the progress bar in the UI.
fn dh_progress_done() -> serde_json::Value {
    serde_json::json!({ "stage": "done", "current": 0, "total": 0 })
}

/// Force a fresh download of the server's Distant Horizons LOD data, even when
/// the local marker says it is already current. Used by the Settings button.
/// Progress is emitted as `dh-progress` events for the Settings window.
#[tauri::command]
async fn force_sync_distant_horizons(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DistantHorizonsSync, UserError> {
    if state.game_running.load(Ordering::Relaxed) {
        return Err(UserError::new("game_running"));
    }
    if state.installing.load(Ordering::Relaxed) {
        return Err(UserError::new("installation_in_progress"));
    }
    if state
        .dh_syncing
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(UserError::new("distant_horizons_busy"));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let logger = state.logger.clone();
    let syncing = state.dh_syncing.clone();
    let loader = state.loader.clone();
    let remote = state.remote.clone();
    let configured = state
        .remote
        .lock()
        .ok()
        .and_then(|remote| remote.server.distant_horizons.clone());
    let result = tauri::async_runtime::spawn_blocking(move || {
        let emit = app.clone();
        let configured = configured.or_else(|| {
            let snapshot = loader.load();
            let value = snapshot.server.distant_horizons.clone();
            if let Ok(mut current) = remote.lock() {
                *current = snapshot;
            }
            value
        });
        let outcome = match configured {
            None => Err(AppError::new("distant_horizons_unconfigured")),
            Some(config) => Downloader::new().and_then(|downloader| {
                let cancel = AtomicBool::new(false);
                distant_horizons::sync(
                    &downloader,
                    &config,
                    true,
                    &paths,
                    &cancel,
                    &logger,
                    &mut |event: SyncProgress| {
                        let _ = emit.emit("dh-progress", event);
                    },
                )
            }),
        };
        let _ = app.emit("dh-progress", dh_progress_done());
        syncing.store(false, Ordering::SeqCst);
        outcome.map_err(user)
    })
    .await;
    match result {
        Ok(inner) => inner,
        Err(error) => {
            state.dh_syncing.store(false, Ordering::SeqCst);
            Err(UserError::with_detail("distant_horizons_failed", error.to_string()))
        }
    }
}

/// Search Modrinth for this instance's NeoForge loader. Mods are searched
/// across every Minecraft version; compatibility is reported per result and
/// per version so the player can decide with full information.
#[tauri::command]
async fn search_catalog(
    state: State<'_, AppState>,
    kind: String,
    query: String,
    offset: u32,
) -> Result<Vec<CatalogHit>, UserError> {
    let runtime = state.runtime.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let downloader = Downloader::new().map_err(user)?;
        catalog::search(
            &downloader,
            &kind,
            &query,
            offset.min(5_000),
            &runtime.minecraft.version,
        )
        .map_err(user)
    })
    .await
    .map_err(|error| UserError::with_detail("catalog_failed", error.to_string()))?
}

/// Every published build of a catalogue project, newest first, with the
/// recommended build and the compatibility of each entry.
#[tauri::command]
async fn catalog_versions(
    state: State<'_, AppState>,
    kind: String,
    project_id: String,
) -> Result<Vec<CatalogVersion>, UserError> {
    let runtime = state.runtime.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let downloader = Downloader::new().map_err(user)?;
        catalog::list_versions(
            &downloader,
            &kind,
            &project_id,
            &runtime.minecraft.version,
        )
        .map_err(user)
    })
    .await
    .map_err(|error| UserError::with_detail("catalog_failed", error.to_string()))?
}

/// Install one build of a catalog project into the dedicated instance. A build
/// that does not declare this Minecraft version is refused unless the player
/// explicitly confirmed the compatibility warning.
#[tauri::command]
async fn install_catalog_item(
    state: State<'_, AppState>,
    kind: String,
    project_id: String,
    version_id: Option<String>,
    allow_incompatible: Option<bool>,
) -> Result<CatalogInstall, UserError> {
    if state.installing.load(Ordering::Relaxed) {
        return Err(UserError::new("installation_in_progress"));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let destination = match kind.as_str() {
        "mod" => paths.mods.clone(),
        "shader" => paths.shaderpacks.clone(),
        "resourcepack" => paths.resourcepacks.clone(),
        _ => return Err(UserError::new("catalog_kind_invalid")),
    };
    let runtime = state.runtime.clone();
    let logger = state.logger.clone();
    let managed_dir = paths.managed.clone();
    let game_version = runtime.minecraft.version.clone();
    let installed = tauri::async_runtime::spawn_blocking(move || {
        let downloader = Downloader::new().map_err(user)?;
        let cancel = AtomicBool::new(false);
        let installed = catalog::install(
            &downloader,
            &kind,
            &project_id,
            version_id.as_deref(),
            &destination,
            &game_version,
            allow_incompatible.unwrap_or(false),
            &cancel,
            &mut |_, _| {},
        )
        .map_err(user)?;
        // Remember the exact bytes so later guard scans can detect a swap.
        if let Ok(hash) = sha256_file(&destination.join(&installed.file_name)) {
            let _ = anticheat::record_install(&managed_dir, &installed.file_name, &hash, &project_id);
        }
        Ok::<_, UserError>(installed)
    })
    .await
    .map_err(|error| UserError::with_detail("catalog_failed", error.to_string()))??;
    logger.info(
        "catalog",
        format!("Installed {} ({} bytes)", installed.file_name, installed.size),
    );
    Ok(CatalogInstall {
        file_name: installed.file_name,
        version: installed.version,
        size: installed.size,
        compatible: installed.compatible,
    })
}

#[tauri::command]
fn list_mods(state: State<'_, AppState>) -> Vec<ModView> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let mut mods = Vec::new();
    for (directory, enabled) in [(&paths.mods, true), (&paths.mods_disabled, false)] {
        let Ok(entries) = fs::read_dir(directory) else { continue };
        for entry in entries.flatten().filter(|entry| entry.path().is_file()) {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if !file_name.to_ascii_lowercase().ends_with(".jar") {
                continue;
            }
            let metadata = read_mod_metadata(&entry.path());
            mods.push(ModView {
                version: metadata.version.or_else(|| mod_version(&file_name)),
                managed: is_managed_mod(&file_name),
                enabled,
                size: entry.metadata().map(|m| m.len()).unwrap_or(0),
                name: metadata.name,
                mod_id: metadata.mod_id,
                authors: metadata.authors,
                description: metadata.description,
                icon: metadata.icon,
                file_name,
            });
        }
    }
    mods.sort_by(|a, b| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()));
    mods
}

#[tauri::command]
fn add_mod_paths(state: State<'_, AppState>, paths: Vec<String>) -> Result<usize, UserError> {
    let settings = current_settings(&state);
    let game_paths = game_paths(&state, &settings);
    let mut added = 0;
    for path in paths {
        let source = PathBuf::from(path);
        if source.is_file() && add_jar(&source, &game_paths.mods).is_ok() {
            added += 1;
        }
    }
    Ok(added)
}

fn safe_world_dir(paths: &GamePaths, world: &str) -> Result<PathBuf, UserError> {
    if world.is_empty()
        || world == "."
        || world == ".."
        || Path::new(world).components().count() != 1
    {
        return Err(UserError::new("invalid_world_name"));
    }
    let directory = paths.saves.join(world);
    if !directory.is_dir() {
        return Err(UserError::new("world_missing"));
    }
    Ok(directory)
}

#[tauri::command]
fn list_worlds(state: State<'_, AppState>) -> Vec<String> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let Ok(entries) = fs::read_dir(&paths.saves) else { return Vec::new() };
    let mut worlds: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir() && entry.path().join("level.dat").is_file())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    worlds.sort_by_key(|name| name.to_lowercase());
    worlds
}

#[tauri::command]
fn list_datapacks(state: State<'_, AppState>, world: String) -> Result<Vec<ContentView>, UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let directory = safe_world_dir(&paths, &world)?.join("datapacks");
    let Ok(entries) = fs::read_dir(directory) else { return Ok(Vec::new()) };
    let mut content: Vec<ContentView> = entries
        .flatten()
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') { return None; }
            Some(ContentView {
                name,
                size: if metadata.is_dir() { 0 } else { metadata.len() },
                directory: metadata.is_dir(),
            })
        })
        .collect();
    content.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(content)
}

#[tauri::command]
async fn pick_and_add_datapacks(
    state: State<'_, AppState>,
    world: String,
    language: Option<String>,
) -> Result<usize, UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let directory = safe_world_dir(&paths, &world)?.join("datapacks");
    let french = prefers_french(language.as_deref());
    tauri::async_runtime::spawn_blocking(move || {
        let files = rfd::FileDialog::new()
            .add_filter(if french { "Archive de datapack" } else { "Datapack zip" }, &["zip"])
            .set_title(if french { "Ajouter des datapacks" } else { "Add datapacks" })
            .pick_files()
            .unwrap_or_default();
        fs::create_dir_all(&directory).map_err(io_error)?;
        let mut added = 0;
        for file in files {
            if let Some(name) = file.file_name() {
                let destination = directory.join(name);
                if !destination.exists() && fs::copy(&file, destination).is_ok() {
                    added += 1;
                }
            }
        }
        Ok(added)
    })
    .await
    .unwrap_or_else(|_| Ok(0))
}

#[tauri::command]
fn remove_datapack(
    state: State<'_, AppState>,
    world: String,
    name: String,
) -> Result<(), UserError> {
    if name.is_empty() || Path::new(&name).components().count() != 1 {
        return Err(UserError::new("invalid_file_name"));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let target = safe_world_dir(&paths, &world)?.join("datapacks").join(&name);
    if target.is_dir() {
        fs::remove_dir_all(target).map_err(io_error)?;
    } else if target.is_file() {
        fs::remove_file(target).map_err(io_error)?;
    } else {
        return Err(UserError::new("content_missing"));
    }
    Ok(())
}

#[tauri::command]
fn open_datapacks(state: State<'_, AppState>, world: String) -> Result<(), UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let directory = safe_world_dir(&paths, &world)?.join("datapacks");
    fs::create_dir_all(&directory).map_err(io_error)?;
    opener::open(&directory).map_err(|error| UserError::with_detail("open_failed", error.to_string()))
}

#[tauri::command]
async fn pick_and_add_mods(
    state: State<'_, AppState>,
    language: Option<String>,
) -> Result<usize, UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let french = prefers_french(language.as_deref());
    tauri::async_runtime::spawn_blocking(move || {
        let files = rfd::FileDialog::new()
            .add_filter(if french { "Mod Minecraft" } else { "Minecraft mod" }, &["jar"])
            .set_title(if french { "Ajouter des mods Minecraft" } else { "Add Minecraft mods" })
            .pick_files()
            .unwrap_or_default();
        let mut added = 0;
        for file in files {
            if add_jar(&file, &paths.mods).is_ok() {
                added += 1;
            }
        }
        Ok(added)
    })
    .await
    .unwrap_or_else(|_| Ok(0))
}

#[tauri::command]
fn toggle_mod(state: State<'_, AppState>, file_name: String, enabled: bool) -> Result<(), UserError> {
    if is_managed_mod(&file_name) {
        return Err(UserError::new("automodpack_protected"));
    }
    let name = Path::new(&file_name)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| UserError::new("invalid_file_name"))?;
    if name != file_name || !file_name.to_ascii_lowercase().ends_with(".jar") {
        return Err(UserError::new("invalid_file_name"));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let (source, target_dir) = if enabled {
        (paths.mods_disabled.join(name), paths.mods.clone())
    } else {
        (paths.mods.join(name), paths.mods_disabled.clone())
    };
    if !source.is_file() {
        return Err(UserError::new("mod_missing"));
    }
    fs::create_dir_all(&target_dir).map_err(io_error)?;
    if target_dir.join(name).exists() {
        return Err(UserError::new("mod_exists"));
    }
    fs::rename(&source, target_dir.join(name)).map_err(io_error)?;
    Ok(())
}

#[tauri::command]
fn remove_mod(state: State<'_, AppState>, file_name: String) -> Result<(), UserError> {
    if is_managed_mod(&file_name) {
        return Err(UserError::new("automodpack_protected"));
    }
    if Path::new(&file_name).components().count() != 1 {
        return Err(UserError::new("invalid_file_name"));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let mut removed = false;
    for directory in [&paths.mods, &paths.mods_disabled] {
        let target = directory.join(&file_name);
        if target.is_file() {
            fs::remove_file(target).map_err(io_error)?;
            removed = true;
        }
    }
    if !removed {
        return Err(UserError::new("mod_missing"));
    }
    Ok(())
}

fn content_directory(paths: &GamePaths, kind: &str) -> Option<PathBuf> {
    match kind {
        "shader" => Some(paths.shaderpacks.clone()),
        "resourcepack" => Some(paths.resourcepacks.clone()),
        _ => None,
    }
}

#[tauri::command]
fn list_content(state: State<'_, AppState>, kind: String) -> Vec<ContentView> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let Some(directory) = content_directory(&paths, &kind) else { return Vec::new() };
    let Ok(entries) = fs::read_dir(directory) else { return Vec::new() };
    let mut content: Vec<ContentView> = entries
        .flatten()
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                return None;
            }
            Some(ContentView {
                name,
                size: if metadata.is_dir() {
                    0
                } else {
                    metadata.len()
                },
                directory: metadata.is_dir(),
            })
        })
        .collect();
    content.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    content
}

#[tauri::command]
async fn pick_and_add_content(
    state: State<'_, AppState>,
    kind: String,
    language: Option<String>,
) -> Result<usize, UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let Some(directory) = content_directory(&paths, &kind) else {
        return Err(UserError::new("content_kind_invalid"));
    };
    let french = prefers_french(language.as_deref());
    tauri::async_runtime::spawn_blocking(move || {
        let files = rfd::FileDialog::new()
            .add_filter(if french { "Archive ZIP" } else { "Zip archive" }, &["zip"])
            .set_title(if french { "Ajouter du contenu" } else { "Add content" })
            .pick_files()
            .unwrap_or_default();
        fs::create_dir_all(&directory).map_err(io_error)?;
        let mut added = 0;
        for file in files {
            if let Some(name) = file.file_name() {
                let destination = directory.join(name);
                if !destination.exists() && fs::copy(&file, destination).is_ok() {
                    added += 1;
                }
            }
        }
        Ok(added)
    })
    .await
    .unwrap_or_else(|_| Ok(0))
}

#[tauri::command]
fn remove_content(state: State<'_, AppState>, kind: String, name: String) -> Result<(), UserError> {
    if Path::new(&name).components().count() != 1 {
        return Err(UserError::new("invalid_file_name"));
    }
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let directory = content_directory(&paths, &kind).ok_or_else(|| UserError::new("content_kind_invalid"))?;
    let target = directory.join(&name);
    if target.is_dir() {
        fs::remove_dir_all(target).map_err(io_error)?;
    } else if target.is_file() {
        fs::remove_file(target).map_err(io_error)?;
    } else {
        return Err(UserError::new("content_missing"));
    }
    Ok(())
}

#[tauri::command]
fn open_url(url: String) -> Result<(), UserError> {
    snb_core::util::validate_url(&url, false)
        .map_err(|_| UserError::new("invalid_url"))?;
    opener::open(&url).map_err(|error| UserError::with_detail("open_failed", error.to_string()))
}

#[tauri::command]
fn open_folder(state: State<'_, AppState>, kind: String) -> Result<(), UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let path = match kind.as_str() {
        "game" => paths.root,
        "logs" => state.logger.logs_dir().to_path_buf(),
        "mods" => paths.mods,
        "backups" => paths.backups,
        "shaders" => paths.shaderpacks,
        "resourcepacks" => paths.resourcepacks,
        "saves" => paths.saves,
        _ => return Err(UserError::new("folder_kind_invalid")),
    };
    fs::create_dir_all(&path).map_err(io_error)?;
    opener::open(&path).map_err(|error| UserError::with_detail("open_failed", error.to_string()))?;
    Ok(())
}

#[tauri::command]
fn get_backups(state: State<'_, AppState>) -> Vec<snb_core::backups::BackupEntry> {
    let settings = current_settings(&state);
    list_backups(&game_paths(&state, &settings))
}

#[tauri::command]
fn make_backup(state: State<'_, AppState>) -> Result<snb_core::backups::BackupEntry, UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let entry = create_backup(
        &paths,
        "manual",
        state.game_running.load(Ordering::Relaxed),
        settings.backup_retention,
        &state.logger,
    )
    .map_err(user)?;
    if let Ok(mut current) = state.settings.lock() {
        current.mark_backup_done(now_ms());
        let _ = save_settings_file(&state, &current);
    }
    Ok(entry)
}

#[tauri::command]
fn restore_worlds(
    state: State<'_, AppState>,
    file_name: String,
    confirmed: bool,
) -> Result<(), UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    restore_backup(
        &paths,
        &file_name,
        confirmed,
        state.game_running.load(Ordering::Relaxed),
        &state.logger,
    )
    .map(|_| ())
    .map_err(user)
}

#[tauri::command]
async fn export_diagnostics(
    state: State<'_, AppState>,
    language: Option<String>,
) -> Result<snb_core::diagnostics::DiagnosticsInfo, UserError> {
    let settings = current_settings(&state);
    let paths = game_paths(&state, &settings);
    let runtime = state.runtime.clone();
    let logger = state.logger.clone();
    let french = prefers_french(language.as_deref());
    let default_name = format!("sky-and-beyond-diagnostics-{}.zip", format_compact_utc(now_ms()));
    tauri::async_runtime::spawn_blocking(move || {
        let output = rfd::FileDialog::new()
            .set_title(if french { "Exporter le diagnostic" } else { "Export diagnostics" })
            .set_file_name(&default_name)
            .add_filter(if french { "Archive ZIP" } else { "Zip archive" }, &["zip"])
            .save_file()
            .ok_or_else(|| UserError::new("export_cancelled"))?;
        create_diagnostics_archive(
            &runtime,
            &paths,
            &settings,
            env!("CARGO_PKG_VERSION"),
            &output,
            &logger,
        )
        .map_err(user)
    })
    .await
    .map_err(|error| UserError::with_detail("export_failed", error.to_string()))?
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| Box::new(error) as Box<dyn std::error::Error>)?;
            fs::create_dir_all(&data_dir)?;
            let runtime = Arc::new(RuntimeConfig::from_json(
                include_str!("../resources/launcher-config.json"),
                cfg!(debug_assertions),
            )?);
            let update_run_id = std::env::args().find_map(|argument| {
                argument
                    .strip_prefix("--snb-update-run=")
                    .map(str::to_string)
            });
            let logger = Logger::new(data_dir.join("logs"))?;
            let settings_file = data_dir.join("settings.json");
            let mut settings = snb_core::util::read_json::<Settings>(&settings_file).unwrap_or_default();
            let stored = settings.clone();
            let total = snb_core::util::total_physical_memory_mb().unwrap_or(0);
            settings.normalize_loaded(total);
            // Write a normalised file straight away, so an old 1 GiB allocation
            // is corrected on disk before the player ever opens Settings.
            if stored != settings || !settings_file.exists() {
                write_json_atomic(&settings_file, &settings)?;
            }
            let loader = RemoteLoader::new(
                &runtime.remote_base_url,
                data_dir.join("remote-cache"),
                cfg!(debug_assertions),
                logger.clone(),
            )?;
            let remote = loader.load();
            app.manage(AppState {
                data_dir,
                runtime,
                settings: Arc::new(Mutex::new(settings)),
                logger,
                remote: Arc::new(Mutex::new(remote)),
                loader: Arc::new(loader),
                game_running: Arc::new(AtomicBool::new(false)),
                installing: Arc::new(AtomicBool::new(false)),
                install_cancel: Arc::new(AtomicBool::new(false)),
                dh_syncing: Arc::new(AtomicBool::new(false)),
                update_run_id,
            });
            // The windows are declared with `create: false` in tauri.conf.json and
            // are built here, so a webview can only load once the state above is
            // registered. Creating them earlier let the frontend call `bootstrap`
            // before `manage()` had run, which rejected the first command of the
            // session with "state not managed for field state" and forced a retry.
            for window_config in app.config().app.windows.clone() {
                tauri::WebviewWindowBuilder::from_config(app.handle(), &window_config)?.build()?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "settings" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
                return;
            }
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .invoke_handler(tauri::generate_handler![
            launcher_version,
            bootstrap,
            save_settings,
            pick_directory,
            pick_java_path,
            refresh_remote,
            install_game,
            cancel_install,
            repair_game,
            launch_game,
            open_settings_window,
            mark_update_ready,
            install_update,
            refresh_server,
            mojang_status,
            anticheat_scan,
            anticheat_quarantine,
            anticheat_restore,
            anticheat_export,
            search_catalog,
            catalog_versions,
            install_catalog_item,
            sync_distant_horizons,
            force_sync_distant_horizons,
            list_mods,
            add_mod_paths,
            pick_and_add_mods,
            toggle_mod,
            remove_mod,
            list_content,
            pick_and_add_content,
            remove_content,
            list_worlds,
            list_datapacks,
            pick_and_add_datapacks,
            remove_datapack,
            open_datapacks,
            open_folder,
            open_url,
            get_backups,
            make_backup,
            restore_worlds,
            export_diagnostics
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Sky & Beyond launcher");
}
