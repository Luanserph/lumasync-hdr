use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::calibration::solver::CalibrationParameters;
use crate::error::AppResult;

/// Verifica se um nome de perfil ICC pertence ao LumaSync (`LumaSync_*`).
pub fn is_lumasync_profile(profile_name: &str) -> bool {
    profile_name
        .trim()
        .to_ascii_lowercase()
        .starts_with("lumasync_")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    /// Últimos parâmetros calibrados aplicados (usados pelo Driver Guard e System Tray).
    #[serde(default)]
    pub last_applied_params: Option<CalibrationParameters>,
    #[serde(default)]
    pub hdr_brightness_managed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameProfile {
    pub id: String,
    pub name: String,
    pub exe_name: String,
    #[serde(default)]
    pub exe_path: Option<String>,
    #[serde(default = "default_true")]
    pub auto_enable_hdr: bool,
    #[serde(default = "default_true")]
    pub revert_hdr_on_exit: bool,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub edid_id: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    pub params: CalibrationParameters,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemPreferences {
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default = "default_true")]
    pub driver_guard_enabled: bool,
}

impl Default for SystemPreferences {
    fn default() -> Self {
        Self {
            minimize_to_tray: true,
            driver_guard_enabled: true,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppPersistentState {
    pub schema_version: u32,
    #[serde(default)]
    pub displays: HashMap<String, DisplayBackupState>,
    #[serde(default)]
    pub games: Vec<GameProfile>,
    #[serde(default)]
    pub custom_presets: Vec<SavedPreset>,
    #[serde(default)]
    pub preferences: SystemPreferences,
}

impl AppPersistentState {
    pub fn load_from_path(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|txt| serde_json::from_str::<Self>(&txt).ok())
            .unwrap_or_else(|| Self {
                schema_version: 3,
                displays: HashMap::new(),
                games: Vec::new(),
                custom_presets: Vec::new(),
                preferences: SystemPreferences::default(),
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
        applied_params: Option<CalibrationParameters>,
    ) -> DisplayBackupState {
        let sanitized_observed = observed_active_hdr_profile
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !is_lumasync_profile(s));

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
                last_applied_params: None,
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
        if applied_params.is_some() {
            entry.last_applied_params = applied_params;
        }
        entry.hdr_brightness_managed = false;

        entry.clone()
    }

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

    pub fn upsert_game(&mut self, game: GameProfile) {
        if let Some(existing) = self
            .games
            .iter_mut()
            .find(|g| g.id == game.id || g.exe_name.eq_ignore_ascii_case(&game.exe_name))
        {
            *existing = game;
        } else {
            self.games.push(game);
        }
    }

    pub fn remove_game(&mut self, game_id: &str) -> bool {
        let before = self.games.len();
        self.games.retain(|g| g.id != game_id);
        self.games.len() != before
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
            schema_version: 3,
            ..Default::default()
        };

        let first = state.record_calibration(
            "disp-1",
            None,
            Some(42),
            "LumaSync_SAM70E5_390nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM70E5_390nits.icm".to_string(),
            None,
        );
        assert_eq!(first.original_hdr_profile, None);
        assert_eq!(first.original_osd_brightness, Some(42));

        let second = state.record_calibration(
            "disp-1",
            Some("LumaSync_SAM70E5_390nits.icm".to_string()),
            Some(80),
            "LumaSync_SAM70E5_410nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM70E5_410nits.icm".to_string(),
            None,
        );
        assert_eq!(second.original_hdr_profile, None);
        assert_eq!(second.original_osd_brightness, Some(42));
    }

    #[test]
    fn rejects_osd_brightness_le_5() {
        let mut state = AppPersistentState {
            schema_version: 3,
            ..Default::default()
        };

        for bad in [0u32, 1, 2, 5] {
            let rec = state.record_calibration(
                "disp-bad-osd",
                None,
                Some(bad),
                "LumaSync_SAM7489_390nits.icm".to_string(),
                r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM7489_390nits.icm".to_string(),
                None,
            );
            assert_eq!(rec.original_osd_brightness, None);
        }

        let valid = state.record_calibration(
            "disp-bad-osd",
            None,
            Some(6),
            "LumaSync_SAM7489_390nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM7489_390nits.icm".to_string(),
            None,
        );
        assert_eq!(valid.original_osd_brightness, Some(6));
    }

    #[test]
    fn ignores_lumasync_profile_even_on_fresh_state() {
        let mut state = AppPersistentState {
            schema_version: 3,
            ..Default::default()
        };

        let rec = state.record_calibration(
            "disp-2",
            Some("LumaSync_Old_600nits.icm".to_string()),
            Some(55),
            "LumaSync_New_600nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_New_600nits.icm".to_string(),
            None,
        );
        assert_eq!(rec.original_hdr_profile, None);
        assert_eq!(rec.original_osd_brightness, Some(55));
    }

    #[test]
    fn preserves_custom_original_oem_profile_across_recalibrations() {
        let mut state = AppPersistentState {
            schema_version: 3,
            ..Default::default()
        };

        let _ = state.record_calibration(
            "disp-3",
            Some("Samsung_OEM_HDR.icm".to_string()),
            Some(60),
            "LumaSync_SAM7023_600nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM7023_600nits.icm".to_string(),
            None,
        );

        let second = state.record_calibration(
            "disp-3",
            Some("LumaSync_SAM7023_600nits.icm".to_string()),
            Some(90),
            "LumaSync_SAM7023_620nits.icm".to_string(),
            r"C:\Windows\System32\spool\drivers\color\LumaSync_SAM7023_620nits.icm".to_string(),
            None,
        );
        assert_eq!(
            second.original_hdr_profile.as_deref(),
            Some("Samsung_OEM_HDR.icm")
        );
        assert_eq!(second.original_osd_brightness, Some(60));
    }
}
