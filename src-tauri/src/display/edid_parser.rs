use byteorder::{BigEndian, ByteOrder, LittleEndian};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[cfg(windows)]
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        System::Registry::{
            RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY,
            HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, REG_VALUE_TYPE,
        },
    },
};

const EDID_HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EdidChromaticity {
    pub red_x: f64,
    pub red_y: f64,
    pub green_x: f64,
    pub green_y: f64,
    pub blue_x: f64,
    pub blue_y: f64,
    pub white_x: f64,
    pub white_y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HdrStaticMetadata {
    pub eotf_sdr: bool,
    pub eotf_hdr_gamma: bool,
    pub eotf_smpte_st2084_pq: bool,
    pub eotf_hlg: bool,
    pub static_metadata_type1: bool,
    pub raw_max_luminance: Option<u8>,
    pub raw_max_frame_avg_luminance: Option<u8>,
    pub raw_min_luminance: Option<u8>,
    pub max_luminance_nits: Option<f64>,
    pub max_frame_avg_luminance_nits: Option<f64>,
    pub min_luminance_nits: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EdidColorimetry {
    pub bt2020_rgb: bool,
    pub bt2020_ycc: bool,
    pub dci_p3: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EdidInfo {
    pub manufacturer_id: String,
    pub product_code: u16,
    pub product_code_hex: String,
    pub edid_id: String,
    pub monitor_name: Option<String>,
    pub serial_text: Option<String>,
    pub serial_number: u32,
    pub manufacture_week: u8,
    pub manufacture_year: u16,
    pub edid_version: String,
    pub gamma: Option<f64>,
    pub width_cm: u8,
    pub height_cm: u8,
    pub chromaticity: EdidChromaticity,
    pub extension_count: u8,
    pub checksum_valid: bool,
    pub hdr_static_metadata: Option<HdrStaticMetadata>,
    pub colorimetry: Option<EdidColorimetry>,
    pub raw_length: usize,
}

/// Guard RAII que garante a liberação de `HKEY` via `RegCloseKey` ao sair de escopo.
#[cfg(windows)]
struct RegKeyGuard {
    hkey: HKEY,
}

#[cfg(windows)]
impl RegKeyGuard {
    fn open_hklm_read(subkey_path: &str) -> AppResult<Self> {
        let wide_subkey = to_wide_null(subkey_path);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(wide_subkey.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(AppError::Registry(format!(
                "RegOpenKeyExW falhou em '{subkey_path}' (código {:?})",
                status.0
            )));
        }
        Ok(Self { hkey })
    }

    fn query_binary_value(&self, value_name: &str, context_path: &str) -> AppResult<Vec<u8>> {
        let wide_name = to_wide_null(value_name);
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut data_len = 0u32;

        let size_status = unsafe {
            RegQueryValueExW(
                self.hkey,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut reg_type),
                None,
                Some(&mut data_len),
            )
        };

        if size_status != ERROR_SUCCESS || data_len < 128 {
            return Err(AppError::Registry(format!(
                "Valor '{value_name}' ausente ou inválido em '{context_path}'"
            )));
        }

        let mut buffer = vec![0u8; data_len as usize];
        let read_status = unsafe {
            RegQueryValueExW(
                self.hkey,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut reg_type),
                Some(buffer.as_mut_ptr()),
                Some(&mut data_len),
            )
        };

        if read_status != ERROR_SUCCESS || reg_type != REG_BINARY {
            return Err(AppError::Registry(format!(
                "Falha ao ler REG_BINARY '{value_name}' em '{context_path}'"
            )));
        }

        buffer.truncate(data_len as usize);
        Ok(buffer)
    }

    fn enum_subkeys(&self) -> AppResult<Vec<String>> {
        let mut keys = Vec::new();
        let mut index = 0u32;

        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    self.hkey,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status != ERROR_SUCCESS {
                return Err(AppError::Registry(format!(
                    "RegEnumKeyExW falhou no índice {index} (código {:?})",
                    status.0
                )));
            }
            keys.push(String::from_utf16_lossy(&name_buf[..name_len as usize]));
            index += 1;
        }

        Ok(keys)
    }
}

#[cfg(windows)]
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.hkey.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.hkey);
            }
        }
    }
}

/// Decodifica Manufacturer ID (3 letras ASCII empacotadas em 5 bits cada, Big-Endian nos bytes 8..10).
pub fn decode_manufacturer_id(bytes: &[u8]) -> String {
    let raw = BigEndian::read_u16(bytes);
    let c1 = (((raw >> 10) & 0x1F) as u8).saturating_add(b'A' - 1);
    let c2 = (((raw >> 5) & 0x1F) as u8).saturating_add(b'A' - 1);
    let c3 = ((raw & 0x1F) as u8).saturating_add(b'A' - 1);

    [c1, c2, c3]
        .iter()
        .map(|&b| {
            if b.is_ascii_uppercase() {
                b as char
            } else {
                '?'
            }
        })
        .collect()
}

/// Converte o valor codificado de 8 bits da CTA-861-G §7.5.13 para cd/m² (nits):
/// `Desired Content Max Luminance = 50 * 2^(CV / 32)`
pub fn cta861_code_to_max_nits(cv: u8) -> Option<f64> {
    if cv == 0 {
        None
    } else {
        Some(50.0 * 2.0_f64.powf(cv as f64 / 32.0))
    }
}

/// Converte o valor codificado de luminância mínima da CTA-861-G §7.5.13 para cd/m² (nits):
/// `Desired Content Min Luminance = MaxLum * (CV / 255)^2 / 100`
pub fn cta861_code_to_min_nits(cv: u8, max_nits: f64) -> Option<f64> {
    if cv == 0 {
        Some(0.0)
    } else {
        let ratio = (cv as f64) / 255.0;
        Some(max_nits * ratio * ratio / 100.0)
    }
}

fn verify_block_checksum(block: &[u8]) -> bool {
    if block.len() < 128 {
        return false;
    }
    let sum: u8 = block[..128]
        .iter()
        .fold(0u8, |acc, &b| acc.wrapping_add(b));
    sum == 0
}

fn parse_chromaticity(base: &[u8]) -> EdidChromaticity {
    let rg_low = base[25];
    let bw_low = base[26];

    let decode = |high_byte: u8, low_bits: u8| -> f64 {
        let val = ((high_byte as u16) << 2) | ((low_bits & 0x03) as u16);
        (val as f64) / 1024.0
    };

    EdidChromaticity {
        red_x: decode(base[27], (rg_low >> 6) & 0x03),
        red_y: decode(base[28], (rg_low >> 4) & 0x03),
        green_x: decode(base[29], (rg_low >> 2) & 0x03),
        green_y: decode(base[30], rg_low & 0x03),
        blue_x: decode(base[31], (bw_low >> 6) & 0x03),
        blue_y: decode(base[32], (bw_low >> 4) & 0x03),
        white_x: decode(base[33], (bw_low >> 2) & 0x03),
        white_y: decode(base[34], bw_low & 0x03),
    }
}

fn parse_descriptor_string(desc_payload: &[u8]) -> String {
    let mut s = String::new();
    for &b in desc_payload {
        if b == 0x0A || b == 0x00 {
            break;
        }
        if (0x20..=0x7E).contains(&b) {
            s.push(b as char);
        }
    }
    s.trim().to_string()
}

fn parse_cta861_extension(
    block: &[u8],
    hdr_out: &mut Option<HdrStaticMetadata>,
    colorimetry_out: &mut Option<EdidColorimetry>,
) {
    if block.len() < 128 || block[0] != 0x02 {
        return;
    }

    let dtd_offset = block[2] as usize;
    if !(4..=127).contains(&dtd_offset) {
        return;
    }

    let mut pos = 4usize;
    while pos < dtd_offset {
        let header = block[pos];
        let tag_code = (header >> 5) & 0x07;
        let length = (header & 0x1F) as usize;
        let data_start = pos + 1;
        let data_end = data_start + length;

        if data_end > dtd_offset {
            break;
        }

        if tag_code == 7 && length >= 1 {
            let ext_tag = block[data_start];
            let payload = &block[data_start + 1..data_end];

            match ext_tag {
                // Extended Tag 0x06: HDR Static Metadata Data Block (CTA-861-G §7.5.13)
                0x06 if payload.len() >= 2 => {
                    let eotf_byte = payload[0];
                    let sm_byte = payload[1];

                    let raw_max = payload.get(2).copied();
                    let raw_max_fall = payload.get(3).copied();
                    let raw_min = payload.get(4).copied();

                    let max_nits = raw_max.and_then(cta861_code_to_max_nits);
                    let max_fall_nits = raw_max_fall.and_then(cta861_code_to_max_nits);
                    let min_nits = match (raw_min, max_nits) {
                        (Some(min_cv), Some(max_l)) => cta861_code_to_min_nits(min_cv, max_l),
                        (Some(0), None) => Some(0.0),
                        _ => None,
                    };

                    *hdr_out = Some(HdrStaticMetadata {
                        eotf_sdr: (eotf_byte & 0x01) != 0,
                        eotf_hdr_gamma: (eotf_byte & 0x02) != 0,
                        eotf_smpte_st2084_pq: (eotf_byte & 0x04) != 0,
                        eotf_hlg: (eotf_byte & 0x08) != 0,
                        static_metadata_type1: (sm_byte & 0x01) != 0,
                        raw_max_luminance: raw_max,
                        raw_max_frame_avg_luminance: raw_max_fall,
                        raw_min_luminance: raw_min,
                        max_luminance_nits: max_nits,
                        max_frame_avg_luminance_nits: max_fall_nits,
                        min_luminance_nits: min_nits,
                    });
                }
                // Extended Tag 0x05: Colorimetry Data Block
                0x05 if !payload.is_empty() => {
                    let b0 = payload[0];
                    let b1 = payload.get(1).copied().unwrap_or(0);
                    *colorimetry_out = Some(EdidColorimetry {
                        bt2020_ycc: (b0 & 0x40) != 0,
                        bt2020_rgb: (b0 & 0x80) != 0,
                        dci_p3: (b1 & 0x80) != 0,
                    });
                }
                _ => {}
            }
        }

        pos = data_end;
    }
}

/// Faz parse completo do blob EDID (Bloco Base 128 bytes + Blocos de Extensão CTA-861).
pub fn parse_edid(raw: &[u8]) -> AppResult<EdidInfo> {
    if raw.len() < 128 {
        return Err(AppError::EdidParse(format!(
            "EDID muito curto: {} bytes (mínimo 128)",
            raw.len()
        )));
    }

    if raw[0..8] != EDID_HEADER {
        return Err(AppError::EdidParse(
            "Cabeçalho EDID inválido (esperado 00 FF FF FF FF FF FF 00)".to_string(),
        ));
    }

    let manufacturer_id = decode_manufacturer_id(&raw[8..10]);
    let product_code = LittleEndian::read_u16(&raw[10..12]);
    let product_code_hex = format!("{product_code:04X}");
    let edid_id = format!("{manufacturer_id}{product_code_hex}");
    let serial_number = LittleEndian::read_u32(&raw[12..16]);
    let manufacture_week = raw[16];
    let manufacture_year = 1990u16.saturating_add(raw[17] as u16);
    let edid_version = format!("{}.{}", raw[18], raw[19]);
    let width_cm = raw[21];
    let height_cm = raw[22];
    let gamma = if raw[23] == 0xFF {
        None
    } else {
        Some((raw[23] as f64 + 100.0) / 100.0)
    };

    let chromaticity = parse_chromaticity(raw);

    let mut monitor_name = None;
    let mut serial_text = None;

    for idx in 0..4 {
        let offset = 54 + idx * 18;
        let block = &raw[offset..offset + 18];
        if block[0] == 0x00 && block[1] == 0x00 && block[2] == 0x00 {
            let tag = block[3];
            match tag {
                0xFC => {
                    let parsed = parse_descriptor_string(&block[5..18]);
                    if !parsed.is_empty() {
                        monitor_name = Some(parsed);
                    }
                }
                0xFF => {
                    let parsed = parse_descriptor_string(&block[5..18]);
                    if !parsed.is_empty() {
                        serial_text = Some(parsed);
                    }
                }
                _ => {}
            }
        }
    }

    let extension_count = raw[126];
    let mut checksum_valid = verify_block_checksum(&raw[0..128]);
    let mut hdr_static_metadata = None;
    let mut colorimetry = None;

    let available_ext_blocks = (raw.len().saturating_sub(128)) / 128;
    let blocks_to_parse = (extension_count as usize).min(available_ext_blocks);

    for ext_idx in 0..blocks_to_parse {
        let start = 128 + ext_idx * 128;
        let ext_block = &raw[start..start + 128];
        if !verify_block_checksum(ext_block) {
            checksum_valid = false;
        }
        parse_cta861_extension(ext_block, &mut hdr_static_metadata, &mut colorimetry);
    }

    Ok(EdidInfo {
        manufacturer_id,
        product_code,
        product_code_hex,
        edid_id,
        monitor_name,
        serial_text,
        serial_number,
        manufacture_week,
        manufacture_year,
        edid_version,
        gamma,
        width_cm,
        height_cm,
        chromaticity,
        extension_count,
        checksum_valid,
        hdr_static_metadata,
        colorimetry,
        raw_length: raw.len(),
    })
}

/// Converte um `monitorDevicePath` do Windows (ex: `\\?\DISPLAY#SAM7023#5&2c1a...#{guid}`)
/// para a subchave do registro `SYSTEM\CurrentControlSet\Enum\DISPLAY\SAM7023\5&2c1a...\Device Parameters`.
pub fn device_path_to_registry_subkey(monitor_device_path: &str) -> Option<String> {
    let trimmed = monitor_device_path
        .trim()
        .trim_start_matches(r"\\?\")
        .trim_start_matches(r"\??\");
    let parts: Vec<&str> = trimmed.split('#').collect();
    if parts.len() >= 3 && parts[0].eq_ignore_ascii_case("DISPLAY") {
        Some(format!(
            r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{}\{}\Device Parameters",
            parts[1], parts[2]
        ))
    } else {
        None
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn read_edid_binary_from_subkey(subkey_path: &str) -> AppResult<Vec<u8>> {
    let key = RegKeyGuard::open_hklm_read(subkey_path)?;
    key.query_binary_value("EDID", subkey_path)
}

#[cfg(windows)]
fn enum_subkeys(parent_path: &str) -> AppResult<Vec<String>> {
    let key = RegKeyGuard::open_hklm_read(parent_path)?;
    key.enum_subkeys()
}

/// Lê e faz parse do EDID exato associado ao `monitor_device_path` (com fallback na árvore `Enum\DISPLAY`).
#[cfg(windows)]
pub fn read_edid_for_monitor(
    monitor_device_path: Option<&str>,
    friendly_name_hint: Option<&str>,
) -> AppResult<EdidInfo> {
    if let Some(path) = monitor_device_path {
        if let Some(subkey) = device_path_to_registry_subkey(path) {
            if let Ok(raw) = read_edid_binary_from_subkey(&subkey) {
                return parse_edid(&raw);
            }
        }
    }

    let root = r"SYSTEM\CurrentControlSet\Enum\DISPLAY";
    let mut first_valid: Option<EdidInfo> = None;

    for model_key in enum_subkeys(root)? {
        let model_path = format!(r"{root}\{model_key}");
        let Ok(instances) = enum_subkeys(&model_path) else {
            continue;
        };
        for instance_key in instances {
            let dp_path = format!(r"{model_path}\{instance_key}\Device Parameters");
            if let Ok(raw) = read_edid_binary_from_subkey(&dp_path) {
                if let Ok(parsed) = parse_edid(&raw) {
                    if let Some(hint) = friendly_name_hint {
                        if let Some(ref name) = parsed.monitor_name {
                            if name.eq_ignore_ascii_case(hint)
                                || hint.to_lowercase().contains(&name.to_lowercase())
                            {
                                return Ok(parsed);
                            }
                        }
                    }
                    if first_valid.is_none() {
                        first_valid = Some(parsed);
                    }
                }
            }
        }
    }

    first_valid.ok_or_else(|| {
        AppError::Registry(
            "Nenhum bloco EDID válido encontrado em SYSTEM\\CurrentControlSet\\Enum\\DISPLAY"
                .to_string(),
        )
    })
}

#[cfg(not(windows))]
pub fn read_edid_for_monitor(
    _monitor_device_path: Option<&str>,
    _friendly_name_hint: Option<&str>,
) -> AppResult<EdidInfo> {
    Err(AppError::Registry(
        "Leitura do Registro do Windows disponível apenas no Windows.".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_manufacturer(mfr: &str) -> [u8; 2] {
        let b = mfr.as_bytes();
        let c1 = (b[0] - b'A' + 1) as u16;
        let c2 = (b[1] - b'A' + 1) as u16;
        let c3 = (b[2] - b'A' + 1) as u16;
        let packed = (c1 << 10) | (c2 << 5) | c3;
        packed.to_be_bytes()
    }

    fn finalize_checksum(block: &mut [u8; 128]) {
        let sum: u8 = block[..127].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        block[127] = 0u8.wrapping_sub(sum);
    }

    fn build_synthetic_hdr_edid(
        mfr: &str,
        product_code: u16,
        name: &str,
        raw_max_lum: u8,
        raw_max_fall: u8,
        raw_min_lum: u8,
    ) -> Vec<u8> {
        let mut base = [0u8; 128];
        base[0..8].copy_from_slice(&EDID_HEADER);
        let mfr_bytes = encode_manufacturer(mfr);
        base[8..10].copy_from_slice(&mfr_bytes);
        LittleEndian::write_u16(&mut base[10..12], product_code);
        LittleEndian::write_u32(&mut base[12..16], 0x12345678);
        base[16] = 24;
        base[17] = 34;
        base[18] = 1;
        base[19] = 4;
        base[21] = 70;
        base[22] = 39;
        base[23] = 120;

        base[25] = 0b00_00_00_00;
        base[26] = 0b00_00_00_00;
        base[27] = 174;
        base[28] = 82;
        base[29] = 68;
        base[30] = 176;
        base[31] = 38;
        base[32] = 15;
        base[33] = 80;
        base[34] = 84;

        base[54] = 0x00;
        base[55] = 0x00;
        base[56] = 0x00;
        base[57] = 0xFC;
        base[58] = 0x00;
        let name_bytes = name.as_bytes();
        for i in 0..13 {
            if i < name_bytes.len() {
                base[59 + i] = name_bytes[i];
            } else if i == name_bytes.len() {
                base[59 + i] = 0x0A;
            } else {
                base[59 + i] = 0x20;
            }
        }

        base[72] = 0x00;
        base[73] = 0x00;
        base[74] = 0x00;
        base[75] = 0xFF;
        base[76] = 0x00;
        let serial = b"H4ZX900123\n  ";
        base[77..90].copy_from_slice(serial);

        base[126] = 1;
        finalize_checksum(&mut base);

        let mut ext = [0u8; 128];
        ext[0] = 0x02;
        ext[1] = 0x03;

        ext[4] = (7 << 5) | 3;
        ext[5] = 0x05;
        ext[6] = 0xC0;
        ext[7] = 0x80;

        ext[8] = (7 << 5) | 6;
        ext[9] = 0x06;
        ext[10] = 0x07;
        ext[11] = 0x01;
        ext[12] = raw_max_lum;
        ext[13] = raw_max_fall;
        ext[14] = raw_min_lum;

        ext[2] = 15;
        finalize_checksum(&mut ext);

        let mut full = Vec::with_capacity(256);
        full.extend_from_slice(&base);
        full.extend_from_slice(&ext);
        full
    }

    #[test]
    fn parses_samsung_odyssey_hdr_edid_and_cta861_metadata() {
        let raw = build_synthetic_hdr_edid("SAM", 0x7023, "Odyssey G7", 115, 96, 22);
        let parsed = parse_edid(&raw).expect("EDID válido deve ser parseado sem erro");

        assert_eq!(parsed.manufacturer_id, "SAM");
        assert_eq!(parsed.product_code, 0x7023);
        assert_eq!(parsed.edid_id, "SAM7023");
        assert_eq!(parsed.monitor_name.as_deref(), Some("Odyssey G7"));
        assert_eq!(parsed.serial_text.as_deref(), Some("H4ZX900123"));
        assert_eq!(parsed.manufacture_year, 2024);
        assert_eq!(parsed.edid_version, "1.4");
        assert!(parsed.checksum_valid);
        assert!((parsed.gamma.unwrap() - 2.20).abs() < 0.001);

        let hdr = parsed
            .hdr_static_metadata
            .expect("HDR Static Metadata Data Block (0x06) deve ser detectado");
        assert!(hdr.eotf_smpte_st2084_pq);
        assert!(!hdr.eotf_hlg);
        assert!(hdr.static_metadata_type1);

        let max_nits = hdr.max_luminance_nits.unwrap();
        assert!((max_nits - 603.42).abs() < 0.5, "max_nits = {max_nits}");
        let max_fall = hdr.max_frame_avg_luminance_nits.unwrap();
        assert!((max_fall - 400.0).abs() < 0.1, "max_fall = {max_fall}");
        let min_nits = hdr.min_luminance_nits.unwrap();
        assert!((min_nits - 0.0449).abs() < 0.002, "min_nits = {min_nits}");

        let colorimetry = parsed.colorimetry.expect("Bloco Colorimetry (0x05) deve existir");
        assert!(colorimetry.bt2020_rgb);
        assert!(colorimetry.dci_p3);
    }

    #[test]
    fn parses_oled_zero_min_luminance_correctly() {
        let raw = build_synthetic_hdr_edid("DEL", 0xA1D5, "AW3423DWF", 138, 74, 0);
        let parsed = parse_edid(&raw).expect("EDID OLED válido");

        assert_eq!(parsed.edid_id, "DELA1D5");
        assert_eq!(parsed.monitor_name.as_deref(), Some("AW3423DWF"));
        let hdr = parsed.hdr_static_metadata.unwrap();
        assert_eq!(hdr.min_luminance_nits, Some(0.0));
        assert!(hdr.max_luminance_nits.unwrap() > 990.0);
    }

    #[test]
    fn rejects_invalid_header_and_truncated_edid() {
        let too_short = vec![0u8; 64];
        assert!(parse_edid(&too_short).is_err());

        let mut bad_header = vec![0u8; 128];
        bad_header[0] = 0xAA;
        assert!(parse_edid(&bad_header).is_err());
    }

    #[test]
    fn converts_windows_device_path_to_registry_subkey() {
        let path = r"\\?\DISPLAY#SAM7023#5&23a1b2c&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let subkey = device_path_to_registry_subkey(path).unwrap();
        assert_eq!(
            subkey,
            r"SYSTEM\CurrentControlSet\Enum\DISPLAY\SAM7023\5&23a1b2c&0&UID4352\Device Parameters"
        );
    }
}
