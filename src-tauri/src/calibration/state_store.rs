use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::AppResult;

/// Verifica se um nome de perfil ICC pertence ao LumaSync (`LumaSync_*`).
pub fn is_lumasync_profile(profile_name: &str) -> bool {
    profile_name
        .trim()
        .to_ascii_lowercase()
        .starts_with("lumasync_")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplayBackupState {
    pub display_id: String,
    /// Perfil HDR original anterior ao LumaSync (`None` = padrão de fábrica do Windows).
    /// NUNCA é sobrescrito com um perfil `LumaSync_*`.
    pub original_hdr_profile: Option<String>,
    /// Brilho OSD original (somente gravado se leitura válida > 5%).
    pub original_osd_brightness: Option<u32>,
    /// Último perfil `.icm` instalado pelo LumaSync neste monitor.
    pub installed_profile_name: Option<String>,
    pub installed_profile_path: Option<String>,
    #[serde(default)]
    pub hdr_brightness_managed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppPersistentState {
    pub schema_version: u32,
    pub displays: HashMap<String, DisplayBackupState>,
}

impl AppPersistentState {
    pub fn load_from_path(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|txt| serde_json::from_str::<Self>(&txt).ok())
            .unwrap_or_else(|| Self {
                schema_version: 2,
                displays: HashMap::new(),
            })
    }

    pub fn save_to_path(&self, path: &Path) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Garante a captura protegida do snapshot original durante uma calibração.
    /// Regras rígidas:
    /// - NUNCA sobrescreve `original_hdr_profile` se já existir um registro protegido
    ///   nem grava qualquer nome que comece com `LumaSync_`.
    /// - NUNCA grava `original_osd_brightness` se o valor lido for `<= 5`.
    pub fn record_calibration(
        &mut self,
        display_id: &str,
        observed_active_hdr_profile: Option<String>,
        observed_osd_brightness: Option<u32>,
        installed_profile_name: String,
        installed_profile_path: String,
    ) -> DisplayBackupState {
        let sanitized_observed = observed_active_hdr_profile
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !is_lumasync_profile(s));

        // Nunca grava brilho OSD se leitura for <= 5%
        let valid_osd = observed_osd_brightness
            .filter(|&b| b > 5)
            .map(|b| b.min(100));

        let entry = self
            .displays
            .entry(display_id.to_string())
            .or_insert_with(|| DisplayBackupState {
                display_id: display_id.to_string(),
                original_hdr_profile: sanitized_observed.clone(),
                original_osd_brightness: valid_osd,
                installed_profile_name: None,
                installed_profile_path: None,
                hdr_brightness_managed: false,
            });

        if entry.original_hdr_profile.is_none()
            && entry.installed_profile_name.is_none()
            && sanitized_observed.is_some()
        {
            entry.original_hdr_profile = sanitized_observed;
        }

        if entry.original_osd_brightness.is_none() {
            if let Some(b) = valid_osd {
                entry.original_osd_brightness = Some(b);
            }
        }

        entry.installed_profile_name = Some(installed_profile_name);
        entry.installed_profile_path = Some(installed_profile_path);
        entry.hdr_brightness_managed = false;

        entry.clone()
    }

    /// Atualiza o brilho OSD de referência quando o usuário ajusta manualmente em modo SDR (> 5%).
    pub fn update_sdr_osd_brightness(&mut self, display_id: &str, brightness: u32) {
        if brightness <= 5 {
            return;
        }
        if let Some(entry) = self.displays.get_mut(display_id) {
            entry.original_osd_brightness = Some(brightness.min(100));
        }
    }

    pub fn get(&self, display_id: &str) -> Option<&DisplayBackupState> {
        self.displays.get(display_id)
    }

    pub fn clear_after_restore(&mut self, display_id: &str) -> Option<DisplayBackupState> {
        self.displays.remove(display_id)
    }
}

pub fn default_state_file_path(app_data_dir: Option<PathBuf>) -> PathBuf {
    let base = app_data_dir.unwrap_or_else(|| {
        std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("com.lumasync.hdr")
    });
    base.join("app_state.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_overwrites_factory_backup_with_lumasync_profile() {
        let mut state = AppPersistentState {
            schema_version: 2,
            displays: HashMap::new(),
        };

        let first = state.record_calibration(
            "disp-1",
            None,
            Some(42),
            "LumaSync_SAM70E5_390nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM70E5_390nits.icm".to_string(),
        );
        assert_eq!(first.original_hdr_profile, None);
        assert_eq!(first.original_osd_brightness, Some(42));

        let second = state.record_calibration(
            "disp-1",
            Some("LumaSync_SAM70E5_390nits.icm".to_string()),
            Some(80),
            "LumaSync_SAM70E5_410nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM70E5_410nits.icm".to_string(),
        );
        assert_eq!(second.original_hdr_profile, None);
        assert_eq!(second.original_osd_brightness, Some(42));
    }

    #[test]
    fn rejects_osd_brightness_le_5() {
        let mut state = AppPersistentState {
            schema_version: 2,
            displays: HashMap::new(),
        };

        for bad in [0u32, 1, 2, 5] {
            let rec = state.record_calibration(
                "disp-bad-osd",
                None,
                Some(bad),
                "LumaSync_SAM7489_390nits.icm".to_string(),
                r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM7489_390nits.icm".to_string(),
            );
            assert_eq!(rec.original_osd_brightness, None, "Valor {bad} não pode ser gravado");
        }

        let valid = state.record_calibration(
            "disp-bad-osd",
            None,
            Some(6),
            "LumaSync_SAM7489_390nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM7489_390nits.icm".to_string(),
        );
        assert_eq!(valid.original_osd_brightness, Some(6));
    }

    #[test]
    fn ignores_lumasync_profile_even_on_fresh_state() {
        let mut state = AppPersistentState {
            schema_version: 2,
            displays: HashMap::new(),
        };

        let rec = state.record_calibration(
            "disp-2",
            Some("LumaSync_Old_600nits.icm".to_string()),
            Some(55),
            "LumaSync_New_600nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_New_600nits.icm".to_string(),
        );
        assert_eq!(rec.original_hdr_profile, None);
        assert_eq!(rec.original_osd_brightness, Some(55));
    }

    #[test]
    fn preserves_custom_original_oem_profile_across_recalibrations() {
        let mut state = AppPersistentState {
            schema_version: 2,
            displays: HashMap::new(),
        };

        let _ = state.record_calibration(
            "disp-3",
            Some("Samsung_OEM_HDR.icm".to_string()),
            Some(60),
            "LumaSync_SAM7023_600nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM7023_600nits.icm".to_string(),
        );

        let second = state.record_calibration(
            "disp-3",
            Some("LumaSync_SAM7023_600nits.icm".to_string()),
            Some(90),
            "LumaSync_SAM7023_620nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM7023_620nits.icm".to_string(),
        );
        assert_eq!(
            second.original_hdr_profile.as_deref(),
            Some("Samsung_OEM_HDR.icm")
        );
        assert_eq!(second.original_osd_brightness, Some(60));
    }
}
