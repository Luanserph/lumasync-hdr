use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine};
use png::chunk::ChunkType;

use crate::calibration::mhc2_builder::build_saturation_matrix;
use crate::error::{AppError, AppResult};

/// Dimensões leves para geração instantânea em memória (<5ms) com blocos geométricos nítidos.
const PATTERN_WIDTH: u32 = 640;
const PATTERN_HEIGHT: u32 = 360;

/// Chunk `cICP` padrão HDR10 / Windows Native HDR:
/// - Color Primaries = 9 (ITU-R BT.2020)
/// - Transfer Characteristics = 16 (SMPTE ST.2084 PQ)
/// - Matrix Coefficients = 0 (Identity RGB)
/// - Video Full Range Flag = 1 (Full Range 0..65535)
pub const CICP_BT2020_PQ_FULL: [u8; 4] = [9, 16, 0, 1];

/// Converte luminância absoluta em nits (`0.0..=10000.0 cd/m²`) para código 16-bit
/// na curva inversa PQ (SMPTE ST.2084 / ITU-R BT.2100).
#[inline]
pub fn nits_to_pq_u16(nits: f64) -> u16 {
    if nits <= 0.0 || !nits.is_finite() {
        return 0;
    }
    let y = (nits / 10000.0).clamp(0.0, 1.0);
    const M1: f64 = 2610.0 / 16384.0;
    const M2: f64 = (2523.0 / 4096.0) * 128.0;
    const C1: f64 = 3424.0 / 4096.0;
    const C2: f64 = (2413.0 / 4096.0) * 32.0;
    const C3: f64 = (2392.0 / 4096.0) * 32.0;

    let ym1 = y.powf(M1);
    let num = C1 + C2 * ym1;
    let den = 1.0 + C3 * ym1;
    let pq = (num / den).powf(M2).clamp(0.0, 1.0);
    (pq * 65535.0).round() as u16
}

#[inline]
fn write_rgb16_be(buf: &mut [u8], x: u32, y: u32, width: u32, r: u16, g: u16, b: u16) {
    let idx = ((y * width + x) as usize) * 6;
    let rb = r.to_be_bytes();
    let gb = g.to_be_bytes();
    let bb = b.to_be_bytes();
    buf[idx] = rb[0];
    buf[idx + 1] = rb[1];
    buf[idx + 2] = gb[0];
    buf[idx + 3] = gb[1];
    buf[idx + 4] = bb[0];
    buf[idx + 5] = bb[1];
}

fn fill_rect(
    buf: &mut [u8],
    width: u32,
    height: u32,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    r: u16,
    g: u16,
    b: u16,
) {
    let sx = x0.min(width);
    let ex = x1.min(width);
    let sy = y0.min(height);
    let ey = y1.min(height);
    for y in sy..ey {
        for x in sx..ex {
            write_rgb16_be(buf, x, y, width, r, g, b);
        }
    }
}

fn render_white_clip_pixels(buf: &mut [u8], width: u32, height: u32, max_nits: f64) {
    let peak = max_nits.clamp(120.0, 10000.0);
    let bg_pq = nits_to_pq_u16(peak);
    fill_rect(buf, width, height, 0, 0, width, height, bg_pq, bg_pq, bg_pq);

    // Grade 4x2: 75% a 108% de max_nits
    const RATIOS: [f64; 8] = [0.75, 0.82, 0.88, 0.93, 0.96, 0.99, 1.02, 1.08];
    let margin_x = (width as f64 * 0.05) as u32;
    let margin_y = (height as f64 * 0.09) as u32;
    let grid_w = width - 2 * margin_x;
    let grid_h = height - 2 * margin_y;
    let cell_w = grid_w / 4;
    let cell_h = grid_h / 2;

    // Moldura guia escura (~28% do pico) para localizar as células mesmo após clipping total
    let border_pq = nits_to_pq_u16(peak * 0.28);

    for (idx, &ratio) in RATIOS.iter().enumerate() {
        let col = (idx % 4) as u32;
        let row = (idx / 4) as u32;
        let cx = margin_x + col * cell_w;
        let cy = margin_y + row * cell_h;

        let pad_x = (cell_w as f64 * 0.07) as u32;
        let pad_top = (cell_h as f64 * 0.08) as u32;
        let pad_bot = (cell_h as f64 * 0.16) as u32;

        let bx0 = cx + pad_x;
        let by0 = cy + pad_top;
        let bx1 = cx + cell_w - pad_x;
        let by1 = cy + cell_h - pad_bot;

        fill_rect(buf, width, height, bx0, by0, bx1, by1, border_pq, border_pq, border_pq);

        let step_nits = peak * ratio;
        let outer_pq = nits_to_pq_u16(step_nits);
        let inner_pq = nits_to_pq_u16(step_nits + peak * 0.035);

        let b = 2u32;
        fill_rect(
            buf,
            width,
            height,
            bx0 + b,
            by0 + b,
            bx1 - b,
            by1 - b,
            outer_pq,
            outer_pq,
            outer_pq,
        );

        let bw = bx1.saturating_sub(bx0);
        let bh = by1.saturating_sub(by0);
        let ix0 = bx0 + bw / 4;
        let ix1 = bx1 - bw / 4;
        let iy0 = by0 + bh / 4;
        let iy1 = by1 - bh / 4;
        fill_rect(buf, width, height, ix0, iy0, ix1, iy1, inner_pq, inner_pq, inner_pq);
    }
}

fn render_black_detail_pixels(buf: &mut [u8], width: u32, height: u32, min_nits: f64) {
    // Fundo preto absoluto (0.0 nits -> PQ 0)
    buf.fill(0);

    let floor_nits = min_nits.clamp(0.0, 5.0);
    const DELTAS: [f64; 8] = [0.000, 0.005, 0.015, 0.040, 0.100, 0.250, 0.600, 1.500];

    let margin_x = (width as f64 * 0.05) as u32;
    let margin_y = (height as f64 * 0.09) as u32;
    let grid_w = width - 2 * margin_x;
    let grid_h = height - 2 * margin_y;
    let cell_w = grid_w / 4;
    let cell_h = grid_h / 2;

    // Marca guia sutil de 1px em 0.7 nits nos cantos externos para localizar blocos ultra-escuros
    let tick_pq = nits_to_pq_u16(0.7);

    for (idx, &delta) in DELTAS.iter().enumerate() {
        let col = (idx % 4) as u32;
        let row = (idx / 4) as u32;
        let cx = margin_x + col * cell_w;
        let cy = margin_y + row * cell_h;

        let pad_x = (cell_w as f64 * 0.07) as u32;
        let pad_top = (cell_h as f64 * 0.08) as u32;
        let pad_bot = (cell_h as f64 * 0.16) as u32;

        let bx0 = cx + pad_x;
        let by0 = cy + pad_top;
        let bx1 = cx + cell_w - pad_x;
        let by1 = cy + cell_h - pad_bot;

        let patch_nits = floor_nits + delta;
        let inner_nits = patch_nits + (patch_nits * 0.35).max(0.004);
        let outer_pq = nits_to_pq_u16(patch_nits);
        let inner_pq = nits_to_pq_u16(inner_nits);

        fill_rect(buf, width, height, bx0, by0, bx1, by1, outer_pq, outer_pq, outer_pq);

        let bw = bx1.saturating_sub(bx0);
        let bh = by1.saturating_sub(by0);
        let ix0 = bx0 + bw / 4;
        let ix1 = bx1 - bw / 4;
        let iy0 = by0 + bh / 4;
        let iy1 = by1 - bh / 4;
        fill_rect(buf, width, height, ix0, iy0, ix1, iy1, inner_pq, inner_pq, inner_pq);

        // Pequena marcação de canto (6px) fora do patch para referência visual em sala escura
        fill_rect(buf, width, height, bx0.saturating_sub(2), by0.saturating_sub(2), bx0 + 4, by0.saturating_sub(1), tick_pq, tick_pq, tick_pq);
        fill_rect(buf, width, height, bx1.saturating_sub(4), by0.saturating_sub(2), bx1 + 2, by0.saturating_sub(1), tick_pq, tick_pq, tick_pq);
    }
}

fn render_gamut_pixels(
    buf: &mut [u8],
    width: u32,
    height: u32,
    min_nits: f64,
    max_nits: f64,
    saturation_boost: f64,
    sdr_nits: f64,
) {
    let bg = nits_to_pq_u16(1.5);
    fill_rect(buf, width, height, 0, 0, width, height, bg, bg, bg);

    let mat = build_saturation_matrix(saturation_boost);
    let apply_mat = |rgb: [f64; 3]| -> (u16, u16, u16) {
        let r = (mat[0][0] * rgb[0] + mat[0][1] * rgb[1] + mat[0][2] * rgb[2]).max(0.0);
        let g = (mat[1][0] * rgb[0] + mat[1][1] * rgb[1] + mat[1][2] * rgb[2]).max(0.0);
        let b = (mat[2][0] * rgb[0] + mat[2][1] * rgb[1] + mat[2][2] * rgb[2]).max(0.0);
        (nits_to_pq_u16(r), nits_to_pq_u16(g), nits_to_pq_u16(b))
    };

    let margin_x = (width as f64 * 0.05) as u32;
    let usable_w = width - 2 * margin_x;

    // Faixa superior: rampa neutra 12 degraus (min_nits -> sdr_nits)
    let ramp_y0 = (height as f64 * 0.09) as u32;
    let ramp_y1 = (height as f64 * 0.34) as u32;
    for step in 0..12u32 {
        let x0 = margin_x + (usable_w * step) / 12;
        let x1 = margin_x + (usable_w * (step + 1)) / 12;
        let t = (step as f64) / 11.0;
        let nits = min_nits + t * t * sdr_nits;
        let (r, g, b) = apply_mat([nits, nits, nits]);
        fill_rect(buf, width, height, x0, ramp_y0, x1, ramp_y1, r, g, b);
    }

    // Faixa inferior: 6 amostras BT.2020 (metade superior em SDR nits, metade inferior em HDR 70% de max_nits)
    const SWATCHES: [[f64; 3]; 6] = [
        [1.0, 0.06, 0.06], // Vermelho
        [0.06, 1.0, 0.08], // Verde
        [0.06, 0.18, 1.0], // Azul
        [0.06, 0.94, 1.0], // Ciano
        [0.95, 0.08, 0.95], // Magenta
        [1.0, 0.90, 0.06], // Amarelo
    ];

    let sw_y0 = (height as f64 * 0.44) as u32;
    let sw_ymid = (height as f64 * 0.65) as u32;
    let sw_y1 = (height as f64 * 0.86) as u32;
    let hdr_swatch_nits = (max_nits * 0.70).clamp(sdr_nits, 4000.0);

    for (i, base) in SWATCHES.iter().enumerate() {
        let idx = i as u32;
        let cell_x0 = margin_x + (usable_w * idx) / 6;
        let cell_x1 = margin_x + (usable_w * (idx + 1)) / 6;
        let x0 = cell_x0 + 4;
        let x1 = cell_x1.saturating_sub(4);

        let (r_sdr, g_sdr, b_sdr) =
            apply_mat([base[0] * sdr_nits, base[1] * sdr_nits, base[2] * sdr_nits]);
        fill_rect(buf, width, height, x0, sw_y0, x1, sw_ymid, r_sdr, g_sdr, b_sdr);

        let (r_hdr, g_hdr, b_hdr) = apply_mat([
            base[0] * hdr_swatch_nits,
            base[1] * hdr_swatch_nits,
            base[2] * hdr_swatch_nits,
        ]);
        fill_rect(buf, width, height, x0, sw_ymid, x1, sw_y1, r_hdr, g_hdr, b_hdr);
    }
}

/// Gera em memória um PNG RGB 16-bit codificado na curva inversa PQ (SMPTE ST.2084)
/// contendo o chunk `cICP` `[9, 16, 0, 1]` (BT.2020 / ST.2084 PQ / RGB / Full Range).
pub fn render_hdr_png_bytes(
    pattern_type: &str,
    min_nits: f64,
    max_nits: f64,
    saturation_boost: Option<f64>,
    sdr_nits: Option<f64>,
) -> AppResult<Vec<u8>> {
    let mut pixels = vec![0u8; (PATTERN_WIDTH * PATTERN_HEIGHT * 6) as usize];

    match pattern_type {
        "white_clip" => render_white_clip_pixels(&mut pixels, PATTERN_WIDTH, PATTERN_HEIGHT, max_nits),
        "black_detail" => {
            render_black_detail_pixels(&mut pixels, PATTERN_WIDTH, PATTERN_HEIGHT, min_nits)
        }
        "gamut" => render_gamut_pixels(
            &mut pixels,
            PATTERN_WIDTH,
            PATTERN_HEIGHT,
            min_nits,
            max_nits,
            saturation_boost.unwrap_or(0.0),
            sdr_nits.unwrap_or(200.0).clamp(80.0, 480.0),
        ),
        other => {
            return Err(AppError::Mhc2Build(format!(
                "Padrão de teste HDR desconhecido: '{other}'"
            )));
        }
    }

    let mut out = Vec::with_capacity(16 * 1024);
    {
        let mut encoder = png::Encoder::new(&mut out, PATTERN_WIDTH, PATTERN_HEIGHT);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder.set_compression(png::Compression::Fast);

        let mut writer = encoder
            .write_header()
            .map_err(|e| AppError::Mhc2Build(format!("Falha ao escrever cabeçalho PNG HDR: {e}")))?;

        // Chunk `cICP` antes de IDAT ativa o pipeline HDR10 PQ nativo do Chromium/WebView2
        writer
            .write_chunk(ChunkType(*b"cICP"), &CICP_BT2020_PQ_FULL)
            .map_err(|e| AppError::Mhc2Build(format!("Falha ao gravar chunk cICP no PNG: {e}")))?;

        writer
            .write_image_data(&pixels)
            .map_err(|e| AppError::Mhc2Build(format!("Falha ao gravar pixels 16-bit PNG: {e}")))?;
    }

    Ok(out)
}

/// Retorna o PNG HDR 16-bit com `cICP` pronto como Data URI `data:image/png;base64,...` para `<img>`.
pub fn render_hdr_png_data_url(
    pattern_type: &str,
    min_nits: f64,
    max_nits: f64,
    saturation_boost: Option<f64>,
    sdr_nits: Option<f64>,
) -> AppResult<String> {
    let bytes = render_hdr_png_bytes(pattern_type, min_nits, max_nits, saturation_boost, sdr_nits)?;
    Ok(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&bytes)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use byteorder::{BigEndian, ByteOrder};

    #[test]
    fn smpte_st2084_pq_curve_matches_reference_values() {
        assert_eq!(nits_to_pq_u16(0.0), 0);
        assert_eq!(nits_to_pq_u16(10000.0), 65535);

        // 100 nits ~= 0.50808 * 65535 ~= 33297
        let pq100 = nits_to_pq_u16(100.0);
        assert!((pq100 as i32 - 33297).abs() <= 5, "pq100 = {pq100}");

        // 400 nits ~= 0.65258 * 65535 ~= 42767
        let pq400 = nits_to_pq_u16(400.0);
        assert!((pq400 as i32 - 42767).abs() <= 5, "pq400 = {pq400}");

        // 1000 nits ~= 0.75183 * 65535 ~= 49271
        let pq1000 = nits_to_pq_u16(1000.0);
        assert!((pq1000 as i32 - 49271).abs() <= 5, "pq1000 = {pq1000}");
    }

    #[test]
    fn generates_valid_16bit_rgb_png_with_cicp_chunk_before_idat() {
        for pattern in ["white_clip", "black_detail", "gamut"] {
            let png_bytes =
                render_hdr_png_bytes(pattern, 0.30, 390.0, Some(14.0), Some(200.0))
                    .expect("PNG HDR deve ser gerado");

            // Assinatura PNG válida
            assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");

            // Percorre chunks verificando IHDR 16-bit RGB e cICP [9, 16, 0, 1] antes de IDAT
            let mut pos = 8usize;
            let mut found_cicp = false;
            let mut found_idat = false;
            while pos + 12 <= png_bytes.len() {
                let len = BigEndian::read_u32(&png_bytes[pos..pos + 4]) as usize;
                let ctype = &png_bytes[pos + 4..pos + 8];
                let data = &png_bytes[pos + 8..pos + 8 + len];

                if ctype == b"IHDR" {
                    assert_eq!(data[8], 16, "Bit depth deve ser 16-bit");
                    assert_eq!(data[9], 2, "Color type deve ser RGB (2)");
                } else if ctype == b"cICP" {
                    assert!(!found_idat, "Chunk cICP deve aparecer antes de IDAT");
                    assert_eq!(data, &[9, 16, 0, 1]);
                    found_cicp = true;
                } else if ctype == b"IDAT" {
                    found_idat = true;
                }

                pos += 12 + len;
            }

            assert!(found_cicp, "Chunk cICP ausente no padrão {pattern}");
            assert!(found_idat, "Chunk IDAT ausente no padrão {pattern}");
        }
    }
}
