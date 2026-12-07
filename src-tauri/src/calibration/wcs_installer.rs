use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::calibration::state_store::is_lumasync_profile;
use crate::error::{AppError, AppResult};

#[cfg(windows)]
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Devices::Display::{
            DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
            QueryDisplayConfig, SetDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
            DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_MODE_INFO,
            DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE,
            DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE_0, DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE_0_0,
            DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
            QDC_ONLY_ACTIVE_PATHS, SDC_ALLOW_CHANGES, SDC_APPLY, SDC_USE_SUPPLIED_DISPLAY_CONFIG,
        },
        Foundation::{LocalFree, BOOL, ERROR_SUCCESS, HLOCAL, LUID},
        UI::ColorSystem::{
            ColorProfileAddDisplayAssociation, ColorProfileGetDisplayDefault,
            ColorProfileGetDisplayList, ColorProfileRemoveDisplayAssociation,
            ColorProfileSetDisplayDefaultAssociation, InstallColorProfileW,
            CPST_EXTENDED_DISPLAY_COLOR_MODE, CPT_ICC, WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
        },
    },
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WcsDisplayColorState {
    pub active_hdr_profile: Option<String>,
    pub associated_profiles: Vec<String>,
    pub scope: String,
}

#[derive(Debug, Clone)]
pub struct WcsInstallOutcome {
    pub observed_previous_hdr_profile: Option<String>,
    pub installed_profile_name: String,
    pub installed_profile_path: String,
}

/// Identificadores CCD resolvidos via `QueryDisplayConfig`:
/// - APIs WCS (`ColorProfile*`) EXIGEM `(source_adapter_id, source_id)`.
/// - APIs DisplayConfig de target (`SET_ADVANCED_COLOR_STATE`) utilizam `(target_adapter_id, target_id)`.
#[cfg(windows)]
#[derive(Debug, Clone, Copy)]
pub struct CcdTargetInfo {
    pub source_adapter_id: LUID,
    pub source_id: u32,
    pub target_adapter_id: LUID,
    pub target_id: u32,
}

/// Guard RAII que garante `LocalFree` para buffers `PWSTR` alocados pelo WCS.
#[cfg(windows)]
struct LocalPwstrGuard(PWSTR);

#[cfg(windows)]
impl LocalPwstrGuard {
    fn to_non_empty_string(&self) -> AppResult<Option<String>> {
        if self.0.is_null() {
            return Ok(None);
        }
        let s = unsafe { self.0.to_string() }
            .map_err(|e| AppError::Wcs(format!("Falha ao decodificar PWSTR do WCS: {e}")))?;
        let trimmed = s.trim();
        if trimmed.is_empty() {
            Ok(None)
        } else {
            Ok(Some(trimmed.to_string()))
        }
    }
}

#[cfg(windows)]
impl Drop for LocalPwstrGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = LocalFree(HLOCAL(self.0 .0 as *mut core::ffi::c_void));
            }
        }
    }
}

/// Guard RAII que garante `LocalFree` para a lista de perfis retornada por `ColorProfileGetDisplayList`.
#[cfg(windows)]
struct LocalPwstrListGuard {
    ptr: *mut PWSTR,
    count: usize,
}

#[cfg(windows)]
impl LocalPwstrListGuard {
    fn to_strings(&self) -> AppResult<Vec<String>> {
        if self.ptr.is_null() || self.count == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(self.count);
        let slice = unsafe { std::slice::from_raw_parts(self.ptr, self.count) };
        for &entry in slice {
            if !entry.is_null() {
                let s = unsafe { entry.to_string() }
                    .map_err(|e| AppError::Wcs(format!("Falha ao decodificar perfil WCS: {e}")))?;
                if !s.trim().is_empty() {
                    out.push(s);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(windows)]
impl Drop for LocalPwstrListGuard {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                let _ = LocalFree(HLOCAL(self.ptr as *mut core::ffi::c_void));
            }
        }
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn utf16_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end]).trim().to_string()
}

#[cfg(windows)]
fn make_luid(low: u32, high: i32) -> LUID {
    LUID {
        LowPart: low,
        HighPart: high,
    }
}

/// Consulta `QueryDisplayConfig` + `DisplayConfigGetDeviceInfo` ao vivo para obter
/// `(source_adapter_id, source_id)` (exigido pelas APIs WCS) e `(target_adapter_id, target_id)`.
#[cfg(windows)]
pub fn resolve_ccd_target(
    device_name: &str,
    monitor_device_path: Option<&str>,
    fallback_luid_low: u32,
    fallback_luid_high: i32,
    fallback_target_id: u32,
) -> AppResult<CcdTargetInfo> {
    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    let size_status = unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
    };
    if size_status != ERROR_SUCCESS || path_count == 0 {
        return Err(AppError::DisplayConfig(format!(
            "GetDisplayConfigBufferSizes falhou (código {:?})",
            size_status.0
        )));
    }

    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    let query_status = unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
    };
    if query_status != ERROR_SUCCESS {
        return Err(AppError::DisplayConfig(format!(
            "QueryDisplayConfig falhou (código {:?})",
            query_status.0
        )));
    }

    let active_paths = &paths[..path_count as usize];

    for path in active_paths {
        // 1. Correspondência exata pelo monitorDevicePath
        if let Some(expected_path) = monitor_device_path.filter(|p| !p.is_empty()) {
            let mut target_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            if unsafe { DisplayConfigGetDeviceInfo(&mut target_name.header) } == 0 {
                let current_path = utf16_to_string(&target_name.monitorDevicePath);
                if current_path.eq_ignore_ascii_case(expected_path) {
                    return Ok(CcdTargetInfo {
                        source_adapter_id: path.sourceInfo.adapterId,
                        source_id: path.sourceInfo.id,
                        target_adapter_id: path.targetInfo.adapterId,
                        target_id: path.targetInfo.id,
                    });
                }
            }
        }

        // 2. Correspondência pelo viewGdiDeviceName (ex: \\.\DISPLAY1)
        let mut src_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        if unsafe { DisplayConfigGetDeviceInfo(&mut src_name.header) } == 0 {
            let gdi_name = utf16_to_string(&src_name.viewGdiDeviceName);
            if gdi_name.eq_ignore_ascii_case(device_name) {
                return Ok(CcdTargetInfo {
                    source_adapter_id: path.sourceInfo.adapterId,
                    source_id: path.sourceInfo.id,
                    target_adapter_id: path.targetInfo.adapterId,
                    target_id: path.targetInfo.id,
                });
            }
        }
    }

    // 3. Correspondência pelo par (LUID, targetId) no caminho CCD ativo (preservando source_id real)
    let fallback_luid = make_luid(fallback_luid_low, fallback_luid_high);
    if let Some(matched) = active_paths.iter().find(|p| {
        p.targetInfo.adapterId.LowPart == fallback_luid.LowPart
            && p.targetInfo.adapterId.HighPart == fallback_luid.HighPart
            && p.targetInfo.id == fallback_target_id
    }) {
        return Ok(CcdTargetInfo {
            source_adapter_id: matched.sourceInfo.adapterId,
            source_id: matched.sourceInfo.id,
            target_adapter_id: matched.targetInfo.adapterId,
            target_id: matched.targetInfo.id,
        });
    }

    Err(AppError::DisplayNotFound(format!(
        "Monitor '{device_name}' não encontrado nos caminhos ativos do QueryDisplayConfig"
    )))
}

#[cfg(windows)]
fn get_default_hdr_profile_current_user(info: CcdTargetInfo) -> AppResult<Option<String>> {
    let pwstr = unsafe {
        ColorProfileGetDisplayDefault(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            info.source_adapter_id,
            info.source_id,
            CPT_ICC,
            CPST_EXTENDED_DISPLAY_COLOR_MODE,
        )
    }
    .map_err(|e| AppError::Wcs(format!("ColorProfileGetDisplayDefault falhou: {e}")))?;

    let guard = LocalPwstrGuard(pwstr);
    guard.to_non_empty_string()
}

#[cfg(windows)]
fn get_associated_profile_list_current_user(info: CcdTargetInfo) -> AppResult<Vec<String>> {
    let mut list_ptr: *mut PWSTR = std::ptr::null_mut();
    let mut count = 0u32;
    unsafe {
        ColorProfileGetDisplayList(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            info.source_adapter_id,
            info.source_id,
            &mut list_ptr,
            &mut count,
        )
    }
    .map_err(|e| AppError::Wcs(format!("ColorProfileGetDisplayList falhou: {e}")))?;

    let guard = LocalPwstrListGuard {
        ptr: list_ptr,
        count: count as usize,
    };
    guard.to_strings()
}

/// Retorna o caminho padrão do spool de cores do Windows (`C:\Windows\System32\spool\drivers\color`).
pub fn windows_color_dir() -> PathBuf {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    PathBuf::from(windir)
        .join("System32")
        .join("spool")
        .join("drivers")
        .join("color")
}

/// Consulta o perfil HDR padrão atual e todos os perfis WCS associados ao monitor em `CURRENT_USER`.
#[cfg(windows)]
pub fn query_wcs_display_state(
    device_name: &str,
    monitor_device_path: Option<&str>,
    adapter_luid_low: u32,
    adapter_luid_high: i32,
    target_id: u32,
) -> AppResult<WcsDisplayColorState> {
    let info = resolve_ccd_target(
        device_name,
        monitor_device_path,
        adapter_luid_low,
        adapter_luid_high,
        target_id,
    )?;

    let active_hdr_profile = get_default_hdr_profile_current_user(info).ok().flatten();
    let associated_profiles = get_associated_profile_list_current_user(info).unwrap_or_default();

    Ok(WcsDisplayColorState {
        active_hdr_profile,
        associated_profiles,
        scope: "CurrentUser".to_string(),
    })
}

/// Instala o `.icm` via `InstallColorProfileW` a partir de diretório temporário e o associa
/// imediatamente em `WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER` usando `(source_adapter_id, source_id)`.
#[cfg(windows)]
pub fn install_and_activate_hdr_profile(
    device_name: &str,
    monitor_device_path: Option<&str>,
    adapter_luid_low: u32,
    adapter_luid_high: i32,
    target_id: u32,
    file_name: &str,
    icm_bytes: &[u8],
) -> AppResult<WcsInstallOutcome> {
    let info = resolve_ccd_target(
        device_name,
        monitor_device_path,
        adapter_luid_low,
        adapter_luid_high,
        target_id,
    )?;

    let observed_previous_hdr_profile = get_default_hdr_profile_current_user(info).ok().flatten();

    let safe_name = sanitize_profile_filename(file_name);
    let temp_icm_path = std::env::temp_dir().join(&safe_name);
    std::fs::write(&temp_icm_path, icm_bytes)?;

    let spool_target = windows_color_dir().join(&safe_name);

    // 1. Registra oficialmente o .icm no spooler de cores do Windows via InstallColorProfileW(None, temp_icm_path)
    let wide_temp_path = to_wide_null(&temp_icm_path.to_string_lossy());
    let installed = unsafe { InstallColorProfileW(PCWSTR::null(), PCWSTR(wide_temp_path.as_ptr())) };
    if !installed.as_bool()
        && std::fs::copy(&temp_icm_path, &spool_target).is_err()
        && !spool_target.exists()
    {
        return Err(AppError::Wcs(format!(
            "InstallColorProfileW falhou ao registrar '{safe_name}' em {}. Execute o LumaSync HDR como Administrador se necessário.",
            windows_color_dir().display()
        )));
    }

    // Passa APENAS o nome do arquivo (ex: LumaSync_SAM7489_390nits.icm) às APIs de associação WCS
    let wide_profile_name = to_wide_null(&safe_name);

    // Remove associação prévia com mesmo nome para forçar recarga imediata do LUT MHC2 no DWM/DXGI
    let _ = unsafe {
        ColorProfileRemoveDisplayAssociation(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            PCWSTR(wide_profile_name.as_ptr()),
            info.source_adapter_id,
            info.source_id,
            BOOL(1),
        )
    };

    // 2. Associa em CURRENT_USER passando (source_adapter_id, source_id), setAsDefault=true, associateAsAdvancedColor=true
    unsafe {
        ColorProfileAddDisplayAssociation(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            PCWSTR(wide_profile_name.as_ptr()),
            info.source_adapter_id,
            info.source_id,
            BOOL(1), // setAsDefault
            BOOL(1), // associateAsAdvancedColor
        )
    }
    .map_err(|e| {
        AppError::Wcs(format!(
            "ColorProfileAddDisplayAssociation(CURRENT_USER, sourceId={}) falhou para '{safe_name}': {e}",
            info.source_id
        ))
    })?;

    // 3. Confirma como perfil padrão em CPST_EXTENDED_DISPLAY_COLOR_MODE usando (source_adapter_id, source_id)
    unsafe {
        ColorProfileSetDisplayDefaultAssociation(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            PCWSTR(wide_profile_name.as_ptr()),
            CPT_ICC,
            CPST_EXTENDED_DISPLAY_COLOR_MODE,
            info.source_adapter_id,
            info.source_id,
        )
    }
    .map_err(|e| {
        AppError::Wcs(format!(
            "ColorProfileSetDisplayDefaultAssociation(CURRENT_USER, CPST_EXTENDED_DISPLAY_COLOR_MODE, sourceId={}) falhou: {e}",
            info.source_id
        ))
    })?;

    Ok(WcsInstallOutcome {
        observed_previous_hdr_profile,
        installed_profile_name: safe_name,
        installed_profile_path: spool_target.to_string_lossy().to_string(),
    })
}

/// Restaura o perfil HDR original em `CURRENT_USER` usando `(source_adapter_id, source_id)`.
#[cfg(windows)]
pub fn restore_original_hdr_profile(
    device_name: &str,
    monitor_device_path: Option<&str>,
    adapter_luid_low: u32,
    adapter_luid_high: i32,
    target_id: u32,
    known_lumasync_profile: Option<&str>,
    original_hdr_profile: Option<&str>,
) -> AppResult<String> {
    let info = resolve_ccd_target(
        device_name,
        monitor_device_path,
        adapter_luid_low,
        adapter_luid_high,
        target_id,
    )?;

    let valid_original = original_hdr_profile
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_lumasync_profile(s));

    if let Some(prev) = valid_original {
        let wide_prev = to_wide_null(prev);
        unsafe {
            ColorProfileSetDisplayDefaultAssociation(
                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                PCWSTR(wide_prev.as_ptr()),
                CPT_ICC,
                CPST_EXTENDED_DISPLAY_COLOR_MODE,
                info.source_adapter_id,
                info.source_id,
            )
        }
        .map_err(|e| AppError::Wcs(format!("Falha ao restaurar perfil anterior '{prev}': {e}")))?;
    }

    let mut to_remove: Vec<String> = get_associated_profile_list_current_user(info)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| is_lumasync_profile(p))
        .collect();

    if let Some(known) = known_lumasync_profile
        .map(str::trim)
        .filter(|s| !s.is_empty() && is_lumasync_profile(s))
    {
        if !to_remove.iter().any(|p| p.eq_ignore_ascii_case(known)) {
            to_remove.push(known.to_string());
        }
    }

    for profile_name in &to_remove {
        let wide_name = to_wide_null(profile_name);
        unsafe {
            ColorProfileRemoveDisplayAssociation(
                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                PCWSTR(wide_name.as_ptr()),
                info.source_adapter_id,
                info.source_id,
                BOOL(1),
            )
        }
        .map_err(|e| {
            AppError::Wcs(format!(
                "ColorProfileRemoveDisplayAssociation(sourceId={}) falhou para '{profile_name}': {e}",
                info.source_id
            ))
        })?;
    }

    Ok(match valid_original {
        Some(prev) => format!(
            "Perfil HDR original '{prev}' restaurado em CURRENT_USER ({} perfil(is) LumaSync removido(s)).",
            to_remove.len()
        ),
        None => format!(
            "Associação LumaSync removida ({} perfil(is)); Windows retornou ao padrão HDR de fábrica.",
            to_remove.len()
        ),
    })
}

/// Alterna o modo HDR (Advanced Color) do Windows 11 no monitor alvo via `DisplayConfigSetDeviceInfo`
/// (que usa `target_adapter_id` e `target_id`) e confirma a topologia com `SetDisplayConfig`.
#[cfg(windows)]
pub fn set_windows_hdr_state(
    device_name: &str,
    monitor_device_path: Option<&str>,
    adapter_luid_low: u32,
    adapter_luid_high: i32,
    target_id: u32,
    enable: bool,
) -> AppResult<()> {
    let info = resolve_ccd_target(
        device_name,
        monitor_device_path,
        adapter_luid_low,
        adapter_luid_high,
        target_id,
    )?;

    let mut req = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
            size: std::mem::size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>() as u32,
            adapterId: info.target_adapter_id,
            id: info.target_id,
        },
        Anonymous: DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE_0 {
            Anonymous: DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE_0_0 {
                _bitfield: if enable { 1 } else { 0 },
            },
        },
    };

    let status = unsafe { DisplayConfigSetDeviceInfo(&mut req.header) };
    if status != 0 {
        return Err(AppError::DisplayConfig(format!(
            "DisplayConfigSetDeviceInfo(SET_ADVANCED_COLOR_STATE={enable}) retornou erro {status}. Verifique se o monitor suporta HDR."
        )));
    }

    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    if unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
    } == ERROR_SUCCESS
        && path_count > 0
    {
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        if unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        } == ERROR_SUCCESS
        {
            let _ = unsafe {
                SetDisplayConfig(
                    Some(&paths[..path_count as usize]),
                    Some(&modes[..mode_count as usize]),
                    SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES,
                )
            };
        }
    }

    Ok(())
}

/// Exporta o arquivo `.icm` gerado para um caminho escolhido pelo usuário.
pub fn export_icm_to_path(dest: &Path, icm_bytes: &[u8]) -> AppResult<String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(dest, icm_bytes)?;
    Ok(dest.to_string_lossy().to_string())
}

pub fn sanitize_profile_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    let base = if trimmed.is_empty() {
        "LumaSync_HDR"
    } else {
        trimmed
    };
    if base.to_ascii_lowercase().ends_with(".icm") {
        base.to_string()
    } else {
        format!("{base}.icm")
    }
}

#[cfg(not(windows))]
pub fn query_wcs_display_state(
    _device_name: &str,
    _monitor_device_path: Option<&str>,
    _adapter_luid_low: u32,
    _adapter_luid_high: i32,
    _target_id: u32,
) -> AppResult<WcsDisplayColorState> {
    Ok(WcsDisplayColorState {
        active_hdr_profile: None,
        associated_profiles: vec![],
        scope: "Unsupported".to_string(),
    })
}

#[cfg(not(windows))]
pub fn install_and_activate_hdr_profile(
    _device_name: &str,
    _monitor_device_path: Option<&str>,
    _adapter_luid_low: u32,
    _adapter_luid_high: i32,
    _target_id: u32,
    _file_name: &str,
    _icm_bytes: &[u8],
) -> AppResult<WcsInstallOutcome> {
    Err(AppError::Wcs(
        "WCS está disponível apenas no Windows 11/10.".to_string(),
    ))
}

#[cfg(not(windows))]
pub fn restore_original_hdr_profile(
    _device_name: &str,
    _monitor_device_path: Option<&str>,
    _adapter_luid_low: u32,
    _adapter_luid_high: i32,
    _target_id: u32,
    _known_lumasync_profile: Option<&str>,
    _original_hdr_profile: Option<&str>,
) -> AppResult<String> {
    Err(AppError::Wcs(
        "WCS está disponível apenas no Windows 11/10.".to_string(),
    ))
}

#[cfg(not(windows))]
pub fn set_windows_hdr_state(
    _device_name: &str,
    _monitor_device_path: Option<&str>,
    _adapter_luid_low: u32,
    _adapter_luid_high: i32,
    _target_id: u32,
    _enable: bool,
) -> AppResult<()> {
    Err(AppError::DisplayConfig(
        "DisplayConfig está disponível apenas no Windows 11/10.".to_string(),
    ))
}
