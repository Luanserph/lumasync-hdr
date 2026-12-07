use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::error::{AppError, AppResult};

#[cfg(windows)]
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        Devices::Display::{
            DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
            DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
            DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
            DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL,
            DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
            QDC_ONLY_ACTIVE_PATHS,
        },
        Foundation::{ERROR_SUCCESS, LUID},
        Graphics::{
            Dxgi::{
                Common::{
                    DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709,
                    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P2020,
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                    DXGI_COLOR_SPACE_RGB_STUDIO_G2084_NONE_P2020,
                    DXGI_COLOR_SPACE_RGB_STUDIO_G22_NONE_P2020,
                    DXGI_COLOR_SPACE_RGB_STUDIO_G22_NONE_P709, DXGI_COLOR_SPACE_TYPE,
                },
                CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput6,
                DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND,
            },
            Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS},
        },
    },
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChromaticityPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayPrimaries {
    pub red: ChromaticityPoint,
    pub green: ChromaticityPoint,
    pub blue: ChromaticityPoint,
    pub white_point: ChromaticityPoint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DxgiDisplayInfo {
    pub id: String,
    pub device_name: String,
    pub friendly_name: String,
    pub monitor_device_path: Option<String>,
    pub adapter_name: String,
    pub adapter_vendor_id: u32,
    pub adapter_device_id: u32,
    pub adapter_luid_low: u32,
    pub adapter_luid_high: i32,
    pub source_id: u32,
    pub target_id: u32,
    pub hmonitor: isize,
    pub is_primary: bool,
    pub width: u32,
    pub height: u32,
    pub refresh_rate_hz: f32,
    pub bits_per_color: u32,
    pub color_space: String,
    pub color_space_code: i32,
    pub hdr_supported: bool,
    pub hdr_enabled: bool,
    pub wide_color_enforced: bool,
    pub sdr_white_level_nits: f32,
    pub min_luminance: f32,
    pub max_luminance: f32,
    pub max_full_frame_luminance: f32,
    pub primaries: DisplayPrimaries,
}

#[cfg(windows)]
struct CcdTargetMatch {
    adapter_luid: LUID,
    source_id: u32,
    target_id: u32,
    friendly_name: String,
    monitor_device_path: String,
    hdr_supported: bool,
    hdr_enabled: bool,
    wide_color_enforced: bool,
    sdr_white_level_nits: f32,
}

#[cfg(windows)]
fn utf16_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end]).trim().to_string()
}

#[cfg(windows)]
fn describe_color_space(cs: DXGI_COLOR_SPACE_TYPE) -> String {
    if cs == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
        "HDR10 (ST.2084 PQ / BT.2020 Full)".to_string()
    } else if cs == DXGI_COLOR_SPACE_RGB_STUDIO_G2084_NONE_P2020 {
        "HDR10 (ST.2084 PQ / BT.2020 Studio)".to_string()
    } else if cs == DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709 {
        "scRGB (Linear 16-bit / BT.709)".to_string()
    } else if cs == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 {
        "SDR (sRGB / BT.709 Full)".to_string()
    } else if cs == DXGI_COLOR_SPACE_RGB_STUDIO_G22_NONE_P709 {
        "SDR (sRGB / BT.709 Studio)".to_string()
    } else if cs == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P2020 {
        "WCG (Gamma 2.2 / BT.2020 Full)".to_string()
    } else if cs == DXGI_COLOR_SPACE_RGB_STUDIO_G22_NONE_P2020 {
        "WCG (Gamma 2.2 / BT.2020 Studio)".to_string()
    } else {
        format!("DXGI_COLOR_SPACE({})", cs.0)
    }
}

#[cfg(windows)]
fn query_ccd_target_map() -> AppResult<HashMap<String, CcdTargetMatch>> {
    let mut map = HashMap::new();

    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    let size_status = unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
    };
    if size_status != ERROR_SUCCESS {
        return Err(AppError::DisplayConfig(format!(
            "GetDisplayConfigBufferSizes falhou (código {:?})",
            size_status.0
        )));
    }
    if path_count == 0 {
        return Ok(map);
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

    for path in &paths[..path_count as usize] {
        let mut src_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };

        if unsafe { DisplayConfigGetDeviceInfo(&mut src_name.header) } != 0 {
            continue;
        }
        let gdi_device_name = utf16_to_string(&src_name.viewGdiDeviceName);
        if gdi_device_name.is_empty() {
            continue;
        }

        let mut target_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };

        let (friendly_name, monitor_device_path) =
            if unsafe { DisplayConfigGetDeviceInfo(&mut target_name.header) } == 0 {
                (
                    utf16_to_string(&target_name.monitorFriendlyDeviceName),
                    utf16_to_string(&target_name.monitorDevicePath),
                )
            } else {
                (String::new(), String::new())
            };

        let mut adv_color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                size: std::mem::size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };

        let (hdr_supported, hdr_enabled, wide_color_enforced) =
            if unsafe { DisplayConfigGetDeviceInfo(&mut adv_color.header) } == 0 {
                let bits = unsafe { adv_color.Anonymous.value };
                let supported = (bits & 0x1) != 0;
                let enabled = (bits & 0x2) != 0;
                let wide = (bits & 0x4) != 0;
                (supported, enabled, wide)
            } else {
                (false, false, false)
            };

        let mut sdr_white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                size: std::mem::size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            SDRWhiteLevel: 1000,
        };

        let sdr_white_level_nits =
            if unsafe { DisplayConfigGetDeviceInfo(&mut sdr_white.header) } == 0
                && sdr_white.SDRWhiteLevel > 0
            {
                (sdr_white.SDRWhiteLevel as f32 / 1000.0) * 80.0
            } else {
                80.0
            };

        map.insert(
            gdi_device_name,
            CcdTargetMatch {
                adapter_luid: path.targetInfo.adapterId,
                source_id: path.sourceInfo.id,
                target_id: path.targetInfo.id,
                friendly_name,
                monitor_device_path,
                hdr_supported,
                hdr_enabled,
                wide_color_enforced,
                sdr_white_level_nits,
            },
        );
    }

    Ok(map)
}

#[cfg(windows)]
fn query_current_mode_hz(device_name_wide: &[u16]) -> AppResult<(u32, u32, f32)> {
    let mut devmode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let ok = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(device_name_wide.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut devmode,
        )
    };
    if ok.as_bool() {
        Ok((
            devmode.dmPelsWidth,
            devmode.dmPelsHeight,
            devmode.dmDisplayFrequency as f32,
        ))
    } else {
        Err(AppError::Dxgi(
            "EnumDisplaySettingsW falhou ao consultar modo de vídeo atual".to_string(),
        ))
    }
}

/// Enumera todos os monitores ativos usando DXGI 1.6 (`CreateDXGIFactory1` -> `IDXGIAdapter1` -> `IDXGIOutput6::GetDesc1`)
/// enriquecidos com informações CCD (LUID, SourceId, TargetId, estado HDR e caminho para correlação EDID).
#[cfg(windows)]
pub fn probe_dxgi_displays() -> AppResult<Vec<DxgiDisplayInfo>> {
    let ccd_map = query_ccd_target_map().unwrap_or_default();
    let mut results = Vec::new();

    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()
            .map_err(|e| AppError::Dxgi(format!("CreateDXGIFactory1 falhou: {e}")))?;

        let mut adapter_index = 0u32;
        loop {
            let adapter: IDXGIAdapter1 = match factory.EnumAdapters1(adapter_index) {
                Ok(a) => a,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(e) => {
                    return Err(AppError::Dxgi(format!(
                        "EnumAdapters1({adapter_index}) falhou: {e}"
                    )))
                }
            };
            adapter_index += 1;

            let adapter_desc = adapter
                .GetDesc1()
                .map_err(|e| AppError::Dxgi(format!("IDXGIAdapter1::GetDesc1 falhou: {e}")))?;

            if (adapter_desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }

            let adapter_name = utf16_to_string(&adapter_desc.Description);

            let mut output_index = 0u32;
            loop {
                let output = match adapter.EnumOutputs(output_index) {
                    Ok(o) => o,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(e) => {
                        return Err(AppError::Dxgi(format!(
                            "EnumOutputs({output_index}) falhou: {e}"
                        )))
                    }
                };
                output_index += 1;

                let output6: IDXGIOutput6 = output
                    .cast()
                    .map_err(|e| AppError::Dxgi(format!("Cast para IDXGIOutput6 falhou: {e}")))?;

                let desc1 = output6
                    .GetDesc1()
                    .map_err(|e| AppError::Dxgi(format!("IDXGIOutput6::GetDesc1 falhou: {e}")))?;

                if !desc1.AttachedToDesktop.as_bool() {
                    continue;
                }

                let device_name = utf16_to_string(&desc1.DeviceName);
                let rect = desc1.DesktopCoordinates;
                let rect_w = (rect.right - rect.left).unsigned_abs();
                let rect_h = (rect.bottom - rect.top).unsigned_abs();
                let is_primary = rect.left == 0 && rect.top == 0;

                let (width, height, refresh_rate_hz) =
                    query_current_mode_hz(&desc1.DeviceName).unwrap_or((rect_w, rect_h, 60.0));

                let ccd = ccd_map.get(&device_name);

                let is_dxgi_hdr = desc1.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
                    || desc1.ColorSpace == DXGI_COLOR_SPACE_RGB_STUDIO_G2084_NONE_P2020
                    || desc1.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709;

                let (
                    adapter_luid_low,
                    adapter_luid_high,
                    source_id,
                    target_id,
                    friendly_name,
                    monitor_device_path,
                    hdr_supported,
                    hdr_enabled,
                    wide_color_enforced,
                    sdr_white_level_nits,
                ) = if let Some(c) = ccd {
                    (
                        c.adapter_luid.LowPart,
                        c.adapter_luid.HighPart,
                        c.source_id,
                        c.target_id,
                        if c.friendly_name.is_empty() {
                            device_name.clone()
                        } else {
                            c.friendly_name.clone()
                        },
                        if c.monitor_device_path.is_empty() {
                            None
                        } else {
                            Some(c.monitor_device_path.clone())
                        },
                        c.hdr_supported || is_dxgi_hdr,
                        c.hdr_enabled || is_dxgi_hdr,
                        c.wide_color_enforced,
                        c.sdr_white_level_nits,
                    )
                } else {
                    (
                        adapter_desc.AdapterLuid.LowPart,
                        adapter_desc.AdapterLuid.HighPart,
                        output_index - 1,
                        output_index - 1,
                        device_name.clone(),
                        None,
                        is_dxgi_hdr,
                        is_dxgi_hdr,
                        false,
                        80.0,
                    )
                };

                let id = format!(
                    "{:08x}{:08x}-{}",
                    adapter_luid_high as u32, adapter_luid_low, target_id
                );

                results.push(DxgiDisplayInfo {
                    id,
                    device_name,
                    friendly_name,
                    monitor_device_path,
                    adapter_name: adapter_name.clone(),
                    adapter_vendor_id: adapter_desc.VendorId,
                    adapter_device_id: adapter_desc.DeviceId,
                    adapter_luid_low,
                    adapter_luid_high,
                    source_id,
                    target_id,
                    hmonitor: desc1.Monitor.0 as isize,
                    is_primary,
                    width,
                    height,
                    refresh_rate_hz,
                    bits_per_color: desc1.BitsPerColor,
                    color_space: describe_color_space(desc1.ColorSpace),
                    color_space_code: desc1.ColorSpace.0,
                    hdr_supported,
                    hdr_enabled,
                    wide_color_enforced,
                    sdr_white_level_nits,
                    min_luminance: desc1.MinLuminance,
                    max_luminance: desc1.MaxLuminance,
                    max_full_frame_luminance: desc1.MaxFullFrameLuminance,
                    primaries: DisplayPrimaries {
                        red: ChromaticityPoint {
                            x: desc1.RedPrimary[0],
                            y: desc1.RedPrimary[1],
                        },
                        green: ChromaticityPoint {
                            x: desc1.GreenPrimary[0],
                            y: desc1.GreenPrimary[1],
                        },
                        blue: ChromaticityPoint {
                            x: desc1.BluePrimary[0],
                            y: desc1.BluePrimary[1],
                        },
                        white_point: ChromaticityPoint {
                            x: desc1.WhitePoint[0],
                            y: desc1.WhitePoint[1],
                        },
                    },
                });
            }
        }
    }

    results.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then(a.device_name.cmp(&b.device_name))
    });

    Ok(results)
}

#[cfg(not(windows))]
pub fn probe_dxgi_displays() -> AppResult<Vec<DxgiDisplayInfo>> {
    Err(AppError::Dxgi(
        "DXGI está disponível apenas no Windows 11/10.".to_string(),
    ))
}
