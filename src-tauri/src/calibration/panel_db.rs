use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::AppResult;

const EMBEDDED_PANELS_JSON: &str = include_str!("../../resources/panels.json");

fn default_dci_p3() -> f64 {
    90.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelPreset {
    pub edid_id: String,
    #[serde(default)]
    pub edid_aliases: Vec<String>,
    #[serde(default)]
    pub name_patterns: Vec<String>,
    pub brand: String,
    pub model: String,
    pub panel_type: String,
    pub real_min_nits: f64,
    pub real_max_nits: f64,
    pub real_max_full_frame_nits: f64,
    #[serde(default = "default_dci_p3")]
    pub dci_p3_coverage: f64,
    pub recommended_saturation_boost: f64,
    pub recommended_sdr_brightness: f64,
    pub native_gamut: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelDatabaseFile {
    pub schema_version: String,
    pub panels: Vec<PanelPreset>,
}

#[derive(Debug, Clone)]
pub struct PanelDatabase {
    pub schema_version: String,
    pub panels: Vec<PanelPreset>,
}

impl PanelDatabase {
    /// Carrega o banco de painéis do arquivo externo (se disponível) ou do recurso embutido no binário.
    pub fn load(external_path: Option<&Path>) -> AppResult<Self> {
        if let Some(path) = external_path {
            if path.exists() {
                if let Ok(content) = std::fs::read_to_string(path) {
                    if let Ok(parsed) = serde_json::from_str::<PanelDatabaseFile>(&content) {
                        return Ok(Self {
                            schema_version: parsed.schema_version,
                            panels: parsed.panels,
                        });
                    }
                }
            }
        }

        let parsed: PanelDatabaseFile = serde_json::from_str(EMBEDDED_PANELS_JSON)?;
        Ok(Self {
            schema_version: parsed.schema_version,
            panels: parsed.panels,
        })
    }

    /// Busca primeiro por `edid_id` exato ou aliases, depois por padrão no nome EDID / Friendly Name.
    pub fn find_match(
        &self,
        edid_id: Option<&str>,
        monitor_name: Option<&str>,
        friendly_name: Option<&str>,
    ) -> Option<(&PanelPreset, bool)> {
        if let Some(id) = edid_id {
            let id_upper = id.to_ascii_uppercase();
            if let Some(panel) = self.panels.iter().find(|p| {
                p.edid_id.eq_ignore_ascii_case(&id_upper)
                    || p.edid_aliases
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(&id_upper))
            }) {
                return Some((panel, true));
            }
        }

        let candidates: Vec<String> = [monitor_name, friendly_name]
            .into_iter()
            .flatten()
            .map(|s| s.to_ascii_lowercase())
            .collect();

        for panel in &self.panels {
            for pattern in &panel.name_patterns {
                let pat = pattern.to_ascii_lowercase();
                if candidates.iter().any(|c| c.contains(&pat)) {
                    return Some((panel, false));
                }
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_panel_db_and_matches_odyssey_and_alienware() {
        let db = PanelDatabase::load(None).expect("panels.json embutido deve carregar");
        assert!(db.panels.len() >= 10);

        let (sam, exact) = db
            .find_match(Some("SAM7023"), Some("Odyssey G7"), None)
            .expect("SAM7023 deve existir");
        assert!(exact);
        assert_eq!(sam.brand, "Samsung");
        assert!((sam.real_max_nits - 600.0).abs() < 1.0);

        let (aw, exact_alias) = db
            .find_match(Some("DELA1D4"), Some("AW3423DW"), None)
            .expect("Alias DELA1D4 deve casar com Alienware OLED");
        assert!(exact_alias);
        assert_eq!(aw.brand, "Alienware");
        assert!(aw.real_min_nits < 0.001);

        let (lg, exact_pat) = db
            .find_match(Some("UNK0000"), Some("LG 27GP850-B"), None)
            .expect("Pattern 27GP850 deve casar por nome");
        assert!(!exact_pat);
        assert_eq!(lg.brand, "LG");
    }
}
