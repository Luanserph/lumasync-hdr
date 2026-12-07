use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[cfg(windows)]
use windows::Win32::{
    Devices::Display::{
        DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature,
        MC_VCP_CODE_TYPE, PHYSICAL_MONITOR,
    },
    Foundation::HANDLE,
    Graphics::Gdi::HMONITOR,
};

pub const VCP_BRIGHTNESS: u8 = 0x10;
pub const VCP_CONTRAST: u8 = 0x12;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VcpValue {
    /// Valor normalizado na escala 0..=100% (escalado proporcionalmente a partir de `raw_max`).
    pub current: u32,
    pub max: u32,
    pub raw_current: u32,
    pub raw_max: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DdcState {
    pub supported: bool,
    pub locked_in_hdr: bool,
    /// `true` quando HDR está ativo e o brilho OSD é gerenciado pelo firmware do monitor
    /// (leitura ausente ou inválida `<= 1%` em HDR).
    pub osd_brightness_locked_by_hdr: bool,
    pub physical_monitor_name: Option<String>,
    pub brightness: Option<VcpValue>,
    pub contrast: Option<VcpValue>,
    pub message: String,
}

/// Normaliza uma leitura VCP bruta `(raw_current, raw_max)` para percentual `0..=100`,
/// evitando distorções quando monitores reportam `max_value != 100` (ex.: 10000 ou 65535).
pub fn normalize_vcp_percent(raw_current: u32, raw_max: u32) -> Option<u32> {
    if raw_max == 0 {
        return None;
    }
    if raw_max == 100 {
        return Some(raw_current.min(100));
    }
    let ratio = (raw_current as f64) / (raw_max as f64);
    Some((ratio * 100.0).round().clamp(0.0, 100.0) as u32)
}

/// Converte um percentual `0..=100` para a escala nativa `0..=raw_max` do monitor.
pub fn scale_percent_to_raw_vcp(percent: u32, raw_max: u32) -> u32 {
    let p = percent.min(100);
    if raw_max == 0 || raw_max == 100 {
        return p;
    }
    (((p as f64) / 100.0) * (raw_max as f64))
        .round()
        .clamp(0.0, raw_max as f64) as u32
}

/// Guard RAII que garante `DestroyPhysicalMonitors` ao sair de escopo.
#[cfg(windows)]
struct PhysicalMonitorsGuard {
    monitors: Vec<PHYSICAL_MONITOR>,
}

#[cfg(windows)]
impl PhysicalMonitorsGuard {
    fn from_hmonitor(hmonitor_raw: isize) -> AppResult<Self> {
        if hmonitor_raw == 0 {
            return Err(AppError::Ddc("HMONITOR inválido (nulo)".to_string()));
        }
        let hmonitor = HMONITOR(hmonitor_raw as *mut core::ffi::c_void);
        let mut count = 0u32;
        unsafe {
            GetNumberOfPhysicalMonitorsFromHMONITOR(hmonitor, &mut count).map_err(|e| {
                AppError::Ddc(format!(
                    "GetNumberOfPhysicalMonitorsFromHMONITOR falhou: {e}"
                ))
            })?;
        }

        if count == 0 {
            return Err(AppError::Ddc(
                "Nenhum monitor físico associado ao HMONITOR".to_string(),
            ));
        }

        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        unsafe {
            GetPhysicalMonitorsFromHMONITOR(hmonitor, &mut monitors)
                .map_err(|e| AppError::Ddc(format!("GetPhysicalMonitorsFromHMONITOR falhou: {e}")))?;
        }

        Ok(Self { monitors })
    }

    fn primary_handle(&self) -> AppResult<HANDLE> {
        self.monitors
            .first()
            .map(|m| m.hPhysicalMonitor)
            .ok_or_else(|| AppError::Ddc("Handle de monitor físico indisponível".to_string()))
    }

    fn primary_description(&self) -> Option<String> {
        self.monitors.first().map(|m| {
            let desc = m.szPhysicalMonitorDescription;
            let end = desc.iter().position(|&c| c == 0).unwrap_or(desc.len());
            String::from_utf16_lossy(&desc[..end]).trim().to_string()
        })
    }
}

#[cfg(windows)]
impl Drop for PhysicalMonitorsGuard {
    fn drop(&mut self) {
        if !self.monitors.is_empty() {
            unsafe {
                let _ = DestroyPhysicalMonitors(&self.monitors);
            }
        }
    }
}

#[cfg(windows)]
fn read_vcp(handle: HANDLE, code: u8) -> AppResult<VcpValue> {
    let mut vcp_type = MC_VCP_CODE_TYPE::default();
    let mut raw_current = 0u32;
    let mut raw_max = 0u32;
    let ok = unsafe {
        GetVCPFeatureAndVCPFeatureReply(
            handle,
            code,
            Some(&mut vcp_type),
            &mut raw_current,
            Some(&mut raw_max),
        )
    };
    if ok == 0 {
        return Err(AppError::Ddc(format!(
            "GetVCPFeatureAndVCPFeatureReply(0x{code:02X}) não respondeu"
        )));
    }
    let percent = normalize_vcp_percent(raw_current, raw_max).ok_or_else(|| {
        AppError::Ddc(format!(
            "VCP 0x{code:02X} retornou max_value inválido (0)"
        ))
    })?;

    Ok(VcpValue {
        current: percent,
        max: 100,
        raw_current,
        raw_max,
    })
}

/// Lê brilho (VCP 0x10) e contraste (VCP 0x12) via `dxva2.dll` (somente leitura segura),
/// escalando proporcionalmente por `max_value` e ignorando leituras inválidas (`<= 1`) em HDR.
#[cfg(windows)]
pub fn read_ddc_state(hmonitor_raw: isize, hdr_enabled: bool) -> DdcState {
    let guard = match PhysicalMonitorsGuard::from_hmonitor(hmonitor_raw) {
        Ok(g) => g,
        Err(err) => {
            return DdcState {
                supported: false,
                locked_in_hdr: hdr_enabled,
                osd_brightness_locked_by_hdr: hdr_enabled,
                physical_monitor_name: None,
                brightness: None,
                contrast: None,
                message: if hdr_enabled {
                    format!("DDC/CI indisponível em modo HDR (firmware bloqueado): {err}")
                } else {
                    format!("DDC/CI indisponível para este monitor: {err}")
                },
            };
        }
    };

    let phys_name = guard.primary_description();
    let handle = match guard.primary_handle() {
        Ok(h) => h,
        Err(err) => {
            return DdcState {
                supported: false,
                locked_in_hdr: hdr_enabled,
                osd_brightness_locked_by_hdr: hdr_enabled,
                physical_monitor_name: phys_name,
                brightness: None,
                contrast: None,
                message: err.to_string(),
            };
        }
    };

    let raw_brightness = read_vcp(handle, VCP_BRIGHTNESS).ok();
    let contrast = read_vcp(handle, VCP_CONTRAST).ok();

    // Em modo HDR, ignora leituras inválidas (<= 1%) e trata o brilho OSD como gerenciado pelo firmware HDR
    let brightness = if hdr_enabled {
        raw_brightness.filter(|v| v.current > 1)
    } else {
        raw_brightness
    };
    let osd_brightness_locked_by_hdr = hdr_enabled;

    if brightness.is_none() && contrast.is_none() {
        DdcState {
            supported: false,
            locked_in_hdr: hdr_enabled,
            osd_brightness_locked_by_hdr,
            physical_monitor_name: phys_name,
            brightness: None,
            contrast: None,
            message: if hdr_enabled {
                "Brilho OSD gerenciado pelo firmware HDR do monitor. Calibração via perfil MHC2 continua operando normalmente."
                    .to_string()
            } else {
                "Monitor não respondeu aos comandos DDC/CI. Verifique se DDC/CI está habilitado no menu OSD."
                    .to_string()
            },
        }
    } else {
        DdcState {
            supported: true,
            locked_in_hdr: false,
            osd_brightness_locked_by_hdr,
            physical_monitor_name: phys_name,
            brightness,
            contrast,
            message: if hdr_enabled {
                "Brilho OSD gerenciado pelo firmware HDR do monitor (leitura segura via dxva2.dll)."
                    .to_string()
            } else {
                "DDC/CI ativo via dxva2.dll (VCP 0x10 / 0x12 escalado por max_value).".to_string()
            },
        }
    }
}

/// Lê apenas o brilho OSD normalizado (0..=100%) de forma segura via `GetVCPFeatureAndVCPFeatureReply`.
#[cfg(windows)]
pub fn read_vcp_brightness(hmonitor_raw: isize, hdr_enabled: bool) -> AppResult<u32> {
    let guard = PhysicalMonitorsGuard::from_hmonitor(hmonitor_raw)?;
    let handle = guard.primary_handle()?;
    let val = read_vcp(handle, VCP_BRIGHTNESS)?;
    if hdr_enabled && val.current <= 1 {
        return Err(AppError::Ddc(
            "Leitura VCP 0x10 inválida (<= 1%) em modo HDR ignorada".to_string(),
        ));
    }
    Ok(val.current)
}

/// Ajuste manual solicitado explicitamente pelo usuário na UI em modo SDR,
/// escalando o percentual `0..=100` para o `max_value` nativo do monitor.
#[cfg(windows)]
pub fn set_vcp_feature(
    hmonitor_raw: isize,
    vcp_code: u8,
    percent_value: u32,
    hdr_enabled: bool,
) -> AppResult<()> {
    if hdr_enabled && vcp_code == VCP_BRIGHTNESS {
        return Err(AppError::Ddc(
            "Brilho OSD é gerenciado pelo firmware HDR do monitor; ajuste DDC bloqueado em modo HDR."
                .to_string(),
        ));
    }

    let guard = PhysicalMonitorsGuard::from_hmonitor(hmonitor_raw)?;
    let handle = guard.primary_handle()?;

    let current_vcp = read_vcp(handle, vcp_code)?;
    let scaled_raw = scale_percent_to_raw_vcp(percent_value, current_vcp.raw_max);

    let ok = unsafe { SetVCPFeature(handle, vcp_code, scaled_raw) };
    if ok != 0 {
        Ok(())
    } else {
        Err(AppError::Ddc(format!(
            "SetVCPFeature(0x{vcp_code:02X}, {scaled_raw} / max {}) falhou no hardware.",
            current_vcp.raw_max
        )))
    }
}

#[cfg(not(windows))]
pub fn read_ddc_state(_hmonitor_raw: isize, hdr_enabled: bool) -> DdcState {
    DdcState {
        supported: false,
        locked_in_hdr: hdr_enabled,
        osd_brightness_locked_by_hdr: hdr_enabled,
        physical_monitor_name: None,
        brightness: None,
        contrast: None,
        message: "DDC/CI via dxva2.dll disponível apenas no Windows.".to_string(),
    }
}

#[cfg(not(windows))]
pub fn read_vcp_brightness(_hmonitor_raw: isize, _hdr_enabled: bool) -> AppResult<u32> {
    Err(AppError::Ddc(
        "DDC/CI via dxva2.dll disponível apenas no Windows.".to_string(),
    ))
}

#[cfg(not(windows))]
pub fn set_vcp_feature(
    _hmonitor_raw: isize,
    _vcp_code: u8,
    _percent_value: u32,
    _hdr_enabled: bool,
) -> AppResult<()> {
    Err(AppError::Ddc(
        "DDC/CI via dxva2.dll disponível apenas no Windows.".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_non_100_vcp_max_values_proportionally() {
        assert_eq!(normalize_vcp_percent(50, 100), Some(50));
        assert_eq!(normalize_vcp_percent(5000, 10000), Some(50));
        assert_eq!(normalize_vcp_percent(100, 10000), Some(1));
        assert_eq!(normalize_vcp_percent(32768, 65535), Some(50));
        assert_eq!(normalize_vcp_percent(10, 0), None);

        assert_eq!(scale_percent_to_raw_vcp(50, 10000), 5000);
        assert_eq!(scale_percent_to_raw_vcp(100, 10000), 10000);
        assert_eq!(scale_percent_to_raw_vcp(75, 100), 75);
    }
}
