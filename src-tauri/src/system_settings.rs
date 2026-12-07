use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[cfg(windows)]
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND},
        System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
            HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_VALUE_NAME: &str = "LumaSyncHDR";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSettingsView {
    pub minimize_to_tray: bool,
    pub driver_guard_enabled: bool,
    pub autostart_enabled: bool,
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Guard RAII que garante `RegCloseKey` para chaves de Registro do Windows.
#[cfg(windows)]
struct HkcuKeyGuard(HKEY);

#[cfg(windows)]
impl HkcuKeyGuard {
    fn open(subkey: &str, access: u32) -> AppResult<Self> {
        let wide = to_wide_null(subkey);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(wide.as_ptr()),
                0,
                windows::Win32::System::Registry::REG_SAM_FLAGS(access),
                &mut hkey,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(AppError::Registry(format!(
                "RegOpenKeyExW falhou em HKCU\\{subkey} (código {:?})",
                status.0
            )));
        }
        Ok(Self(hkey))
    }
}

#[cfg(windows)]
impl Drop for HkcuKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

/// Verifica no Registro (`HKCU\...\Run`) se o LumaSync HDR está configurado para iniciar com o Windows.
#[cfg(windows)]
pub fn is_autostart_enabled() -> AppResult<bool> {
    let key = HkcuKeyGuard::open(RUN_SUBKEY, KEY_READ.0)?;
    let wide_name = to_wide_null(AUTOSTART_VALUE_NAME);
    let mut len = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut len),
        )
    };
    if status == ERROR_SUCCESS && len > 0 {
        Ok(true)
    } else if status == ERROR_FILE_NOT_FOUND {
        Ok(false)
    } else {
        Ok(false)
    }
}

/// Habilita ou desabilita a inicialização automática com o Windows via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
#[cfg(windows)]
pub fn set_autostart_enabled(enable: bool) -> AppResult<()> {
    let key = HkcuKeyGuard::open(RUN_SUBKEY, KEY_SET_VALUE.0)?;
    let wide_name = to_wide_null(AUTOSTART_VALUE_NAME);

    if enable {
        let exe_path = std::env::current_exe()?;
        let command = format!("\"{}\" --minimized", exe_path.display());
        let wide_cmd = to_wide_null(&command);
        let bytes = unsafe {
            std::slice::from_raw_parts(
                wide_cmd.as_ptr() as *const u8,
                wide_cmd.len() * std::mem::size_of::<u16>(),
            )
        };
        let status = unsafe {
            RegSetValueExW(
                key.0,
                PCWSTR(wide_name.as_ptr()),
                0,
                REG_SZ,
                Some(bytes),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(AppError::Registry(format!(
                "RegSetValueExW falhou ao configurar autostart (código {:?})",
                status.0
            )));
        }
    } else {
        let status = unsafe { RegDeleteValueW(key.0, PCWSTR(wide_name.as_ptr())) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(AppError::Registry(format!(
                "RegDeleteValueW falhou ao remover autostart (código {:?})",
                status.0
            )));
        }
    }

    Ok(())
}

/// Abre uma URL HTTPS externa no navegador padrão do Windows via `ShellExecuteW`.
#[cfg(windows)]
pub fn open_external_url(url: &str) -> AppResult<()> {
    if !url.starts_with("https://") {
        return Err(AppError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Somente URLs HTTPS são permitidas",
        )));
    }
    let verb = to_wide_null("open");
    let target = to_wide_null(url);
    let res = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        return Err(AppError::Io(std::io::Error::other(format!(
            "ShellExecuteW falhou ao abrir URL (código {})",
            res.0 as isize
        ))));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn is_autostart_enabled() -> AppResult<bool> {
    Ok(false)
}

#[cfg(not(windows))]
pub fn set_autostart_enabled(_enable: bool) -> AppResult<()> {
    Ok(())
}

#[cfg(not(windows))]
pub fn open_external_url(_url: &str) -> AppResult<()> {
    Ok(())
}
