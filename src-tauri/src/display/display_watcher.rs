use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::calibration::mhc2_builder::build_mhc2_icm_profile;
use crate::calibration::state_store::{is_lumasync_profile, AppPersistentState};
use crate::calibration::wcs_installer::{
    install_and_activate_hdr_profile, query_wcs_display_state,
};
use crate::display::dxgi_probe::{probe_dxgi_displays, DxgiDisplayInfo};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayHdrChangedEvent {
    pub display_id: String,
    pub device_name: String,
    pub hdr_enabled: bool,
    pub osd_action: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriverGuardEvent {
    pub display_id: String,
    pub device_name: String,
    pub profile_name: String,
    pub previous_detected: Option<String>,
}

/// Verifica se o perfil padrão WCS em `CURRENT_USER` foi sobrescrito/resetado pelo driver
/// e reaplica automaticamente o último perfil `LumaSync_*.icm` quando o Driver Guard estiver ativo.
fn run_driver_guard_for_display(
    app: &AppHandle,
    display: &DxgiDisplayInfo,
    persistent: &Arc<Mutex<AppPersistentState>>,
) {
    let (guard_enabled, backup_opt) = match persistent.lock() {
        Ok(store) => (
            store.preferences.driver_guard_enabled,
            store.get(&display.id).cloned(),
        ),
        Err(_) => return,
    };

    if !guard_enabled {
        return;
    }

    let Some(backup) = backup_opt else {
        return;
    };

    let Some(expected_name) = backup
        .installed_profile_name
        .as_deref()
        .filter(|n| is_lumasync_profile(n))
    else {
        return;
    };

    let Ok(wcs) = query_wcs_display_state(
        &display.device_name,
        display.monitor_device_path.as_deref(),
        display.adapter_luid_low,
        display.adapter_luid_high,
        display.target_id,
    ) else {
        return;
    };

    let matches_expected = wcs
        .active_hdr_profile
        .as_deref()
        .is_some_and(|active| active.eq_ignore_ascii_case(expected_name));

    if matches_expected {
        return;
    }

    // Driver ou Windows resetou o perfil padrão WCS -> lê bytes existentes ou reconstrói e reaplica
    let icm_bytes = backup
        .installed_profile_path
        .as_deref()
        .and_then(|p| std::fs::read(Path::new(p)).ok())
        .or_else(|| {
            backup.last_applied_params.as_ref().and_then(|params| {
                let desc = format!("LumaSync HDR - {} (Driver Guard)", display.friendly_name);
                build_mhc2_icm_profile(&desc, &display.primaries, params).ok()
            })
        });

    if let Some(bytes) = icm_bytes {
        if install_and_activate_hdr_profile(
            &display.device_name,
            display.monitor_device_path.as_deref(),
            display.adapter_luid_low,
            display.adapter_luid_high,
            display.target_id,
            expected_name,
            &bytes,
        )
        .is_ok()
        {
            let _ = app.emit(
                "driver-guard-restored",
                DriverGuardEvent {
                    display_id: display.id.clone(),
                    device_name: display.device_name.clone(),
                    profile_name: expected_name.to_string(),
                    previous_detected: wcs.active_hdr_profile,
                },
            );
        }
    }
}

#[cfg(windows)]
mod win_watcher {
    use super::*;
    use std::sync::OnceLock;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                RegisterClassExW, UnregisterClassW, MSG, WINDOW_EX_STYLE, WINDOW_STYLE,
                WM_DISPLAYCHANGE, WM_SETTINGCHANGE, WNDCLASSEXW,
            },
        },
    };

    const WATCHER_CLASS_NAME: &str = "LumaSyncHdrDisplayWatcherClass";

    struct WatcherContext {
        app: AppHandle,
        persistent: Arc<Mutex<AppPersistentState>>,
        last_hdr_map: Mutex<HashMap<String, bool>>,
        last_processed: Mutex<Instant>,
    }

    static WATCHER_CTX: OnceLock<Arc<WatcherContext>> = OnceLock::new();

    /// Guard RAII que garante `DestroyWindow` e `UnregisterClassW` ao finalizar o watcher.
    struct WatcherWindowGuard {
        hwnd: HWND,
        class_name_wide: Vec<u16>,
        hinstance: HINSTANCE,
    }

    impl WatcherWindowGuard {
        fn create() -> AppResult<Self> {
            let class_name_wide: Vec<u16> = WATCHER_CLASS_NAME
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let hmodule = unsafe { GetModuleHandleW(PCWSTR::null()) }.map_err(|e| {
                AppError::DisplayConfig(format!("GetModuleHandleW falhou no watcher: {e}"))
            })?;
            let hinstance = HINSTANCE(hmodule.0);

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(watcher_wndproc),
                hInstance: hinstance,
                lpszClassName: PCWSTR(class_name_wide.as_ptr()),
                ..Default::default()
            };

            let atom = unsafe { RegisterClassExW(&wc) };
            if atom == 0 {
                return Err(AppError::DisplayConfig(
                    "RegisterClassExW falhou ao criar watcher de display".to_string(),
                ));
            }

            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR(class_name_wide.as_ptr()),
                    PCWSTR(class_name_wide.as_ptr()),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    HWND::default(),
                    None,
                    hinstance,
                    None,
                )
            }
            .map_err(|e| {
                unsafe {
                    let _ = UnregisterClassW(PCWSTR(class_name_wide.as_ptr()), hinstance);
                }
                AppError::DisplayConfig(format!("CreateWindowExW falhou no watcher: {e}"))
            })?;

            Ok(Self {
                hwnd,
                class_name_wide,
                hinstance,
            })
        }

        fn run_message_loop(&self) -> AppResult<()> {
            let mut msg = MSG::default();
            loop {
                let res = unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) };
                if res.0 <= 0 {
                    break;
                }
                unsafe {
                    DispatchMessageW(&msg);
                }
            }
            Ok(())
        }
    }

    impl Drop for WatcherWindowGuard {
        fn drop(&mut self) {
            if !self.hwnd.0.is_null() {
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            unsafe {
                let _ = UnregisterClassW(PCWSTR(self.class_name_wide.as_ptr()), self.hinstance);
            }
        }
    }

    unsafe extern "system" fn watcher_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_DISPLAYCHANGE || msg == WM_SETTINGCHANGE {
            if let Some(ctx) = WATCHER_CTX.get().cloned() {
                let should_spawn = ctx
                    .last_processed
                    .lock()
                    .ok()
                    .map(|mut t| {
                        let now = Instant::now();
                        if now.duration_since(*t) >= Duration::from_millis(600) {
                            *t = now;
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);

                if should_spawn {
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(500));
                        handle_display_state_transition(&ctx);
                    });
                }
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    fn handle_display_state_transition(ctx: &WatcherContext) {
        let Ok(displays) = probe_dxgi_displays() else {
            return;
        };

        let mut hdr_map = match ctx.last_hdr_map.lock() {
            Ok(g) => g,
            Err(_) => return,
        };

        for d in displays {
            // Driver Guard: verifica e reaplica o perfil LumaSync se o driver/Windows o resetou
            run_driver_guard_for_display(&ctx.app, &d, &ctx.persistent);

            let previous = hdr_map.insert(d.id.clone(), d.hdr_enabled);
            let Some(was_hdr) = previous else {
                continue;
            };

            if was_hdr != d.hdr_enabled {
                let _ = ctx.app.emit(
                    "display-hdr-changed",
                    DisplayHdrChangedEvent {
                        display_id: d.id,
                        device_name: d.device_name,
                        hdr_enabled: d.hdr_enabled,
                        osd_action: None,
                    },
                );
            }
        }
    }

    pub fn spawn_watcher(
        app: AppHandle,
        persistent: Arc<Mutex<AppPersistentState>>,
    ) -> AppResult<()> {
        let initial_map: HashMap<String, bool> = probe_dxgi_displays()
            .unwrap_or_default()
            .into_iter()
            .map(|d| (d.id, d.hdr_enabled))
            .collect();

        let ctx = Arc::new(WatcherContext {
            app,
            persistent,
            last_hdr_map: Mutex::new(initial_map),
            last_processed: Mutex::new(Instant::now() - Duration::from_secs(5)),
        });

        let _ = WATCHER_CTX.set(ctx);

        std::thread::Builder::new()
            .name("lumasync-display-watcher".to_string())
            .spawn(move || {
                if let Ok(window_guard) = WatcherWindowGuard::create() {
                    let _ = window_guard.run_message_loop();
                }
            })
            .map_err(AppError::Io)?;

        Ok(())
    }
}

/// Inicia o watcher nativo de eventos de display (`WM_DISPLAYCHANGE` / `WM_SETTINGCHANGE`)
/// com suporte ao **Driver Guard** (reaplicação automática do `.icm` LumaSync em `CURRENT_USER`).
pub fn start_display_watcher(
    app: AppHandle,
    persistent: Arc<Mutex<AppPersistentState>>,
) -> AppResult<()> {
    #[cfg(windows)]
    {
        win_watcher::spawn_watcher(app, persistent)
    }
    #[cfg(not(windows))]
    {
        let _ = (app, persistent);
        Ok(())
    }
}
