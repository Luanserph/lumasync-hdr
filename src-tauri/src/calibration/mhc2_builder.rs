use byteorder::{BigEndian, WriteBytesExt};

use crate::calibration::solver::CalibrationParameters;
use crate::display::dxgi_probe::DisplayPrimaries;
use crate::error::{AppError, AppResult};

// Iluminante padrão ICC PCS D50 (CIE XYZ)
const D50_X: f64 = 0.96420288;
const D50_Y: f64 = 1.00000000;
const D50_Z: f64 = 0.82490540;

const MHC2_LUT_ENTRIES: usize = 1024;

type Mat3 = [[f64; 3]; 3];
type Vec3 = [f64; 3];

/// Converte `f64` para o formato ICC S15Fixed16Number (`i32` em Big-Endian).
#[inline]
pub fn to_s15_fixed16(val: f64) -> i32 {
    let clamped = val.clamp(-32768.0, 32767.99998);
    (clamped * 65536.0).round() as i32
}

fn mat3_mul_vec3(m: &Mat3, v: Vec3) -> Vec3 {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn mat3_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    out
}

fn mat3_inv(m: &Mat3) -> Option<Mat3> {
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = -(m[1][0] * m[2][2] - m[1][2] * m[2][0]);
    let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];

    let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
    if det.abs() < 1e-12 {
        return None;
    }

    let inv_det = 1.0 / det;
    let c10 = -(m[0][1] * m[2][2] - m[0][2] * m[2][1]);
    let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
    let c12 = -(m[0][0] * m[2][1] - m[0][1] * m[2][0]);

    let c20 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
    let c21 = -(m[0][0] * m[1][2] - m[0][2] * m[1][0]);
    let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];

    Some([
        [c00 * inv_det, c10 * inv_det, c20 * inv_det],
        [c01 * inv_det, c11 * inv_det, c21 * inv_det],
        [c02 * inv_det, c12 * inv_det, c22 * inv_det],
    ])
}

fn xy_to_xyz(x: f64, y: f64) -> Vec3 {
    let safe_y = y.max(1e-6);
    [x / safe_y, 1.0, (1.0 - x - safe_y) / safe_y]
}

/// Matriz de adaptação cromática Bradford de um ponto branco `src_wp` (CIE XYZ) para ICC D50.
fn bradford_adaptation_to_d50(src_wp: Vec3) -> Mat3 {
    const M_BFD: Mat3 = [
        [0.8951, 0.2664, -0.1614],
        [-0.7502, 1.7135, 0.0367],
        [0.0389, -0.0685, 1.0296],
    ];
    const M_BFD_INV: Mat3 = [
        [0.9869929, -0.1470543, 0.1599627],
        [0.4323053, 0.5183603, 0.0492912],
        [-0.0085287, 0.0400428, 0.9684867],
    ];

    let src_cone = mat3_mul_vec3(&M_BFD, src_wp);
    let dst_cone = mat3_mul_vec3(&M_BFD, [D50_X, D50_Y, D50_Z]);

    let scale: Mat3 = [
        [dst_cone[0] / src_cone[0].max(1e-9), 0.0, 0.0],
        [0.0, dst_cone[1] / src_cone[1].max(1e-9), 0.0],
        [0.0, 0.0, dst_cone[2] / src_cone[2].max(1e-9)],
    ];

    mat3_mul(&M_BFD_INV, &mat3_mul(&scale, &M_BFD))
}

/// Calcula a matriz RGB -> XYZ (adaptada para D50 via Bradford) a partir das primárias CIE 1931 do monitor.
fn compute_rgb_to_pcs_d50(primaries: &DisplayPrimaries) -> (Vec3, Mat3, Mat3) {
    // Valida sanidade das primárias (fallback para Rec.709 / sRGB D65 se inválidas)
    let valid = primaries.red.x > 0.5
        && primaries.green.y > 0.45
        && primaries.blue.x > 0.05
        && primaries.white_point.x > 0.2
        && primaries.white_point.y > 0.2;

    let (rx, ry, gx, gy, bx, by, wx, wy) = if valid {
        (
            primaries.red.x as f64,
            primaries.red.y as f64,
            primaries.green.x as f64,
            primaries.green.y as f64,
            primaries.blue.x as f64,
            primaries.blue.y as f64,
            primaries.white_point.x as f64,
            primaries.white_point.y as f64,
        )
    } else {
        (0.6400, 0.3300, 0.3000, 0.6000, 0.1500, 0.0600, 0.3127, 0.3290)
    };

    let wp_xyz = xy_to_xyz(wx, wy);
    let r_xyz = xy_to_xyz(rx, ry);
    let g_xyz = xy_to_xyz(gx, gy);
    let b_xyz = xy_to_xyz(bx, by);

    let m_prim: Mat3 = [
        [r_xyz[0], g_xyz[0], b_xyz[0]],
        [r_xyz[1], g_xyz[1], b_xyz[1]],
        [r_xyz[2], g_xyz[2], b_xyz[2]],
    ];

    let s = mat3_inv(&m_prim)
        .map(|inv| mat3_mul_vec3(&inv, wp_xyz))
        .unwrap_or([0.4124, 0.3576, 0.1805]);

    let rgb_to_xyz: Mat3 = [
        [m_prim[0][0] * s[0], m_prim[0][1] * s[1], m_prim[0][2] * s[2]],
        [m_prim[1][0] * s[0], m_prim[1][1] * s[1], m_prim[1][2] * s[2]],
        [m_prim[2][0] * s[0], m_prim[2][1] * s[1], m_prim[2][2] * s[2]],
    ];

    let chad = bradford_adaptation_to_d50(wp_xyz);
    let rgb_to_d50 = mat3_mul(&chad, &rgb_to_xyz);

    (wp_xyz, chad, rgb_to_d50)
}

/// Constrói tag ICC v4 `mluc` (multiLocalizedUnicodeType) em UTF-16BE.
fn build_mluc_tag(text: &str) -> Vec<u8> {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let str_byte_len = (utf16.len() * 2) as u32;
    let str_offset = 28u32; // 16 header + 12 record

    let mut buf = Vec::with_capacity(28 + str_byte_len as usize);
    buf.extend_from_slice(b"mluc");
    buf.write_u32::<BigEndian>(0).unwrap(); // reserved
    buf.write_u32::<BigEndian>(1).unwrap(); // record count = 1
    buf.write_u32::<BigEndian>(12).unwrap(); // record size = 12
    buf.extend_from_slice(b"enUS"); // language + country code
    buf.write_u32::<BigEndian>(str_byte_len).unwrap();
    buf.write_u32::<BigEndian>(str_offset).unwrap();
    for code_unit in utf16 {
        buf.write_u16::<BigEndian>(code_unit).unwrap();
    }
    buf
}

/// Constrói tag ICC `XYZ ` (XYZType).
fn build_xyz_tag(xyz: Vec3) -> Vec<u8> {
    let mut buf = Vec::with_capacity(20);
    buf.extend_from_slice(b"XYZ ");
    buf.write_u32::<BigEndian>(0).unwrap(); // reserved
    buf.write_i32::<BigEndian>(to_s15_fixed16(xyz[0])).unwrap();
    buf.write_i32::<BigEndian>(to_s15_fixed16(xyz[1])).unwrap();
    buf.write_i32::<BigEndian>(to_s15_fixed16(xyz[2])).unwrap();
    buf
}

/// Constrói tag ICC `para` (parametricCurveType, função tipo 3 - curva sRGB padrão).
fn build_srgb_para_tag() -> Vec<u8> {
    let mut buf = Vec::with_capacity(32);
    buf.extend_from_slice(b"para");
    buf.write_u32::<BigEndian>(0).unwrap(); // reserved
    buf.write_u16::<BigEndian>(3).unwrap(); // function type 3 (Y = (aX+b)^g for X>=d else cX)
    buf.write_u16::<BigEndian>(0).unwrap(); // reserved
    buf.write_i32::<BigEndian>(to_s15_fixed16(2.4)).unwrap(); // g
    buf.write_i32::<BigEndian>(to_s15_fixed16(1.0 / 1.055)).unwrap(); // a
    buf.write_i32::<BigEndian>(to_s15_fixed16(0.055 / 1.055)).unwrap(); // b
    buf.write_i32::<BigEndian>(to_s15_fixed16(1.0 / 12.92)).unwrap(); // c
    buf.write_i32::<BigEndian>(to_s15_fixed16(0.04045)).unwrap(); // d
    buf
}

/// Constrói tag ICC `sf32` (s15Fixed16ArrayType) para matriz 3x3 (`chad`).
fn build_sf32_matrix_tag(mat: &Mat3) -> Vec<u8> {
    let mut buf = Vec::with_capacity(8 + 9 * 4);
    buf.extend_from_slice(b"sf32");
    buf.write_u32::<BigEndian>(0).unwrap();
    for row in mat {
        for &val in row {
            buf.write_i32::<BigEndian>(to_s15_fixed16(val)).unwrap();
        }
    }
    buf
}

/// Calcula matriz 3x3 de ganho cromático / saturação que preserva 100% o eixo neutro (soma das linhas == 1.0).
pub fn build_saturation_matrix(saturation_boost_percent: f64) -> Mat3 {
    // 0% -> fator 1.00 (identidade exata); 100% -> fator 1.45 (ganho cromático controlado sem clipping de cinzas)
    let boost = saturation_boost_percent.clamp(0.0, 100.0) / 100.0;
    let s = 1.0 + boost * 0.45;

    // Coeficientes de luminância BT.2020 (padrão nativo HDR10/Windows Advanced Color)
    const WR: f64 = 0.2627;
    const WG: f64 = 0.6780;
    const WB: f64 = 0.0593;

    let inv_s = 1.0 - s;
    [
        [inv_s * WR + s, inv_s * WG, inv_s * WB],
        [inv_s * WR, inv_s * WG + s, inv_s * WB],
        [inv_s * WR, inv_s * WG, inv_s * WB + s],
    ]
}

/// Gera a 1D LUT calibrada (identidade pura ou compensação suave de piso de preto / gamma 2.2 em baixas luzes).
fn build_1d_lut_values(entries: usize, sdr_gamma_fix: bool) -> Vec<f64> {
    let denom = (entries - 1) as f64;
    (0..entries)
        .map(|i| {
            let x = (i as f64) / denom;
            if !sdr_gamma_fix || i == 0 || i == entries - 1 {
                return x;
            }
            // Compensação sRGB-piecewise -> Gamma 2.2 pura apenas na região escura (evita cinzas lavados no Windows HDR)
            let srgb_linear = if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            };
            let gamma22_linear = x.powf(2.2);
            // Blenda 55% da correção nas sombras baixas e converge suavemente para identidade acima de 0.35
            let weight = if x < 0.35 {
                0.55 * (1.0 - (x / 0.35))
            } else {
                0.0
            };
            let target_linear = srgb_linear * (1.0 - weight) + gamma22_linear * weight;
            // Re-codifica para o domínio perceptual (sRGB) mantendo monotonicidade estrita
            let corrected = if target_linear <= 0.0031308 {
                target_linear * 12.92
            } else {
                1.055 * target_linear.powf(1.0 / 2.4) - 0.055
            };
            corrected.clamp(0.0, 1.0)
        })
        .collect()
}

/// Constrói a tag privada `MHC2` da Microsoft (Windows 11 HDR Hardware Calibration v2):
/// - Cabeçalho MHC2 (36 bytes): assinatura, reservado, lut_size, min_nits, max_nits, offsets
/// - Matriz 3x4 em S15Fixed16 (48 bytes)
/// - 3 blocos `sf32` (1D LUT R, G, B) em S15Fixed16
pub fn build_mhc2_tag(params: &CalibrationParameters) -> Vec<u8> {
    let lut_size = MHC2_LUT_ENTRIES;
    let lut_block_bytes = 8 + lut_size * 4;

    let matrix_offset: u32 = 36;
    let lut0_offset: u32 = matrix_offset + 48; // 3x4 * 4 bytes = 48
    let lut1_offset: u32 = lut0_offset + lut_block_bytes as u32;
    let lut2_offset: u32 = lut1_offset + lut_block_bytes as u32;

    let total_size = (lut2_offset as usize) + lut_block_bytes;
    let mut buf = Vec::with_capacity(total_size);

    // Header MHC2 (36 bytes)
    buf.extend_from_slice(b"MHC2");
    buf.write_u32::<BigEndian>(0).unwrap(); // reserved
    buf.write_u32::<BigEndian>(lut_size as u32).unwrap();
    buf.write_i32::<BigEndian>(to_s15_fixed16(params.min_nits.max(0.0)))
        .unwrap();
    buf.write_i32::<BigEndian>(to_s15_fixed16(params.max_nits.max(100.0)))
        .unwrap();
    buf.write_u32::<BigEndian>(matrix_offset).unwrap();
    buf.write_u32::<BigEndian>(lut0_offset).unwrap();
    buf.write_u32::<BigEndian>(lut1_offset).unwrap();
    buf.write_u32::<BigEndian>(lut2_offset).unwrap();

    // Matriz 3x4 (row-major, 4ª coluna = 0.0 offset)
    let sat_mat = build_saturation_matrix(params.saturation_boost);
    for row in &sat_mat {
        buf.write_i32::<BigEndian>(to_s15_fixed16(row[0])).unwrap();
        buf.write_i32::<BigEndian>(to_s15_fixed16(row[1])).unwrap();
        buf.write_i32::<BigEndian>(to_s15_fixed16(row[2])).unwrap();
        buf.write_i32::<BigEndian>(0).unwrap();
    }

    // 3 canais 1D LUT em formato ICC `sf32`
    let lut_values = build_1d_lut_values(lut_size, params.sdr_gamma_fix);
    for _channel in 0..3 {
        buf.extend_from_slice(b"sf32");
        buf.write_u32::<BigEndian>(0).unwrap();
        for &v in &lut_values {
            buf.write_i32::<BigEndian>(to_s15_fixed16(v)).unwrap();
        }
    }

    buf
}

/// Gera o binário completo de um perfil ICC v4 (`.icm`) em Big-Endian contendo todas as tags
/// obrigatórias (`desc`, `cprt`, `wtpt`, `bkpt`, `rXYZ`, `gXYZ`, `bXYZ`, `rTRC`, `gTRC`, `bTRC`,
/// `chad`, `lumi`) e a tag privada `MHC2` da Microsoft para calibração HDR nativa do Windows 11.
pub fn build_mhc2_icm_profile(
    profile_name: &str,
    primaries: &DisplayPrimaries,
    params: &CalibrationParameters,
) -> AppResult<Vec<u8>> {
    if params.max_nits < 80.0 || params.min_nits < 0.0 || params.min_nits >= params.max_nits {
        return Err(AppError::Mhc2Build(format!(
            "Limites de luminância inválidos: min={} nits, max={} nits",
            params.min_nits, params.max_nits
        )));
    }

    let (wp_xyz, chad, rgb_to_d50) = compute_rgb_to_pcs_d50(primaries);

    let bk_ratio = (params.min_nits / params.max_nits).clamp(0.0, 0.05);
    let bkpt_xyz = [
        D50_X * bk_ratio,
        D50_Y * bk_ratio,
        D50_Z * bk_ratio,
    ];

    let r_xyz = [rgb_to_d50[0][0], rgb_to_d50[1][0], rgb_to_d50[2][0]];
    let g_xyz = [rgb_to_d50[0][1], rgb_to_d50[1][1], rgb_to_d50[2][1]];
    let b_xyz = [rgb_to_d50[0][2], rgb_to_d50[1][2], rgb_to_d50[2][2]];
    let lumi_xyz = [0.0, params.max_nits, 0.0];

    let trc_tag = build_srgb_para_tag();

    let tags: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"desc", build_mluc_tag(profile_name)),
        (
            *b"cprt",
            build_mluc_tag("Generated by LumaSync HDR (Windows 11 MHC2 Calibration)"),
        ),
        (*b"wtpt", build_xyz_tag(wp_xyz)),
        (*b"bkpt", build_xyz_tag(bkpt_xyz)),
        (*b"rXYZ", build_xyz_tag(r_xyz)),
        (*b"gXYZ", build_xyz_tag(g_xyz)),
        (*b"bXYZ", build_xyz_tag(b_xyz)),
        (*b"rTRC", trc_tag.clone()),
        (*b"gTRC", trc_tag.clone()),
        (*b"bTRC", trc_tag),
        (*b"chad", build_sf32_matrix_tag(&chad)),
        (*b"lumi", build_xyz_tag(lumi_xyz)),
        (*b"MHC2", build_mhc2_tag(params)),
    ];

    let tag_count = tags.len() as u32;
    let header_size = 128usize;
    let tag_table_size = 4 + (tags.len() * 12);
    let mut current_offset = (header_size + tag_table_size + 3) & !3;

    let mut directory = Vec::with_capacity(tags.len());
    let mut payload = Vec::new();

    for (sig, data) in tags {
        let size = data.len() as u32;
        directory.push((sig, current_offset as u32, size));
        payload.extend_from_slice(&data);
        let pad = (4 - (data.len() % 4)) % 4;
        payload.extend(std::iter::repeat_n(0u8, pad));
        current_offset += data.len() + pad;
    }

    let total_profile_size = current_offset as u32;
    let mut icm = Vec::with_capacity(total_profile_size as usize);

    // === Cabeçalho ICC v4.3 (128 bytes, Big-Endian) ===
    icm.write_u32::<BigEndian>(total_profile_size).unwrap(); // 0..4: Profile size
    icm.extend_from_slice(b"MSFT"); // 4..8: Preferred CMM
    icm.write_u32::<BigEndian>(0x0430_0000).unwrap(); // 8..12: ICC v4.3.0.0
    icm.extend_from_slice(b"mntr"); // 12..16: Display device class
    icm.extend_from_slice(b"RGB "); // 16..20: Color space
    icm.extend_from_slice(b"XYZ "); // 20..24: PCS
    // 24..36: Date/Time (2026-01-01 00:00:00 UTC)
    icm.write_u16::<BigEndian>(2026).unwrap();
    icm.write_u16::<BigEndian>(1).unwrap();
    icm.write_u16::<BigEndian>(1).unwrap();
    icm.write_u16::<BigEndian>(0).unwrap();
    icm.write_u16::<BigEndian>(0).unwrap();
    icm.write_u16::<BigEndian>(0).unwrap();
    icm.extend_from_slice(b"acsp"); // 36..40: Profile signature
    icm.extend_from_slice(b"MSFT"); // 40..44: Primary platform
    icm.write_u32::<BigEndian>(0).unwrap(); // 44..48: Flags
    icm.extend_from_slice(b"LMHD"); // 48..52: Device manufacturer
    icm.write_u32::<BigEndian>(0).unwrap(); // 52..56: Device model
    icm.write_u64::<BigEndian>(0).unwrap(); // 56..64: Device attributes
    icm.write_u32::<BigEndian>(0).unwrap(); // 64..68: Perceptual rendering intent
    // 68..80: PCS Illuminant D50
    icm.write_i32::<BigEndian>(to_s15_fixed16(D50_X)).unwrap();
    icm.write_i32::<BigEndian>(to_s15_fixed16(D50_Y)).unwrap();
    icm.write_i32::<BigEndian>(to_s15_fixed16(D50_Z)).unwrap();
    icm.extend_from_slice(b"LMHD"); // 80..84: Creator signature
    icm.extend_from_slice(&[0u8; 16]); // 84..100: Profile ID
    icm.extend_from_slice(&[0u8; 28]); // 100..128: Reserved
    debug_assert_eq!(icm.len(), 128);

    // === Tag Table ===
    icm.write_u32::<BigEndian>(tag_count).unwrap();
    for (sig, offset, size) in &directory {
        icm.extend_from_slice(sig);
        icm.write_u32::<BigEndian>(*offset).unwrap();
        icm.write_u32::<BigEndian>(*size).unwrap();
    }

    // Alinhamento antes do payload das tags
    while icm.len() < ((header_size + tag_table_size + 3) & !3) {
        icm.push(0);
    }

    icm.extend_from_slice(&payload);
    debug_assert_eq!(icm.len(), total_profile_size as usize);

    Ok(icm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::dxgi_probe::ChromaticityPoint;
    use byteorder::ByteOrder;

    fn sample_primaries() -> DisplayPrimaries {
        DisplayPrimaries {
            red: ChromaticityPoint { x: 0.680, y: 0.320 },
            green: ChromaticityPoint { x: 0.265, y: 0.690 },
            blue: ChromaticityPoint { x: 0.150, y: 0.060 },
            white_point: ChromaticityPoint {
                x: 0.3127,
                y: 0.3290,
            },
        }
    }

    #[test]
    fn builds_valid_icc_v4_with_all_required_tags_and_mhc2_payload() {
        let params = CalibrationParameters {
            min_nits: 0.045,
            max_nits: 600.0,
            max_full_frame_nits: 420.0,
            saturation_boost: 22.0,
            sdr_content_brightness: 220.0,
            sdr_gamma_fix: true,
        };

        let icm = build_mhc2_icm_profile("LumaSync Odyssey G7 HDR", &sample_primaries(), &params)
            .expect("Construção do ICC v4 MHC2 deve ter sucesso");

        assert_eq!(BigEndian::read_u32(&icm[0..4]) as usize, icm.len());
        assert_eq!(&icm[8..12], &[0x04, 0x30, 0x00, 0x00]); // ICC v4.3
        assert_eq!(&icm[12..16], b"mntr");
        assert_eq!(&icm[16..20], b"RGB ");
        assert_eq!(&icm[20..24], b"XYZ ");
        assert_eq!(&icm[36..40], b"acsp");

        let tag_count = BigEndian::read_u32(&icm[128..132]) as usize;
        assert_eq!(tag_count, 13);

        let required = [
            *b"desc", *b"cprt", *b"wtpt", *b"bkpt", *b"rXYZ", *b"gXYZ", *b"bXYZ", *b"rTRC",
            *b"gTRC", *b"bTRC", *b"chad", *b"lumi", *b"MHC2",
        ];

        let mut mhc2_offset = 0usize;
        let mut chad_entry = (0usize, 0usize);
        let mut found_sigs = Vec::new();
        for i in 0..tag_count {
            let entry = 132 + i * 12;
            let mut sig = [0u8; 4];
            sig.copy_from_slice(&icm[entry..entry + 4]);
            let offset = BigEndian::read_u32(&icm[entry + 4..entry + 8]) as usize;
            let size = BigEndian::read_u32(&icm[entry + 8..entry + 12]) as usize;
            assert_eq!(offset % 4, 0, "Offset de tag deve estar alinhado em 4 bytes");
            assert!(offset + size <= icm.len());
            if sig == *b"MHC2" {
                mhc2_offset = offset;
            }
            if sig == *b"chad" {
                chad_entry = (offset, size);
            }
            found_sigs.push(sig);
        }

        for req in required {
            assert!(
                found_sigs.contains(&req),
                "Tag obrigatória ausente: {:?}",
                std::str::from_utf8(&req)
            );
        }

        // Valida tag obrigatória `chad` (Bradford 3x3 em sf32 Big-Endian, 44 bytes)
        let (chad_off, chad_size) = chad_entry;
        assert_eq!(chad_size, 44);
        assert_eq!(&icm[chad_off..chad_off + 4], b"sf32");
        let mut chad_mat = [[0.0f64; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                let idx = chad_off + 8 + (r * 3 + c) * 4;
                chad_mat[r][c] = BigEndian::read_i32(&icm[idx..idx + 4]) as f64 / 65536.0;
            }
        }
        let d65 = xy_to_xyz(0.3127, 0.3290);
        let adapted = mat3_mul_vec3(&chad_mat, d65);
        assert!((adapted[0] - D50_X).abs() < 0.002);
        assert!((adapted[1] - D50_Y).abs() < 0.002);
        assert!((adapted[2] - D50_Z).abs() < 0.002);

        // Valida layout interno da tag privada MHC2
        assert!(mhc2_offset > 0);
        assert_eq!(&icm[mhc2_offset..mhc2_offset + 4], b"MHC2");
        assert_eq!(
            BigEndian::read_u32(&icm[mhc2_offset + 8..mhc2_offset + 12]) as usize,
            MHC2_LUT_ENTRIES
        );
        let min_fixed = BigEndian::read_i32(&icm[mhc2_offset + 12..mhc2_offset + 16]);
        let max_fixed = BigEndian::read_i32(&icm[mhc2_offset + 16..mhc2_offset + 20]);
        assert!(((min_fixed as f64 / 65536.0) - 0.045).abs() < 0.001);
        assert!(((max_fixed as f64 / 65536.0) - 600.0).abs() < 0.01);

        let lut0_rel = BigEndian::read_u32(&icm[mhc2_offset + 24..mhc2_offset + 28]) as usize;
        assert_eq!(&icm[mhc2_offset + lut0_rel..mhc2_offset + lut0_rel + 4], b"sf32");
    }

    #[test]
    fn saturation_matrix_preserves_neutral_grays() {
        let mat = build_saturation_matrix(45.0);
        for row in &mat {
            let sum = row[0] + row[1] + row[2];
            assert!((sum - 1.0).abs() < 1e-9, "Soma da linha deve ser 1.0, obtido {sum}");
        }
    }
}
