use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::display::dxgi_probe::probe_dxgi_displays;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayHdrChangedEvent {
    pub display_id: String,
    pub device_name: String,
    pub hdr_enabled: bool,
    pub osd_action: Option<String>,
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
                        if now.duration_since(*t) >= Duration::from_millis(450) {
                            *t = now;
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);

                if should_spawn {
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(400));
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
            let previous = hdr_map.insert(d.id.clone(), d.hdr_enabled);
            let Some(was_hdr) = previous else {
                continue;
            };

            if was_hdr == d.hdr_enabled {
                continue;
            }

            // Apenas notifica a UI sobre a mudança HDR/SDR sem alterar brilho físico DDC/CI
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

    pub fn spawn_watcher(app: AppHandle) -> AppResult<()> {
        let initial_map: HashMap<String, bool> = probe_dxgi_displays()
            .unwrap_or_default()
            .into_iter()
            .map(|d| (d.id, d.hdr_enabled))
            .collect();

        let ctx = Arc::new(WatcherContext {
            app,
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
/// somente para atualização de telemetria HDR/SDR na interface (sem escrita automática DDC/CI).
pub fn start_display_watcher(app: AppHandle) -> AppResult<()> {
    #[cfg(windows)]
    {
        win_watcher::spawn_watcher(app)
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Ok(())
    }
}
