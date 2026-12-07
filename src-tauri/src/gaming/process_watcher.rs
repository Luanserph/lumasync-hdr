use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::calibration::mhc2_builder::build_mhc2_icm_profile;
use crate::calibration::panel_db::PanelDatabase;
use crate::calibration::solver::{solve_calibration, CalibrationParameters};
use crate::calibration::state_store::{AppPersistentState, GameProfile};
use crate::calibration::wcs_installer::{
    install_and_activate_hdr_profile, sanitize_profile_filename, set_windows_hdr_state,
};
use crate::display::dxgi_probe::probe_dxgi_displays;
use crate::display::edid_parser::read_edid_for_monitor;
use crate::error::{AppError, AppResult};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL},
    },
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningProcessInfo {
    pub exe_name: String,
    pub pid: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameWatcherEvent {
    pub kind: String, // "launched" | "exited"
    pub game_id: String,
    pub game_name: String,
    pub exe_name: String,
    pub hdr_changed: bool,
    pub preset_applied: Option<String>,
}

/// Guard RAII que garante `CloseHandle` para handles de snapshot `CreateToolhelp32Snapshot`.
#[cfg(windows)]
struct SnapshotHandleGuard(HANDLE);

#[cfg(windows)]
impl SnapshotHandleGuard {
    fn create_process_snapshot() -> AppResult<Self> {
        let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.map_err(|e| {
            AppError::DisplayConfig(format!("CreateToolhelp32Snapshot falhou: {e}"))
        })?;
        if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
            return Err(AppError::DisplayConfig(
                "CreateToolhelp32Snapshot retornou INVALID_HANDLE_VALUE".to_string(),
            ));
        }
        Ok(Self(handle))
    }
}

#[cfg(windows)]
impl Drop for SnapshotHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn lower_current_thread_priority() -> AppResult<()> {
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) }
        .map_err(|e| AppError::DisplayConfig(format!("SetThreadPriority falhou: {e}")))
}

/// Lista processos ativos no Windows via `CreateToolhelp32Snapshot` (encapsulado com RAII).
#[cfg(windows)]
pub fn list_running_processes() -> AppResult<Vec<RunningProcessInfo>> {
    let snap = SnapshotHandleGuard::create_process_snapshot()?;
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    let mut seen: HashMap<String, RunningProcessInfo> = HashMap::new();

    if unsafe { Process32FirstW(snap.0, &mut entry) }.is_ok() {
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end])
                .trim()
                .to_string();

            if !name.is_empty() && name.to_ascii_lowercase().ends_with(".exe") {
                let lower = name.to_ascii_lowercase();
                // Filtra processos internos comuns do sistema para manter a lista limpa
                let ignored = matches!(
                    lower.as_str(),
                    "svchost.exe"
                        | "csrss.exe"
                        | "smss.exe"
                        | "wininit.exe"
                        | "services.exe"
                        | "lsass.exe"
                        | "dwm.exe"
                        | "conhost.exe"
                        | "fontdrvhost.exe"
                        | "runtimebroker.exe"
                        | "searchhost.exe"
                        | "lumasync-hdr.exe"
                );
                if !ignored {
                    seen.entry(lower).or_insert(RunningProcessInfo {
                        exe_name: name,
                        pid: entry.th32ProcessID,
                    });
                }
            }

            if unsafe { Process32NextW(snap.0, &mut entry) }.is_err() {
                break;
            }
        }
    }

    let mut list: Vec<RunningProcessInfo> = seen.into_values().collect();
    list.sort_by(|a, b| {
        a.exe_name
            .to_ascii_lowercase()
            .cmp(&b.exe_name.to_ascii_lowercase())
    });
    Ok(list)
}

#[cfg(not(windows))]
pub fn list_running_processes() -> AppResult<Vec<RunningProcessInfo>> {
    Ok(Vec::new())
}

/// Resolve os parâmetros MHC2 correspondentes a um `preset_id` rápido ou customizado.
pub fn resolve_preset_params(
    preset_id: &str,
    base: &CalibrationParameters,
    state: &AppPersistentState,
) -> Option<CalibrationParameters> {
    match preset_id {
        "reference" => Some(CalibrationParameters {
            min_nits: base.min_nits,
            max_nits: base.max_nits,
            max_full_frame_nits: base.max_full_frame_nits,
            saturation_boost: (base.saturation_boost * 0.5).round().min(10.0),
            sdr_content_brightness: 200.0,
            sdr_gamma_fix: true,
        }),
        "competitive" => Some(CalibrationParameters {
            min_nits: (base.min_nits * 0.6).max(0.0005),
            max_nits: base.max_nits,
            max_full_frame_nits: (base.max_full_frame_nits * 1.05).min(base.max_nits),
            saturation_boost: (base.saturation_boost + 10.0).min(30.0),
            sdr_content_brightness: 240.0,
            sdr_gamma_fix: false,
        }),
        "cinema" => Some(CalibrationParameters {
            min_nits: base.min_nits,
            max_nits: base.max_nits,
            max_full_frame_nits: base.max_full_frame_nits,
            saturation_boost: base.saturation_boost,
            sdr_content_brightness: 180.0,
            sdr_gamma_fix: true,
        }),
        custom_id => state
            .custom_presets
            .iter()
            .find(|p| p.id == custom_id)
            .map(|p| p.params.clone()),
    }
}

struct ActiveGameSession {
    game: GameProfile,
    display_id: String,
    was_hdr_before_game: bool,
}

fn handle_game_launch(
    app: &AppHandle,
    game: &GameProfile,
    persistent: &Arc<Mutex<AppPersistentState>>,
    state_file: &PathBuf,
    panel_db: &PanelDatabase,
) -> Option<ActiveGameSession> {
    let displays = probe_dxgi_displays().ok()?;
    let primary = displays.into_iter().next()?;
    let was_hdr = primary.hdr_enabled;
    let mut hdr_changed = false;

    if game.auto_enable_hdr && primary.hdr_supported && !was_hdr {
        if set_windows_hdr_state(
            &primary.device_name,
            primary.monitor_device_path.as_deref(),
            primary.adapter_luid_low,
            primary.adapter_luid_high,
            primary.target_id,
            true,
        )
        .is_ok()
        {
            hdr_changed = true;
            std::thread::sleep(Duration::from_millis(450));
        }
    }

    let mut preset_applied = None;
    if let Some(ref preset_id) = game.preset_id.as_deref().filter(|s| !s.is_empty()) {
        let edid = read_edid_for_monitor(
            primary.monitor_device_path.as_deref(),
            Some(&primary.friendly_name),
        )
        .ok();
        let report = solve_calibration(&primary, edid.as_ref(), panel_db);

        let maybe_params = persistent
            .lock()
            .ok()
            .and_then(|st| resolve_preset_params(preset_id, &report.recommended, &st));

        if let Some(params) = maybe_params {
            let slug = edid
                .as_ref()
                .map(|e| e.edid_id.as_str())
                .unwrap_or("HDRMonitor");
            let desc = format!("LumaSync HDR - {} ({})", game.name, preset_id);
            if let Ok(icm_bytes) = build_mhc2_icm_profile(&desc, &primary.primaries, &params) {
                let file_name = sanitize_profile_filename(&format!(
                    "LumaSync_{}_{:.0}nits.icm",
                    slug, params.max_nits
                ));
                if let Ok(outcome) = install_and_activate_hdr_profile(
                    &primary.device_name,
                    primary.monitor_device_path.as_deref(),
                    primary.adapter_luid_low,
                    primary.adapter_luid_high,
                    primary.target_id,
                    &file_name,
                    &icm_bytes,
                ) {
                    if let Ok(mut store) = persistent.lock() {
                        store.record_calibration(
                            &primary.id,
                            outcome.observed_previous_hdr_profile,
                            None,
                            outcome.installed_profile_name,
                            outcome.installed_profile_path,
                            Some(params),
                        );
                        let _ = store.save_to_path(state_file);
                    }
                    preset_applied = Some((*preset_id).to_string());
                }
            }
        }
    }

    let _ = app.emit(
        "gaming-event",
        GameWatcherEvent {
            kind: "launched".to_string(),
            game_id: game.id.clone(),
            game_name: game.name.clone(),
            exe_name: game.exe_name.clone(),
            hdr_changed,
            preset_applied,
        },
    );

    Some(ActiveGameSession {
        game: game.clone(),
        display_id: primary.id,
        was_hdr_before_game: was_hdr,
    })
}

fn handle_game_exit(app: &AppHandle, session: ActiveGameSession) {
    let mut hdr_changed = false;

    if session.game.revert_hdr_on_exit && !session.was_hdr_before_game {
        if let Ok(displays) = probe_dxgi_displays() {
            if let Some(target) = displays
                .into_iter()
                .find(|d| d.id == session.display_id)
            {
                if target.hdr_enabled {
                    if set_windows_hdr_state(
                        &target.device_name,
                        target.monitor_device_path.as_deref(),
                        target.adapter_luid_low,
                        target.adapter_luid_high,
                        target.target_id,
                        false,
                    )
                    .is_ok()
                    {
                        hdr_changed = true;
                    }
                }
            }
        }
    }

    let _ = app.emit(
        "gaming-event",
        GameWatcherEvent {
            kind: "exited".to_string(),
            game_id: session.game.id,
            game_name: session.game.name,
            exe_name: session.game.exe_name,
            hdr_changed,
            preset_applied: None,
        },
    );
}

/// Inicia a thread de baixa prioridade (polling a cada 3s via `CreateToolhelp32Snapshot`)
/// para monitorar executáveis de jogos cadastrados pelo usuário.
pub fn start_process_watcher(
    app: AppHandle,
    persistent: Arc<Mutex<AppPersistentState>>,
    state_file: PathBuf,
    panel_db: PanelDatabase,
) -> AppResult<()> {
    std::thread::Builder::new()
        .name("lumasync-game-watcher".to_string())
        .spawn(move || {
            #[cfg(windows)]
            let _ = lower_current_thread_priority();

            let mut active_session: Option<ActiveGameSession> = None;

            loop {
                std::thread::sleep(Duration::from_secs(3));

                let registered_games: Vec<GameProfile> = persistent
                    .lock()
                    .ok()
                    .map(|s| s.games.iter().filter(|g| g.enabled).cloned().collect())
                    .unwrap_or_default();

                if registered_games.is_empty() && active_session.is_none() {
                    continue;
                }

                let Ok(procs) = list_running_processes() else {
                    continue;
                };
                let running_exes: HashSet<String> = procs
                    .into_iter()
                    .map(|p| p.exe_name.to_ascii_lowercase())
                    .collect();

                if let Some(ref session) = active_session {
                    let still_running =
                        running_exes.contains(&session.game.exe_name.to_ascii_lowercase());
                    if !still_running {
                        if let Some(ended) = active_session.take() {
                            handle_game_exit(&app, ended);
                        }
                    }
                }

                if active_session.is_none() {
                    if let Some(matched) = registered_games
                        .iter()
                        .find(|g| running_exes.contains(&g.exe_name.to_ascii_lowercase()))
                    {
                        active_session = handle_game_launch(
                            &app,
                            matched,
                            &persistent,
                            &state_file,
                            &panel_db,
                        );
                    }
                }
            }
        })
        .map_err(AppError::Io)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_builtin_quick_presets_correctly() {
        let base = CalibrationParameters {
            min_nits: 0.30,
            max_nits: 390.0,
            max_full_frame_nits: 350.0,
            saturation_boost: 14.0,
            sdr_content_brightness: 200.0,
            sdr_gamma_fix: true,
        };
        let state = AppPersistentState::default();

        let reference = resolve_preset_params("reference", &base, &state).unwrap();
        assert!(reference.saturation_boost <= 10.0);
        assert!(reference.sdr_gamma_fix);

        let comp = resolve_preset_params("competitive", &base, &state).unwrap();
        assert!(!comp.sdr_gamma_fix);
        assert!(comp.saturation_boost > base.saturation_boost);

        let cinema = resolve_preset_params("cinema", &base, &state).unwrap();
        assert_eq!(cinema.sdr_content_brightness, 180.0);
    }
}
