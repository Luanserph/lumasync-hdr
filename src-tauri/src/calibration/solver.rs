use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::calibration::panel_db::{PanelDatabase, PanelPreset};
use crate::display::dxgi_probe::{DisplayPrimaries, DxgiDisplayInfo};
use crate::display::edid_parser::EdidInfo;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MatchSource {
    ExactEdid,
    ModelPattern,
    EdidHeuristic,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SolverNoteCode {
    PresetHardwareProfile,
    EdidPeakDivergence,
    EdidSuspiciousPeakClamped,
    HeuristicEdidFallback,
    OledBlackFloorDetected,
    GamutSaturationCapped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SolverNote {
    pub code: SolverNoteCode,
    #[serde(default)]
    pub params: HashMap<String, Value>,
}

impl SolverNote {
    pub fn new(code: SolverNoteCode, entries: Vec<(&str, Value)>) -> Self {
        let mut params = HashMap::new();
        for (k, v) in entries {
            params.insert(k.to_string(), v);
        }
        Self { code, params }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationParameters {
    pub min_nits: f64,
    pub max_nits: f64,
    pub max_full_frame_nits: f64,
    /// Ganho cromático / saturação HDR (0.0 a 100.0%)
    pub saturation_boost: f64,
    /// Brilho de conteúdo SDR em nits (80 a 480 nits)
    pub sdr_content_brightness: f64,
    /// Correção de curva sRGB-piecewise -> Gamma 2.2 para conteúdo SDR em modo HDR
    pub sdr_gamma_fix: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SolverReport {
    pub match_source: MatchSource,
    pub matched_model: String,
    pub panel_type: String,
    pub native_gamut: String,
    pub dci_p3_coverage: f64,
    pub edid_reported_peak_nits: Option<f64>,
    pub dxgi_reported_peak_nits: f64,
    pub real_peak_nits: f64,
    pub edid_delta_nits: Option<f64>,
    pub recommended: CalibrationParameters,
    pub structured_notes: Vec<SolverNote>,
}

/// Calcula o limite máximo seguro de saturação automática proporcional à cobertura DCI-P3 do painel.
pub fn compute_auto_saturation_boost(
    dci_p3_coverage: f64,
    is_oled: bool,
    preset_hint: Option<f64>,
) -> f64 {
    let normalized = ((dci_p3_coverage - 72.0).clamp(0.0, 28.0)) / 28.0;
    let gamut_cap = if is_oled {
        (6.0 + normalized * 6.0).round()
    } else {
        (6.0 + normalized * 14.0).round()
    };

    match preset_hint {
        Some(hint) => hint.clamp(0.0, gamut_cap),
        None => gamut_cap,
    }
}

/// Estima a cobertura aproximada de DCI-P3 (em %) a partir da área do triângulo CIE 1931 das primárias reais.
pub fn estimate_dci_p3_coverage(primaries: &DisplayPrimaries) -> f64 {
    let rx = primaries.red.x as f64;
    let ry = primaries.red.y as f64;
    let gx = primaries.green.x as f64;
    let gy = primaries.green.y as f64;
    let bx = primaries.blue.x as f64;
    let by = primaries.blue.y as f64;

    if rx <= 0.5 || gy <= 0.45 || bx <= 0.05 {
        return 85.0;
    }

    let area = 0.5 * ((rx * (gy - by)) + (gx * (by - ry)) + (bx * (ry - gy))).abs();
    const DCI_P3_AREA: f64 = 0.1518;
    ((area / DCI_P3_AREA) * 100.0).clamp(72.0, 100.0)
}

fn clamp_params(mut params: CalibrationParameters) -> CalibrationParameters {
    params.min_nits = params.min_nits.clamp(0.0, 5.0);
    params.max_nits = params.max_nits.clamp(120.0, 10000.0);
    params.max_full_frame_nits = params.max_full_frame_nits.clamp(80.0, params.max_nits);
    params.saturation_boost = params.saturation_boost.clamp(0.0, 100.0);
    params.sdr_content_brightness = params.sdr_content_brightness.clamp(80.0, 480.0);
    params
}

/// Combina os dados reais do banco de painéis, bloco CTA-861 do EDID e telemetria DXGI
/// para calcular os parâmetros ótimos de calibração MHC2 com notas estruturadas traduzíveis.
pub fn solve_calibration(
    dxgi: &DxgiDisplayInfo,
    edid: Option<&EdidInfo>,
    db: &PanelDatabase,
) -> SolverReport {
    let edid_id = edid.map(|e| e.edid_id.as_str());
    let edid_name = edid.and_then(|e| e.monitor_name.as_deref());
    let edid_hdr = edid.and_then(|e| e.hdr_static_metadata.as_ref());

    let edid_reported_peak = edid_hdr.and_then(|h| h.max_luminance_nits);
    let edid_reported_fall = edid_hdr.and_then(|h| h.max_frame_avg_luminance_nits);
    let edid_reported_min = edid_hdr.and_then(|h| h.min_luminance_nits);

    let dxgi_peak = dxgi.max_luminance as f64;
    let dxgi_fall = dxgi.max_full_frame_luminance as f64;
    let dxgi_min = dxgi.min_luminance as f64;

    if let Some((preset, exact)) = db.find_match(edid_id, edid_name, Some(&dxgi.friendly_name)) {
        return build_from_preset(preset, exact, edid_reported_peak, dxgi_peak);
    }

    let mut structured_notes = Vec::new();
    let best_max = edid_reported_peak
        .filter(|&v| v >= 200.0 && v <= 4000.0)
        .or_else(|| (dxgi_peak >= 200.0 && dxgi_peak <= 4000.0).then_some(dxgi_peak))
        .unwrap_or(400.0);

    let calibrated_max = if best_max > 1400.0 && dxgi_fall < 450.0 {
        let clamped = best_max.min(1000.0);
        structured_notes.push(SolverNote::new(
            SolverNoteCode::EdidSuspiciousPeakClamped,
            vec![
                ("reported_nits", json!(best_max.round() as i64)),
                ("fall_nits", json!(dxgi_fall.round() as i64)),
                ("clamped_nits", json!(clamped.round() as i64)),
            ],
        ));
        clamped
    } else {
        best_max
    };

    let calibrated_fall = edid_reported_fall
        .filter(|&v| v >= 100.0 && v <= calibrated_max)
        .or_else(|| (dxgi_fall >= 100.0 && dxgi_fall <= calibrated_max).then_some(dxgi_fall))
        .unwrap_or((calibrated_max * 0.68).max(200.0).min(calibrated_max));

    let raw_min = edid_reported_min
        .or_else(|| (dxgi_min >= 0.0 && dxgi_min <= 2.0).then_some(dxgi_min))
        .unwrap_or(0.05);

    let is_likely_oled = raw_min <= 0.005;
    let calibrated_min = if is_likely_oled {
        0.0005
    } else {
        raw_min.clamp(0.01, 0.50)
    };

    let dci_p3_coverage = estimate_dci_p3_coverage(&dxgi.primaries);
    let saturation_boost = compute_auto_saturation_boost(dci_p3_coverage, is_likely_oled, None);

    let sdr_brightness = if calibrated_fall >= 400.0 {
        220.0
    } else {
        200.0
    };

    structured_notes.push(SolverNote::new(
        SolverNoteCode::HeuristicEdidFallback,
        vec![
            ("dci_p3", json!(dci_p3_coverage.round() as i64)),
            ("sat_boost", json!(saturation_boost.round() as i64)),
        ],
    ));

    if is_likely_oled {
        structured_notes.push(SolverNote::new(
            SolverNoteCode::OledBlackFloorDetected,
            vec![("min_nits", json!(calibrated_min))],
        ));
    }

    let recommended = clamp_params(CalibrationParameters {
        min_nits: calibrated_min,
        max_nits: calibrated_max,
        max_full_frame_nits: calibrated_fall,
        saturation_boost,
        sdr_content_brightness: sdr_brightness,
        sdr_gamma_fix: true,
    });
    let delta = edid_reported_peak.map(|edid_p| recommended.max_nits - edid_p);

    SolverReport {
        match_source: MatchSource::EdidHeuristic,
        matched_model: edid_name
            .map(|s| s.to_string())
            .unwrap_or_else(|| dxgi.friendly_name.clone()),
        panel_type: if is_likely_oled {
            "OLED / True Black".to_string()
        } else {
            "LCD / LED HDR".to_string()
        },
        native_gamut: format!("~{:.0}% DCI-P3", dci_p3_coverage),
        dci_p3_coverage,
        edid_reported_peak_nits: edid_reported_peak,
        dxgi_reported_peak_nits: dxgi_peak,
        real_peak_nits: recommended.max_nits,
        edid_delta_nits: delta,
        recommended,
        structured_notes,
    }
}

fn build_from_preset(
    preset: &PanelPreset,
    exact: bool,
    edid_reported_peak: Option<f64>,
    dxgi_peak: f64,
) -> SolverReport {
    let is_oled = preset.real_min_nits <= 0.005
        || preset.panel_type.to_ascii_uppercase().contains("OLED");
    let saturation_boost = compute_auto_saturation_boost(
        preset.dci_p3_coverage,
        is_oled,
        Some(preset.recommended_saturation_boost),
    );

    let recommended = clamp_params(CalibrationParameters {
        min_nits: preset.real_min_nits,
        max_nits: preset.real_max_nits,
        max_full_frame_nits: preset.real_max_full_frame_nits,
        saturation_boost,
        sdr_content_brightness: preset.recommended_sdr_brightness,
        sdr_gamma_fix: true,
    });

    let mut structured_notes = vec![SolverNote::new(
        SolverNoteCode::PresetHardwareProfile,
        vec![
            ("model", json!(format!("{} {}", preset.brand, preset.model))),
            ("min_nits", json!(recommended.min_nits)),
            ("max_nits", json!(recommended.max_nits.round() as i64)),
            ("fall_nits", json!(recommended.max_full_frame_nits.round() as i64)),
            ("dci_p3", json!(preset.dci_p3_coverage.round() as i64)),
            ("sat_boost", json!(recommended.saturation_boost.round() as i64)),
        ],
    )];

    if preset.dci_p3_coverage <= 90.0 {
        structured_notes.push(SolverNote::new(
            SolverNoteCode::GamutSaturationCapped,
            vec![
                ("dci_p3", json!(preset.dci_p3_coverage.round() as i64)),
                ("sat_boost", json!(recommended.saturation_boost.round() as i64)),
            ],
        ));
    }

    if is_oled {
        structured_notes.push(SolverNote::new(
            SolverNoteCode::OledBlackFloorDetected,
            vec![("min_nits", json!(recommended.min_nits))],
        ));
    }

    let delta = edid_reported_peak.map(|edid_p| recommended.max_nits - edid_p);

    if let Some(edid_p) = edid_reported_peak {
        let diff = (recommended.max_nits - edid_p).abs();
        if diff >= 35.0 {
            structured_notes.push(SolverNote::new(
                SolverNoteCode::EdidPeakDivergence,
                vec![
                    ("edid_nits", json!(edid_p.round() as i64)),
                    ("real_nits", json!(recommended.max_nits.round() as i64)),
                    (
                        "delta_nits",
                        json!((recommended.max_nits - edid_p).round() as i64),
                    ),
                ],
            ));
        }
    }

    SolverReport {
        match_source: if exact {
            MatchSource::ExactEdid
        } else {
            MatchSource::ModelPattern
        },
        matched_model: format!("{} {}", preset.brand, preset.model),
        panel_type: preset.panel_type.clone(),
        native_gamut: preset.native_gamut.clone(),
        dci_p3_coverage: preset.dci_p3_coverage,
        edid_reported_peak_nits: edid_reported_peak,
        dxgi_reported_peak_nits: dxgi_peak,
        real_peak_nits: recommended.max_nits,
        edid_delta_nits: delta,
        recommended,
        structured_notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::dxgi_probe::ChromaticityPoint;

    fn sample_dxgi(friendly_name: &str, primaries: DisplayPrimaries) -> DxgiDisplayInfo {
        DxgiDisplayInfo {
            id: "0000000000001234-262400".to_string(),
            device_name: r"\\.\DISPLAY1".to_string(),
            friendly_name: friendly_name.to_string(),
            monitor_device_path: None,
            adapter_name: "NVIDIA GeForce RTX".to_string(),
            adapter_vendor_id: 0x10DE,
            adapter_device_id: 0x2684,
            adapter_luid_low: 0x1234,
            adapter_luid_high: 0,
            source_id: 0,
            target_id: 262400,
            hmonitor: 1,
            is_primary: true,
            width: 2560,
            height: 1440,
            refresh_rate_hz: 165.0,
            bits_per_color: 8,
            color_space: "HDR10 (ST.2084 PQ / BT.2020 Full)".to_string(),
            color_space_code: 12,
            hdr_supported: true,
            hdr_enabled: true,
            wide_color_enforced: true,
            sdr_white_level_nits: 200.0,
            min_luminance: 0.39,
            max_luminance: 390.0,
            max_full_frame_luminance: 350.0,
            primaries,
        }
    }

    #[test]
    fn limits_88_percent_dci_p3_auto_saturation_to_14_percent() {
        assert_eq!(compute_auto_saturation_boost(88.0, false, Some(28.0)), 14.0);
        assert_eq!(compute_auto_saturation_boost(88.0, false, None), 14.0);
        assert_eq!(compute_auto_saturation_boost(95.0, false, Some(22.0)), 18.0);
        assert_eq!(compute_auto_saturation_boost(99.0, true, Some(10.0)), 10.0);
    }

    #[test]
    fn solver_unifies_real_peak_and_emits_structured_notes() {
        let db = PanelDatabase::load(None).expect("DB embutido");
        let dxgi = sample_dxgi(
            "Odyssey G50A",
            DisplayPrimaries {
                red: ChromaticityPoint { x: 0.655, y: 0.330 },
                green: ChromaticityPoint { x: 0.285, y: 0.630 },
                blue: ChromaticityPoint { x: 0.150, y: 0.060 },
                white_point: ChromaticityPoint { x: 0.3127, y: 0.3290 },
            },
        );
        let report = solve_calibration(&dxgi, None, &db);
        assert_eq!(report.dci_p3_coverage, 88.0);
        assert_eq!(report.recommended.saturation_boost, 14.0);
        assert_eq!(report.real_peak_nits, report.recommended.max_nits);
        assert!((report.recommended.min_nits - 0.30).abs() < 1e-6);
        assert!(report
            .structured_notes
            .iter()
            .any(|n| n.code == SolverNoteCode::PresetHardwareProfile));
        assert!(report
            .structured_notes
            .iter()
            .any(|n| n.code == SolverNoteCode::GamutSaturationCapped));
    }
}
