pub mod calibration;
pub mod display;
pub mod error;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::calibration::hdr_pattern::render_hdr_png_data_url;
use crate::calibration::mhc2_builder::build_mhc2_icm_profile;
use crate::calibration::panel_db::{PanelDatabase, PanelPreset};
use crate::calibration::solver::{solve_calibration, CalibrationParameters, SolverReport};
use crate::calibration::state_store::{
    default_state_file_path, AppPersistentState, DisplayBackupState,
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
}

impl AppState {
    fn new(resource_panels_path: Option<PathBuf>, app_data_dir: Option<PathBuf>) -> Self {
        let panel_db = PanelDatabase::load(resource_panels_path.as_deref())
            .expect("Falha ao carregar panels.json");

        let state_file = default_state_file_path(app_data_dir);
        let loaded = AppPersistentState::load_from_path(&state_file);

        Self {
            panel_db,
            persistent: Arc::new(Mutex::new(loaded)),
            state_file,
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
    // Etapa 1: Detecção DXGI + EDID + leitura OSD DDC/CI
    emit_step(
        &app,
        "detect",
        "running",
        "Consultando IDXGIOutput6, bloco CTA-861 do EDID e brilho OSD via DDC/CI...",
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
            "Monitor {} detectado ({}x{} @ {:.0}Hz, {}-bit{}).",
            edid.as_ref()
                .and_then(|e| e.monitor_name.as_deref())
                .unwrap_or(&dxgi.friendly_name),
            dxgi.width,
            dxgi.height,
            dxgi.refresh_rate_hz,
            dxgi.bits_per_color,
            observed_osd_brightness
                .map(|b| format!(", OSD {b}%"))
                .unwrap_or_default()
        ),
    );

    // Etapa 2: Solver de Hardware
    emit_step(
        &app,
        "solve",
        "running",
        "Calculando limites ST.2086, ganho cromático proporcional ao DCI-P3 e piso de preto...",
    );
    let report = solve_calibration(&dxgi, edid.as_ref(), &state.panel_db);
    let params = custom_params.unwrap_or(report.recommended.clone());
    emit_step(
        &app,
        "solve",
        "done",
        format!(
            "Alvo: {:.4}–{:.0} nits (Full-Frame {:.0} nits) | Saturação +{:.0}% ({:.0}% DCI-P3)",
            params.min_nits,
            params.max_nits,
            params.max_full_frame_nits,
            params.saturation_boost,
            report.dci_p3_coverage
        ),
    );

    // Etapa 3: Construção binária ICC v4 + MHC2
    emit_step(
        &app,
        "build",
        "running",
        "Gerando perfil ICC v4 Big-Endian com tag chad (Bradford) e tag Microsoft MHC2...",
    );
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
            "Binário ICC v4 + MHC2 gerado ({:.1} KB, 13 tags alinhadas, LUT 1024-pt).",
            icm_size_bytes as f64 / 1024.0
        ),
    );

    // Etapa 4: Leitura segura DDC/CI (sem escrita automática de brilho) + instalação WCS em CURRENT_USER
    emit_step(
        &app,
        "install",
        "running",
        "Registrando perfil ICC no spooler e associando no Windows WCS (CURRENT_USER)...",
    );

    let ddc = read_ddc_state(dxgi.hmonitor, dxgi.hdr_enabled);
    let osd_brightness_note: Option<String> = None;

    // Registra o .icm no spooler e associa imediatamente via WCS CURRENT_USER (source_adapter_id + source_id)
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

    // Protege snapshot original em app_state.json (NUNCA sobrescreve original com LumaSync_* ou brilho <= 5%)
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

    emit_step(
        &app,
        "install",
        "done",
        match &osd_brightness_note {
            Some(note) => format!(
                "Perfil '{}' ativo em CURRENT_USER. {note}",
                outcome.installed_profile_name
            ),
            None => format!(
                "Perfil '{}' ativado imediatamente como padrão HDR (CURRENT_USER).",
                outcome.installed_profile_name
            ),
        },
    );

    Ok(CalibrationResult {
        display_id: dxgi.id,
        profile_name: outcome.installed_profile_name,
        installed_path: outcome.installed_profile_path,
        icm_size_bytes,
        parameters: params,
        backup,
        wcs,
        ddc,
        osd_brightness_note,
    })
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
    export_icm_to_path(std::path::Path::new(&dest_path), &icm_bytes)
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

    // Se o usuário ajustou brilho OSD manualmente em SDR, mantém o backup SDR atualizado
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
            app.manage(app_state);

            let _ = start_display_watcher(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            detect_displays,
            list_panel_presets,
            run_auto_calibration,
            export_calibration_profile,
            restore_windows_profile,
            toggle_hdr,
            set_ddc_brightness,
            set_ddc_contrast,
            render_hdr_test_pattern,
            open_native_hdr_test_window,
            close_native_hdr_test_window,
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao iniciar LumaSync HDR");
}
