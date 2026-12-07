pub mod calibration;
pub mod display;
pub mod error;
pub mod gaming;
pub mod system_settings;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use crate::calibration::hdr_pattern::render_hdr_png_data_url;
use crate::calibration::mhc2_builder::build_mhc2_icm_profile;
use crate::calibration::panel_db::{PanelDatabase, PanelPreset};
use crate::calibration::solver::{solve_calibration, CalibrationParameters, SolverReport};
use crate::calibration::state_store::{
    default_state_file_path, is_lumasync_profile, AppPersistentState, DisplayBackupState,
    GameProfile, SavedPreset,
};
use crate::calibration::wcs_installer::{
    export_icm_to_path, install_and_activate_hdr_profile, query_wcs_display_state,
    restore_original_hdr_profile, sanitize_profile_filename, set_windows_hdr_state,
    WcsDisplayColorState,
};
use crate::display::ddc_controller::{
    read_ddc_state, read_vcp_brightness, set_vcp_feature, DdcState, VCP_BRIGHTNESS, VCP_CONTRAST,
};
use crate::display::display_watcher::start_display_watcher;
use crate::display::dxgi_probe::{probe_dxgi_displays, DxgiDisplayInfo};
use crate::display::edid_parser::{read_edid_for_monitor, EdidInfo};
use crate::display::hdr_test_window::{
    close_hdr_test_window, open_or_update_hdr_test_window, HdrTestWindowParams,
};
use crate::error::{AppError, AppResult};
use crate::gaming::process_watcher::{
    list_running_processes as enumerate_running_processes, start_process_watcher,
    RunningProcessInfo,
};
use crate::system_settings::{
    is_autostart_enabled, open_external_url as open_url_win, set_autostart_enabled,
    SystemSettingsView,
};

const EMBEDDED_COMMUNITY_PRESETS: &str = include_str!("../../community/presets.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorDiagnostic {
    pub dxgi: DxgiDisplayInfo,
    pub edid: Option<EdidInfo>,
    pub ddc: DdcState,
    pub wcs: WcsDisplayColorState,
    pub solver: SolverReport,
    pub backup: Option<DisplayBackupState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationStepEvent {
    pub step: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationResult {
    pub display_id: String,
    pub profile_name: String,
    pub installed_path: String,
    pub icm_size_bytes: usize,
    pub parameters: CalibrationParameters,
    pub backup: DisplayBackupState,
    pub wcs: WcsDisplayColorState,
    pub ddc: DdcState,
    pub osd_brightness_note: Option<String>,
}

pub struct AppState {
    pub panel_db: PanelDatabase,
    pub persistent: Arc<Mutex<AppPersistentState>>,
    pub state_file: PathBuf,
    pub community_cache_file: PathBuf,
}

impl AppState {
    fn new(resource_panels_path: Option<PathBuf>, app_data_dir: Option<PathBuf>) -> Self {
        let panel_db = PanelDatabase::load(resource_panels_path.as_deref())
            .expect("Falha ao carregar panels.json");

        let state_file = default_state_file_path(app_data_dir);
        let community_cache_file = state_file
            .parent()
            .map(|p| p.join("community_presets_cache.json"))
            .unwrap_or_else(|| std::env::temp_dir().join("lumasync_community_cache.json"));
        let loaded = AppPersistentState::load_from_path(&state_file);

        Self {
            panel_db,
            persistent: Arc::new(Mutex::new(loaded)),
            state_file,
            community_cache_file,
        }
    }
}

fn build_diagnostic(dxgi: DxgiDisplayInfo, state: &AppState) -> MonitorDiagnostic {
    let edid = read_edid_for_monitor(
        dxgi.monitor_device_path.as_deref(),
        Some(&dxgi.friendly_name),
    )
    .ok();

    let ddc = read_ddc_state(dxgi.hmonitor, dxgi.hdr_enabled);
    let wcs = query_wcs_display_state(
        &dxgi.device_name,
        dxgi.monitor_device_path.as_deref(),
        dxgi.adapter_luid_low,
        dxgi.adapter_luid_high,
        dxgi.target_id,
    )
    .unwrap_or_else(|_| WcsDisplayColorState {
        active_hdr_profile: None,
        associated_profiles: Vec::new(),
        scope: "CurrentUser".to_string(),
    });
    let solver = solve_calibration(&dxgi, edid.as_ref(), &state.panel_db);
    let backup = state
        .persistent
        .lock()
        .ok()
        .and_then(|store| store.get(&dxgi.id).cloned());

    MonitorDiagnostic {
        dxgi,
        edid,
        ddc,
        wcs,
        solver,
        backup,
    }
}

fn find_display_by_id(display_id: &str) -> AppResult<DxgiDisplayInfo> {
    let displays = probe_dxgi_displays()?;
    displays
        .into_iter()
        .find(|d| d.id == display_id)
        .ok_or_else(|| AppError::DisplayNotFound(display_id.to_string()))
}

fn emit_step(app: &AppHandle, step: &str, status: &str, detail: impl Into<String>) {
    let _ = app.emit(
        "calibration-step",
        CalibrationStepEvent {
            step: step.to_string(),
            status: status.to_string(),
            detail: detail.into(),
        },
    );
}

fn reapply_calibration_for_display(
    dxgi: &DxgiDisplayInfo,
    persistent: &Arc<Mutex<AppPersistentState>>,
    state_file: &Path,
    panel_db: &PanelDatabase,
) -> AppResult<String> {
    let backup = persistent
        .lock()
        .ok()
        .and_then(|s| s.get(&dxgi.id).cloned());

    // 1. Se já temos perfil instalado e o arquivo .icm existe no spool, reaplica diretamente
    if let Some(ref b) = backup {
        if let (Some(name), Some(path)) = (
            b.installed_profile_name
                .as_deref()
                .filter(|n| is_lumasync_profile(n)),
            b.installed_profile_path.as_deref(),
        ) {
            if let Ok(bytes) = std::fs::read(Path::new(path)) {
                let _ = install_and_activate_hdr_profile(
                    &dxgi.device_name,
                    dxgi.monitor_device_path.as_deref(),
                    dxgi.adapter_luid_low,
                    dxgi.adapter_luid_high,
                    dxgi.target_id,
                    name,
                    &bytes,
                )?;
                return Ok(name.to_string());
            }
        }
    }

    // 2. Caso contrário, reconstrói a partir dos últimos parâmetros aplicados (ou solver automático)
    let edid = read_edid_for_monitor(
        dxgi.monitor_device_path.as_deref(),
        Some(&dxgi.friendly_name),
    )
    .ok();
    let report = solve_calibration(dxgi, edid.as_ref(), panel_db);
    let params = backup
        .and_then(|b| b.last_applied_params)
        .unwrap_or(report.recommended);

    let slug = edid
        .as_ref()
        .map(|e| e.edid_id.as_str())
        .unwrap_or("HDRMonitor");
    let display_label = edid
        .as_ref()
        .and_then(|e| e.monitor_name.as_deref())
        .unwrap_or(&dxgi.friendly_name);
    let desc = format!(
        "LumaSync HDR - {} ({:.0} nits, +{:.0}% sat)",
        display_label, params.max_nits, params.saturation_boost
    );
    let icm_bytes = build_mhc2_icm_profile(&desc, &dxgi.primaries, &params)?;
    let file_name = sanitize_profile_filename(&format!(
        "LumaSync_{}_{:.0}nits.icm",
        slug, params.max_nits
    ));
    let outcome = install_and_activate_hdr_profile(
        &dxgi.device_name,
        dxgi.monitor_device_path.as_deref(),
        dxgi.adapter_luid_low,
        dxgi.adapter_luid_high,
        dxgi.target_id,
        &file_name,
        &icm_bytes,
    )?;

    if let Ok(mut store) = persistent.lock() {
        store.record_calibration(
            &dxgi.id,
            outcome.observed_previous_hdr_profile,
            None,
            outcome.installed_profile_name.clone(),
            outcome.installed_profile_path,
            Some(params),
        );
        let _ = store.save_to_path(state_file);
    }

    Ok(outcome.installed_profile_name)
}

#[tauri::command]
fn detect_displays(state: State<'_, AppState>) -> AppResult<Vec<MonitorDiagnostic>> {
    let displays = probe_dxgi_displays()?;
    Ok(displays
        .into_iter()
        .map(|d| build_diagnostic(d, &state))
        .collect())
}

#[tauri::command]
fn list_panel_presets(state: State<'_, AppState>) -> Vec<PanelPreset> {
    state.panel_db.panels.clone()
}

#[tauri::command]
fn run_auto_calibration(
    app: AppHandle,
    state: State<'_, AppState>,
    display_id: String,
    custom_params: Option<CalibrationParameters>,
) -> AppResult<CalibrationResult> {
    emit_step(
        &app,
        "detect",
        "running",
        "DXGI 1.6 + EDID CTA-861...",
    );
    let dxgi = find_display_by_id(&display_id)?;
    let edid = read_edid_for_monitor(
        dxgi.monitor_device_path.as_deref(),
        Some(&dxgi.friendly_name),
    )
    .ok();

    let observed_osd_brightness = read_vcp_brightness(dxgi.hmonitor, dxgi.hdr_enabled).ok();

    emit_step(
        &app,
        "detect",
        "done",
        format!(
            "{} ({}x{} @ {:.0}Hz, {}-bit)",
            edid.as_ref()
                .and_then(|e| e.monitor_name.as_deref())
                .unwrap_or(&dxgi.friendly_name),
            dxgi.width,
            dxgi.height,
            dxgi.refresh_rate_hz,
            dxgi.bits_per_color
        ),
    );

    emit_step(&app, "solve", "running", "ST.2086 + DCI-P3...");
    let report = solve_calibration(&dxgi, edid.as_ref(), &state.panel_db);
    let params = custom_params.unwrap_or(report.recommended.clone());
    emit_step(
        &app,
        "solve",
        "done",
        format!(
            "{:.4}–{:.0} nits (FF {:.0}) · +{:.0}% sat ({:.0}% DCI-P3)",
            params.min_nits,
            params.max_nits,
            params.max_full_frame_nits,
            params.saturation_boost,
            report.dci_p3_coverage
        ),
    );

    emit_step(&app, "build", "running", "ICC v4 + chad + MHC2...");
    let model_slug = edid
        .as_ref()
        .map(|e| e.edid_id.as_str())
        .unwrap_or("HDRMonitor");
    let display_label = edid
        .as_ref()
        .and_then(|e| e.monitor_name.as_deref())
        .unwrap_or(&dxgi.friendly_name);
    let profile_desc = format!(
        "LumaSync HDR - {} ({:.0} nits, +{:.0}% sat)",
        display_label, params.max_nits, params.saturation_boost
    );
    let icm_bytes = build_mhc2_icm_profile(&profile_desc, &dxgi.primaries, &params)?;
    let icm_size_bytes = icm_bytes.len();
    emit_step(
        &app,
        "build",
        "done",
        format!(
            "ICC v4 MHC2 ({:.1} KB, 13 tags, 1024-pt LUT)",
            icm_size_bytes as f64 / 1024.0
        ),
    );

    emit_step(&app, "install", "running", "WCS CURRENT_USER...");
    let ddc = read_ddc_state(dxgi.hmonitor, dxgi.hdr_enabled);

    let file_name = sanitize_profile_filename(&format!(
        "LumaSync_{}_{:.0}nits.icm",
        model_slug, params.max_nits
    ));
    let outcome = install_and_activate_hdr_profile(
        &dxgi.device_name,
        dxgi.monitor_device_path.as_deref(),
        dxgi.adapter_luid_low,
        dxgi.adapter_luid_high,
        dxgi.target_id,
        &file_name,
        &icm_bytes,
    )?;

    let backup = {
        let mut store = state
            .persistent
            .lock()
            .map_err(|_| AppError::Wcs("Falha de lock no estado persistente".to_string()))?;
        let rec = store.record_calibration(
            &dxgi.id,
            outcome.observed_previous_hdr_profile,
            observed_osd_brightness,
            outcome.installed_profile_name.clone(),
            outcome.installed_profile_path.clone(),
            Some(params.clone()),
        );
        let _ = store.save_to_path(&state.state_file);
        rec
    };

    let wcs = query_wcs_display_state(
        &dxgi.device_name,
        dxgi.monitor_device_path.as_deref(),
        dxgi.adapter_luid_low,
        dxgi.adapter_luid_high,
        dxgi.target_id,
    )?;

    emit_step(&app, "install", "done", outcome.installed_profile_name.clone());

    Ok(CalibrationResult {
        display_id: dxgi.id,
        profile_name: outcome.installed_profile_name,
        installed_path: outcome.installed_profile_path,
        icm_size_bytes,
        parameters: params,
        backup,
        wcs,
        ddc,
        osd_brightness_note: None,
    })
}

#[tauri::command]
fn reapply_current_calibration(
    state: State<'_, AppState>,
    display_id: Option<String>,
) -> AppResult<String> {
    let dxgi = match display_id {
        Some(id) => find_display_by_id(&id)?,
        None => probe_dxgi_displays()?
            .into_iter()
            .next()
            .ok_or_else(|| AppError::DisplayNotFound("Primário".to_string()))?,
    };
    reapply_calibration_for_display(&dxgi, &state.persistent, &state.state_file, &state.panel_db)
}

#[tauri::command]
fn export_calibration_profile(
    display_id: String,
    params: CalibrationParameters,
    dest_path: String,
) -> AppResult<String> {
    let dxgi = find_display_by_id(&display_id)?;
    let edid = read_edid_for_monitor(
        dxgi.monitor_device_path.as_deref(),
        Some(&dxgi.friendly_name),
    )
    .ok();
    let display_label = edid
        .as_ref()
        .and_then(|e| e.monitor_name.as_deref())
        .unwrap_or(&dxgi.friendly_name);
    let profile_desc = format!(
        "LumaSync HDR - {} ({:.0} nits, +{:.0}% sat)",
        display_label, params.max_nits, params.saturation_boost
    );
    let icm_bytes = build_mhc2_icm_profile(&profile_desc, &dxgi.primaries, &params)?;
    export_icm_to_path(Path::new(&dest_path), &icm_bytes)
}

#[tauri::command]
fn restore_windows_profile(state: State<'_, AppState>, display_id: String) -> AppResult<String> {
    let dxgi = find_display_by_id(&display_id)?;

    let saved = state
        .persistent
        .lock()
        .ok()
        .and_then(|store| store.get(&display_id).cloned());

    let known_lumasync = saved
        .as_ref()
        .and_then(|b| b.installed_profile_name.clone());
    let original_profile = saved
        .as_ref()
        .and_then(|b| b.original_hdr_profile.clone());

    let msg = restore_original_hdr_profile(
        &dxgi.device_name,
        dxgi.monitor_device_path.as_deref(),
        dxgi.adapter_luid_low,
        dxgi.adapter_luid_high,
        dxgi.target_id,
        known_lumasync.as_deref(),
        original_profile.as_deref(),
    )?;

    if let Ok(mut store) = state.persistent.lock() {
        store.clear_after_restore(&display_id);
        let _ = store.save_to_path(&state.state_file);
    }

    Ok(msg)
}

#[tauri::command]
fn toggle_hdr(
    state: State<'_, AppState>,
    display_id: String,
    enable: bool,
) -> AppResult<MonitorDiagnostic> {
    let dxgi = find_display_by_id(&display_id)?;

    set_windows_hdr_state(
        &dxgi.device_name,
        dxgi.monitor_device_path.as_deref(),
        dxgi.adapter_luid_low,
        dxgi.adapter_luid_high,
        dxgi.target_id,
        enable,
    )?;

    std::thread::sleep(std::time::Duration::from_millis(380));

    let refreshed = find_display_by_id(&display_id)?;
    Ok(build_diagnostic(refreshed, &state))
}

#[tauri::command]
fn set_ddc_brightness(
    state: State<'_, AppState>,
    display_id: String,
    value: u32,
) -> AppResult<DdcState> {
    let dxgi = find_display_by_id(&display_id)?;
    set_vcp_feature(dxgi.hmonitor, VCP_BRIGHTNESS, value, dxgi.hdr_enabled)?;

    if !dxgi.hdr_enabled {
        if let Ok(mut store) = state.persistent.lock() {
            store.update_sdr_osd_brightness(&dxgi.id, value);
            let _ = store.save_to_path(&state.state_file);
        }
    }

    Ok(read_ddc_state(dxgi.hmonitor, dxgi.hdr_enabled))
}

#[tauri::command]
fn set_ddc_contrast(display_id: String, value: u32) -> AppResult<DdcState> {
    let dxgi = find_display_by_id(&display_id)?;
    set_vcp_feature(dxgi.hmonitor, VCP_CONTRAST, value, dxgi.hdr_enabled)?;
    Ok(read_ddc_state(dxgi.hmonitor, dxgi.hdr_enabled))
}

#[tauri::command]
fn render_hdr_test_pattern(
    pattern_type: String,
    min_nits: f64,
    max_nits: f64,
    saturation_boost: Option<f64>,
    sdr_nits: Option<f64>,
) -> AppResult<String> {
    render_hdr_png_data_url(&pattern_type, min_nits, max_nits, saturation_boost, sdr_nits)
}

#[tauri::command]
fn open_native_hdr_test_window(
    display_id: String,
    pattern_type: String,
    min_nits: f64,
    max_nits: f64,
    saturation_boost: Option<f64>,
    sdr_nits: Option<f64>,
) -> AppResult<()> {
    let dxgi = find_display_by_id(&display_id)?;
    open_or_update_hdr_test_window(HdrTestWindowParams {
        pattern_type,
        min_nits,
        max_nits,
        saturation_boost: saturation_boost.unwrap_or(0.0),
        sdr_nits: sdr_nits.unwrap_or(200.0),
        hmonitor: dxgi.hmonitor,
    })
}

#[tauri::command]
fn close_native_hdr_test_window() -> AppResult<()> {
    close_hdr_test_window()
}

// === Central de Jogos HDR ===

#[tauri::command]
fn list_running_processes() -> AppResult<Vec<RunningProcessInfo>> {
    enumerate_running_processes()
}

#[tauri::command]
fn list_games(state: State<'_, AppState>) -> AppResult<Vec<GameProfile>> {
    let guard = state
        .persistent
        .lock()
        .map_err(|_| AppError::Io(std::io::Error::other("Lock inválido")))?;
    Ok(guard.games.clone())
}

#[tauri::command]
fn upsert_game(state: State<'_, AppState>, game: GameProfile) -> AppResult<Vec<GameProfile>> {
    let mut guard = state
        .persistent
        .lock()
        .map_err(|_| AppError::Io(std::io::Error::other("Lock inválido")))?;
    guard.upsert_game(game);
    guard.save_to_path(&state.state_file)?;
    Ok(guard.games.clone())
}

#[tauri::command]
fn remove_game(state: State<'_, AppState>, game_id: String) -> AppResult<Vec<GameProfile>> {
    let mut guard = state
        .persistent
        .lock()
        .map_err(|_| AppError::Io(std::io::Error::other("Lock inválido")))?;
    guard.remove_game(&game_id);
    guard.save_to_path(&state.state_file)?;
    Ok(guard.games.clone())
}

// === Presets & Comunidade ===

#[tauri::command]
fn list_custom_presets(state: State<'_, AppState>) -> AppResult<Vec<SavedPreset>> {
    let guard = state
        .persistent
        .lock()
        .map_err(|_| AppError::Io(std::io::Error::other("Lock inválido")))?;
    Ok(guard.custom_presets.clone())
}

#[tauri::command]
fn save_custom_preset(
    state: State<'_, AppState>,
    preset: SavedPreset,
) -> AppResult<Vec<SavedPreset>> {
    let mut guard = state
        .persistent
        .lock()
        .map_err(|_| AppError::Io(std::io::Error::other("Lock inválido")))?;
    if let Some(existing) = guard.custom_presets.iter_mut().find(|p| p.id == preset.id) {
        *existing = preset;
    } else {
        guard.custom_presets.push(preset);
    }
    guard.save_to_path(&state.state_file)?;
    Ok(guard.custom_presets.clone())
}

#[tauri::command]
fn delete_custom_preset(
    state: State<'_, AppState>,
    preset_id: String,
) -> AppResult<Vec<SavedPreset>> {
    let mut guard = state
        .persistent
        .lock()
        .map_err(|_| AppError::Io(std::io::Error::other("Lock inválido")))?;
    guard.custom_presets.retain(|p| p.id != preset_id);
    guard.save_to_path(&state.state_file)?;
    Ok(guard.custom_presets.clone())
}

#[tauri::command]
fn export_preset_json(dest_path: String, preset: SavedPreset) -> AppResult<String> {
    let path = Path::new(&dest_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(&preset)?;
    std::fs::write(path, json)?;
    Ok(dest_path)
}

#[tauri::command]
fn import_preset_json(src_path: String) -> AppResult<SavedPreset> {
    let raw = std::fs::read_to_string(Path::new(&src_path))?;
    let parsed: SavedPreset = serde_json::from_str(&raw)?;
    Ok(parsed)
}

#[tauri::command]
fn get_community_presets_fallback(state: State<'_, AppState>) -> AppResult<String> {
    if state.community_cache_file.exists() {
        if let Ok(cached) = std::fs::read_to_string(&state.community_cache_file) {
            if serde_json::from_str::<serde_json::Value>(&cached).is_ok() {
                return Ok(cached);
            }
        }
    }
    Ok(EMBEDDED_COMMUNITY_PRESETS.to_string())
}

#[tauri::command]
fn save_community_presets_cache(state: State<'_, AppState>, json_content: String) -> AppResult<()> {
    let _: serde_json::Value = serde_json::from_str(&json_content)?;
    if let Some(parent) = state.community_cache_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&state.community_cache_file, json_content)?;
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) -> AppResult<()> {
    open_url_win(&url)
}

// === Configurações do Sistema (Bandeja, Driver Guard, Autostart) ===

#[tauri::command]
fn get_system_settings(state: State<'_, AppState>) -> AppResult<SystemSettingsView> {
    let prefs = state
        .persistent
        .lock()
        .map_err(|_| AppError::Io(std::io::Error::other("Lock inválido")))?
        .preferences
        .clone();
    let autostart_enabled = is_autostart_enabled().unwrap_or(false);
    Ok(SystemSettingsView {
        minimize_to_tray: prefs.minimize_to_tray,
        driver_guard_enabled: prefs.driver_guard_enabled,
        autostart_enabled,
    })
}

#[tauri::command]
fn update_system_settings(
    state: State<'_, AppState>,
    minimize_to_tray: bool,
    driver_guard_enabled: bool,
    autostart_enabled: bool,
) -> AppResult<SystemSettingsView> {
    set_autostart_enabled(autostart_enabled)?;
    {
        let mut guard = state
            .persistent
            .lock()
            .map_err(|_| AppError::Io(std::io::Error::other("Lock inválido")))?;
        guard.preferences.minimize_to_tray = minimize_to_tray;
        guard.preferences.driver_guard_enabled = driver_guard_enabled;
        guard.save_to_path(&state.state_file)?;
    }
    Ok(SystemSettingsView {
        minimize_to_tray,
        driver_guard_enabled,
        autostart_enabled,
    })
}

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

fn setup_system_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "tray_open", "Abrir LumaSync HDR", true, None::<&str>)?;
    let toggle_hdr_item =
        MenuItem::with_id(app, "tray_toggle_hdr", "Alternar HDR Windows", true, None::<&str>)?;
    let reapply_item = MenuItem::with_id(
        app,
        "tray_reapply",
        "Reaplicar Calibração Atual",
        true,
        None::<&str>,
    )?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "tray_quit", "Sair", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&open_item, &toggle_hdr_item, &reapply_item, &sep, &quit_item],
    )?;

    let mut builder = TrayIconBuilder::with_id("lumasync-tray")
        .menu(&menu)
        .tooltip("LumaSync HDR")
        .show_menu_on_left_click(false)
        .on_menu_event(|app_handle, event| match event.id().as_ref() {
            "tray_open" => show_main_window(app_handle),
            "tray_toggle_hdr" => {
                let handle = app_handle.clone();
                std::thread::spawn(move || {
                    if let Ok(displays) = probe_dxgi_displays() {
                        if let Some(primary) = displays.into_iter().next() {
                            let target_state = !primary.hdr_enabled;
                            if set_windows_hdr_state(
                                &primary.device_name,
                                primary.monitor_device_path.as_deref(),
                                primary.adapter_luid_low,
                                primary.adapter_luid_high,
                                primary.target_id,
                                target_state,
                            )
                            .is_ok()
                            {
                                let _ = handle.emit("tray-action", "hdr-toggled");
                            }
                        }
                    }
                });
            }
            "tray_reapply" => {
                let handle = app_handle.clone();
                std::thread::spawn(move || {
                    let state = handle.state::<AppState>();
                    if let Ok(displays) = probe_dxgi_displays() {
                        if let Some(primary) = displays.into_iter().next() {
                            if let Ok(profile) = reapply_calibration_for_display(
                                &primary,
                                &state.persistent,
                                &state.state_file,
                                &state.panel_db,
                            ) {
                                let _ = handle.emit("tray-action", format!("reapplied:{profile}"));
                            }
                        }
                    }
                });
            }
            "tray_quit" => {
                let _ = close_hdr_test_window();
                app_handle.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let _ = builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let resource_path = app
                .path()
                .resource_dir()
                .ok()
                .map(|d| d.join("resources").join("panels.json"));
            let app_data_dir = app.path().app_data_dir().ok();

            let app_state = AppState::new(resource_path, app_data_dir);
            let persistent_arc = Arc::clone(&app_state.persistent);
            let state_file = app_state.state_file.clone();
            let panel_db_clone = app_state.panel_db.clone();

            app.manage(app_state);

            let _ = setup_system_tray(app.handle());
            let _ = start_display_watcher(app.handle().clone(), Arc::clone(&persistent_arc));
            let _ = start_process_watcher(
                app.handle().clone(),
                persistent_arc,
                state_file,
                panel_db_clone,
            );

            // Se iniciado com --minimized (Autostart do Windows), mantém oculto na bandeja
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let minimize = state
                    .persistent
                    .lock()
                    .ok()
                    .map(|s| s.preferences.minimize_to_tray)
                    .unwrap_or(false);
                if minimize {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    let _ = close_hdr_test_window();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            detect_displays,
            list_panel_presets,
            run_auto_calibration,
            reapply_current_calibration,
            export_calibration_profile,
            restore_windows_profile,
            toggle_hdr,
            set_ddc_brightness,
            set_ddc_contrast,
            render_hdr_test_pattern,
            open_native_hdr_test_window,
            close_native_hdr_test_window,
            list_running_processes,
            list_games,
            upsert_game,
            remove_game,
            list_custom_presets,
            save_custom_preset,
            delete_custom_preset,
            export_preset_json,
            import_preset_json,
            get_community_presets_fallback,
            save_community_presets_cache,
            open_external_url,
            get_system_settings,
            update_system_settings,
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao iniciar LumaSync HDR");
}
