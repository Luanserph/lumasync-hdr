use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::calibration::mhc2_builder::build_saturation_matrix;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HdrTestWindowParams {
    pub pattern_type: String,
    pub min_nits: f64,
    pub max_nits: f64,
    pub saturation_boost: f64,
    pub sdr_nits: f64,
    pub hmonitor: isize,
}

/// Converte luminância absoluta em `nits` (`0.0..=10000.0`) para sinal elétrico PQ (`0.0..=1.0`)
/// usando a função inversa exata SMPTE ST.2084.
#[inline]
pub fn nits_to_pq(nits: f64) -> f64 {
    if nits <= 0.0 || !nits.is_finite() {
        return 0.0;
    }
    let l = (nits / 10000.0).clamp(0.0, 1.0);
    const M1: f64 = 0.1593017578125;
    const M2: f64 = 78.84375;
    const C1: f64 = 0.8359375;
    const C2: f64 = 18.8515625;
    const C3: f64 = 18.6875;

    let lm1 = l.powf(M1);
    ((C1 + C2 * lm1) / (1.0 + C3 * lm1))
        .powf(M2)
        .clamp(0.0, 1.0)
}

/// Converte luminância absoluta (0..=10000 nits) para código 10-bit PQ ST.2084 (`0..=1023`).
#[inline]
pub fn nits_to_pq_u10(nits: f64) -> u32 {
    (nits_to_pq(nits) * 1023.0).round() as u32
}

/// Empacota canais R/G/B de 10 bits em `DXGI_FORMAT_R10G10B10A2_UNORM` (little-endian `u32`).
#[inline]
pub fn pack_r10g10b10a2(r10: u32, g10: u32, b10: u32) -> u32 {
    (0b11u32 << 30) | ((b10 & 0x3FF) << 20) | ((g10 & 0x3FF) << 10) | (r10 & 0x3FF)
}

#[inline]
fn fill_rect_u32(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    color: u32,
) {
    let sx = x0.min(width);
    let ex = x1.min(width);
    let sy = y0.min(height);
    let ey = y1.min(height);
    for y in sy..ey {
        let row_start = y * width;
        for x in sx..ex {
            pixels[row_start + x] = color;
        }
    }
}

/// Desenha uma borda fina de exatamente 1 px ao redor do retângulo `[x0, x1) x [y0, y1)`.
#[inline]
fn draw_rect_border_1px(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    color: u32,
) {
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    fill_rect_u32(pixels, width, height, x0, y0, x1, y0 + 1, color); // topo
    fill_rect_u32(pixels, width, height, x0, y1 - 1, x1, y1, color); // base
    fill_rect_u32(pixels, width, height, x0, y0, x0 + 1, y1, color); // esquerda
    fill_rect_u32(pixels, width, height, x1 - 1, y0, x1, y1, color); // direita
}

/// Fonte bitmap 5x7 compacta para legendas nítidas diretamente no backbuffer DXGI 10-bit PQ.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        _ => [0x00; 7],
    }
}

fn draw_text(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    scale: usize,
    text: &str,
    fg: u32,
    bg: Option<u32>,
) {
    let char_w = 6 * scale;
    let char_h = 7 * scale;
    if let Some(bg_col) = bg {
        let pad = scale * 2;
        let total_w = text.len() * char_w + pad * 2;
        fill_rect_u32(
            pixels,
            width,
            height,
            x.saturating_sub(pad),
            y.saturating_sub(scale),
            x + total_w,
            y + char_h + scale,
            bg_col,
        );
    }
    for (ci, ch) in text.chars().enumerate() {
        let bitmap = glyph_5x7(ch);
        let cx = x + ci * char_w;
        for (row, &bits) in bitmap.iter().enumerate() {
            for col in 0..5 {
                if (bits & (1 << (4 - col))) != 0 {
                    fill_rect_u32(
                        pixels,
                        width,
                        height,
                        cx + col * scale,
                        y + row * scale,
                        cx + (col + 1) * scale,
                        y + (row + 1) * scale,
                        fg,
                    );
                }
            }
        }
    }
}

/// Renderiza os blocos PQ ST.2084 reais diretamente em um buffer `R10G10B10A2_UNORM`.
pub fn render_pq10_pattern(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    params: &HdrTestWindowParams,
) {
    let min_nits = params.min_nits.clamp(0.0, 5.0);
    let max_nits = params.max_nits.clamp(120.0, 10000.0);
    let sdr_nits = params.sdr_nits.clamp(80.0, 480.0);

    let bar_h = 42usize.min(height / 8);
    let bar_bg = pack_r10g10b10a2(nits_to_pq_u10(4.0), nits_to_pq_u10(5.0), nits_to_pq_u10(8.0));
    let text_fg = pack_r10g10b10a2(
        nits_to_pq_u10(140.0),
        nits_to_pq_u10(160.0),
        nits_to_pq_u10(170.0),
    );
    let label_bg = pack_r10g10b10a2(nits_to_pq_u10(2.0), nits_to_pq_u10(2.0), nits_to_pq_u10(3.0));

    match params.pattern_type.as_str() {
        "black_detail" => {
            // Fundo preto absoluto (0.0 nits -> PQ 0)
            let black = pack_r10g10b10a2(0, 0, 0);
            pixels.fill(black);

            const DELTAS: [f64; 8] = [0.000, 0.005, 0.015, 0.040, 0.100, 0.250, 0.600, 1.500];
            let margin_x = width / 20;
            let top = bar_h + height / 24;
            let usable_w = width.saturating_sub(2 * margin_x);
            let usable_h = height.saturating_sub(top + height / 24);
            let cell_w = usable_w / 4;
            let cell_h = usable_h / 2;

            let dim_text = pack_r10g10b10a2(
                nits_to_pq_u10(25.0),
                nits_to_pq_u10(28.0),
                nits_to_pq_u10(32.0),
            );
            // Borda guia fina 1px sutil em 1.2 nits para localizar blocos próximos ao preto
            let shadow_border_pq = nits_to_pq_u10(1.2);
            let shadow_border =
                pack_r10g10b10a2(shadow_border_pq, shadow_border_pq, shadow_border_pq);

            for (idx, &delta) in DELTAS.iter().enumerate() {
                let col = idx % 4;
                let row = idx / 4;
                let cx = margin_x + col * cell_w;
                let cy = top + row * cell_h;

                let pad_x = cell_w / 14;
                let pad_top = cell_h / 14;
                let pad_bot = cell_h / 5;

                let bx0 = cx + pad_x;
                let by0 = cy + pad_top;
                let bx1 = cx + cell_w - pad_x;
                let by1 = cy + cell_h - pad_bot;

                let patch_nits = min_nits + delta;
                let inner_nits = patch_nits + (patch_nits * 0.35).max(0.004);
                let outer_pq = nits_to_pq_u10(patch_nits);
                let inner_pq = nits_to_pq_u10(inner_nits);
                let outer_col = pack_r10g10b10a2(outer_pq, outer_pq, outer_pq);
                let inner_col = pack_r10g10b10a2(inner_pq, inner_pq, inner_pq);

                fill_rect_u32(pixels, width, height, bx0, by0, bx1, by1, outer_col);

                let bw = bx1.saturating_sub(bx0);
                let bh = by1.saturating_sub(by0);
                fill_rect_u32(
                    pixels,
                    width,
                    height,
                    bx0 + bw / 4,
                    by0 + bh / 4,
                    bx1 - bw / 4,
                    by1 - bh / 4,
                    inner_col,
                );

                draw_rect_border_1px(pixels, width, height, bx0, by0, bx1, by1, shadow_border);

                let lbl = if patch_nits < 0.1 {
                    format!("{:.4} NITS", patch_nits)
                } else {
                    format!("{:.3} NITS", patch_nits)
                };
                draw_text(pixels, width, height, bx0 + 6, by1 + 8, 2, &lbl, dim_text, None);
            }

            fill_rect_u32(pixels, width, height, 0, 0, width, bar_h, bar_bg);
            let title = format!(
                "DETALHES PRETO MIN {:.4}N | ESPACO: ALTERNAR | ESC/CLIQUE: FECHAR",
                min_nits
            );
            draw_text(pixels, width, height, 18, 14, 2, &title, dim_text, None);
        }
        "gamut" => {
            let bg_pq = nits_to_pq_u10(1.5);
            pixels.fill(pack_r10g10b10a2(bg_pq, bg_pq, bg_pq));

            let mat = build_saturation_matrix(params.saturation_boost);
            let apply = |rgb: [f64; 3]| -> u32 {
                let r = (mat[0][0] * rgb[0] + mat[0][1] * rgb[1] + mat[0][2] * rgb[2]).max(0.0);
                let g = (mat[1][0] * rgb[0] + mat[1][1] * rgb[1] + mat[1][2] * rgb[2]).max(0.0);
                let b = (mat[2][0] * rgb[0] + mat[2][1] * rgb[1] + mat[2][2] * rgb[2]).max(0.0);
                pack_r10g10b10a2(nits_to_pq_u10(r), nits_to_pq_u10(g), nits_to_pq_u10(b))
            };

            let margin_x = width / 20;
            let usable_w = width.saturating_sub(2 * margin_x);

            let ramp_y0 = bar_h + height / 14;
            let ramp_y1 = ramp_y0 + height / 5;
            for step in 0..12usize {
                let x0 = margin_x + (usable_w * step) / 12;
                let x1 = margin_x + (usable_w * (step + 1)) / 12;
                let t = (step as f64) / 11.0;
                let nits = min_nits + t * t * sdr_nits;
                fill_rect_u32(
                    pixels,
                    width,
                    height,
                    x0,
                    ramp_y0,
                    x1,
                    ramp_y1,
                    apply([nits, nits, nits]),
                );
            }

            const SWATCHES: [[f64; 3]; 6] = [
                [1.0, 0.05, 0.05],
                [0.05, 1.0, 0.08],
                [0.05, 0.16, 1.0],
                [0.05, 0.94, 1.0],
                [0.95, 0.08, 0.95],
                [1.0, 0.90, 0.05],
            ];
            let sw_y0 = ramp_y1 + height / 12;
            let sw_y1 = height.saturating_sub(height / 10);
            let sw_mid = (sw_y0 + sw_y1) / 2;
            let hdr_nits = (max_nits * 0.72).clamp(sdr_nits, 4000.0);

            for (i, base) in SWATCHES.iter().enumerate() {
                let x0 = margin_x + (usable_w * i) / 6 + 6;
                let x1 = margin_x + (usable_w * (i + 1)) / 6 - 6;
                fill_rect_u32(
                    pixels,
                    width,
                    height,
                    x0,
                    sw_y0,
                    x1,
                    sw_mid,
                    apply([base[0] * sdr_nits, base[1] * sdr_nits, base[2] * sdr_nits]),
                );
                fill_rect_u32(
                    pixels,
                    width,
                    height,
                    x0,
                    sw_mid,
                    x1,
                    sw_y1,
                    apply([base[0] * hdr_nits, base[1] * hdr_nits, base[2] * hdr_nits]),
                );
            }

            fill_rect_u32(pixels, width, height, 0, 0, width, bar_h, bar_bg);
            let title = format!(
                "GAMUT BT.2020 +{:.0}% SAT | ESPACO: ALTERNAR | ESC/CLIQUE: FECHAR",
                params.saturation_boost
            );
            draw_text(pixels, width, height, 18, 14, 2, &title, text_fg, None);
        }
        _ => {
            // === WHITE CLIP (75% a 108% de max_nits em PQ ST.2084 real) ===
            let peak_pq = nits_to_pq_u10(max_nits);
            pixels.fill(pack_r10g10b10a2(peak_pq, peak_pq, peak_pq));

            const RATIOS: [f64; 8] = [0.75, 0.82, 0.88, 0.93, 0.96, 0.99, 1.02, 1.08];
            let margin_x = width / 20;
            let top = bar_h + height / 24;
            let usable_w = width.saturating_sub(2 * margin_x);
            let usable_h = height.saturating_sub(top + height / 24);
            let cell_w = usable_w / 4;
            let cell_h = usable_h / 2;

            // Borda fina de referência de 1 px em exatos 200 nits PQ para manter posição visível após clipping
            let ref_border_pq = nits_to_pq_u10(200.0);
            let ref_border_col = pack_r10g10b10a2(ref_border_pq, ref_border_pq, ref_border_pq);

            for (idx, &ratio) in RATIOS.iter().enumerate() {
                let col = idx % 4;
                let row = idx / 4;
                let cx = margin_x + col * cell_w;
                let cy = top + row * cell_h;

                let pad_x = cell_w / 14;
                let pad_top = cell_h / 14;
                let pad_bot = cell_h / 5;

                let bx0 = cx + pad_x;
                let by0 = cy + pad_top;
                let bx1 = cx + cell_w - pad_x;
                let by1 = cy + cell_h - pad_bot;

                let step_nits = max_nits * ratio;
                let outer_pq = nits_to_pq_u10(step_nits);
                let inner_pq = nits_to_pq_u10(step_nits + max_nits * 0.035);
                let outer_col = pack_r10g10b10a2(outer_pq, outer_pq, outer_pq);
                let inner_col = pack_r10g10b10a2(inner_pq, inner_pq, inner_pq);

                fill_rect_u32(pixels, width, height, bx0, by0, bx1, by1, outer_col);

                let bw = bx1.saturating_sub(bx0);
                let bh = by1.saturating_sub(by0);
                fill_rect_u32(
                    pixels,
                    width,
                    height,
                    bx0 + bw / 4,
                    by0 + bh / 4,
                    bx1 - bw / 4,
                    by1 - bh / 4,
                    inner_col,
                );

                // Borda fina de 1 px em 200 nits PQ ao redor de cada quadrado de teste
                draw_rect_border_1px(pixels, width, height, bx0, by0, bx1, by1, ref_border_col);

                let lbl = format!(
                    "{}% {}N",
                    (ratio * 100.0).round() as u32,
                    step_nits.round() as u32
                );
                draw_text(
                    pixels,
                    width,
                    height,
                    bx0 + 8,
                    by1 + 8,
                    2,
                    &lbl,
                    text_fg,
                    Some(label_bg),
                );
            }

            fill_rect_u32(pixels, width, height, 0, 0, width, bar_h, bar_bg);
            let title = format!(
                "CLIPPING BRANCO ALVO {:.0}N | ESPACO: ALTERNAR | ESC/CLIQUE: FECHAR",
                max_nits
            );
            draw_text(pixels, width, height, 18, 14, 2, &title, text_fg, None);
        }
    }
}

#[cfg(windows)]
mod win_hdr_window {
    use super::*;
    use windows::{
        core::{Interface, PCWSTR},
        Win32::{
            Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
            Graphics::{
                Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0},
                Direct3D11::{
                    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
                    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_WRITE, D3D11_SDK_VERSION,
                    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
                },
                Dxgi::{
                    Common::{
                        DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
                        DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_SAMPLE_DESC,
                    },
                    IDXGIDevice, IDXGIFactory2, IDXGISwapChain3, IDXGISwapChain4,
                    DXGI_HDR_METADATA_HDR10, DXGI_HDR_METADATA_TYPE_HDR10, DXGI_PRESENT,
                    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    DXGI_USAGE_RENDER_TARGET_OUTPUT,
                },
                Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO},
            },
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                GetSystemMetrics, IsWindow, PostMessageW, PostQuitMessage, RegisterClassExW,
                SetForegroundWindow, ShowWindow, TranslateMessage, UnregisterClassW, MSG,
                SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_DESTROY,
                WM_KEYDOWN, WM_LBUTTONDOWN, WM_RBUTTONDOWN, WNDCLASSEXW, WS_EX_TOPMOST, WS_POPUP,
                WS_VISIBLE,
            },
        },
    };

    const HDR_WND_CLASS: &str = "LumaSyncNativeDxgiHdr10Window";
    const WM_LUMASYNC_REDRAW: u32 = WM_APP + 1;
    const VK_ESCAPE_CODE: usize = 0x1B;
    const VK_SPACE_CODE: usize = 0x20;

    /// Evita múltiplas janelas DXGI simultâneas com abertura 100% não-bloqueante.
    static WINDOW_RUNNING: AtomicBool = AtomicBool::new(false);
    static ACTIVE_HWND: AtomicIsize = AtomicIsize::new(0);
    static SHARED_PARAMS: OnceLock<Mutex<Option<HdrTestWindowParams>>> = OnceLock::new();

    fn shared_params() -> &'static Mutex<Option<HdrTestWindowParams>> {
        SHARED_PARAMS.get_or_init(|| Mutex::new(None))
    }

    /// Guard RAII que garante a limpeza de `ACTIVE_HWND` e `WINDOW_RUNNING` ao encerrar a thread.
    struct RunningFlagGuard;

    impl Drop for RunningFlagGuard {
        fn drop(&mut self) {
            ACTIVE_HWND.store(0, Ordering::SeqCst);
            WINDOW_RUNNING.store(false, Ordering::SeqCst);
        }
    }

    /// Guard RAII que garante `DestroyWindow` e `UnregisterClassW` ao sair do loop da janela nativa.
    struct NativeHdrWindowGuard {
        hwnd: HWND,
        class_wide: Vec<u16>,
        hinstance: HINSTANCE,
    }

    impl NativeHdrWindowGuard {
        fn create_centered(hmonitor_raw: isize) -> AppResult<(Self, u32, u32)> {
            let class_wide: Vec<u16> = HDR_WND_CLASS
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let hmodule = unsafe { GetModuleHandleW(PCWSTR::null()) }
                .map_err(|e| AppError::Dxgi(format!("GetModuleHandleW falhou: {e}")))?;
            let hinstance = HINSTANCE(hmodule.0);

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(hdr_wndproc),
                hInstance: hinstance,
                lpszClassName: PCWSTR(class_wide.as_ptr()),
                ..Default::default()
            };

            let _ = unsafe { RegisterClassExW(&wc) };

            let (mon_x, mon_y, mon_w, mon_h) = resolve_monitor_rect(hmonitor_raw)?;
            let top_clearance = 64i32;
            let bottom_clearance = 168i32;
            let win_w = ((mon_w as f64) * 0.84)
                .round()
                .clamp(640.0, (mon_w - 48).max(640) as f64) as i32;
            let max_h = (mon_h - top_clearance - bottom_clearance).max(360);
            let win_h = ((mon_h as f64) * 0.68).round().clamp(360.0, max_h as f64) as i32;
            let win_x = mon_x + (mon_w - win_w) / 2;
            let win_y = mon_y + top_clearance + ((max_h - win_h) / 2).max(0);

            let title_wide: Vec<u16> = "LumaSync HDR10 Native Pattern"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(WS_EX_TOPMOST.0),
                    PCWSTR(class_wide.as_ptr()),
                    PCWSTR(title_wide.as_ptr()),
                    WS_POPUP | WS_VISIBLE,
                    win_x,
                    win_y,
                    win_w,
                    win_h,
                    HWND::default(),
                    None,
                    hinstance,
                    None,
                )
            }
            .map_err(|e| {
                AppError::Dxgi(format!("CreateWindowExW falhou para janela HDR10: {e}"))
            })?;

            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }

            Ok((
                Self {
                    hwnd,
                    class_wide,
                    hinstance,
                },
                win_w as u32,
                win_h as u32,
            ))
        }
    }

    impl Drop for NativeHdrWindowGuard {
        fn drop(&mut self) {
            if !self.hwnd.0.is_null() {
                unsafe {
                    if IsWindow(self.hwnd).as_bool() {
                        let _ = DestroyWindow(self.hwnd);
                    }
                }
            }
            unsafe {
                let _ = UnregisterClassW(PCWSTR(self.class_wide.as_ptr()), self.hinstance);
            }
        }
    }

    fn resolve_monitor_rect(hmonitor_raw: isize) -> AppResult<(i32, i32, i32, i32)> {
        if hmonitor_raw != 0 {
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let ok = unsafe {
                GetMonitorInfoW(HMONITOR(hmonitor_raw as *mut core::ffi::c_void), &mut info)
            };
            if ok.as_bool() {
                let r = info.rcMonitor;
                return Ok((r.left, r.top, r.right - r.left, r.bottom - r.top));
            }
        }
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1280);
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(720);
        Ok((0, 0, w, h))
    }

    struct DxgiHdr10Renderer {
        context: ID3D11DeviceContext,
        swap_chain3: IDXGISwapChain3,
        swap_chain4: Option<IDXGISwapChain4>,
        staging: ID3D11Texture2D,
        width: u32,
        height: u32,
        cpu_pixels: Vec<u32>,
    }

    impl DxgiHdr10Renderer {
        fn new(hwnd: HWND, width: u32, height: u32) -> AppResult<Self> {
            let feature_levels = [D3D_FEATURE_LEVEL_11_0];
            let mut device_opt: Option<ID3D11Device> = None;
            let mut context_opt: Option<ID3D11DeviceContext> = None;

            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device_opt),
                    None,
                    Some(&mut context_opt),
                )
            }
            .map_err(|e| AppError::Dxgi(format!("D3D11CreateDevice falhou: {e}")))?;

            let device = device_opt
                .ok_or_else(|| AppError::Dxgi("ID3D11Device não retornado".to_string()))?;
            let context = context_opt
                .ok_or_else(|| AppError::Dxgi("ID3D11DeviceContext não retornado".to_string()))?;

            let dxgi_device: IDXGIDevice = device
                .cast()
                .map_err(|e| AppError::Dxgi(format!("Cast IDXGIDevice falhou: {e}")))?;
            let adapter = unsafe { dxgi_device.GetAdapter() }
                .map_err(|e| AppError::Dxgi(format!("IDXGIDevice::GetAdapter falhou: {e}")))?;
            let factory2: IDXGIFactory2 = unsafe { adapter.GetParent() }.map_err(|e| {
                AppError::Dxgi(format!("IDXGIAdapter::GetParent(IDXGIFactory2) falhou: {e}"))
            })?;

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_R10G10B10A2_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };

            let swap_chain1 =
                unsafe { factory2.CreateSwapChainForHwnd(&device, hwnd, &sc_desc, None, None) }
                    .map_err(|e| {
                        AppError::Dxgi(format!(
                            "CreateSwapChainForHwnd(R10G10B10A2_UNORM) falhou: {e}"
                        ))
                    })?;

            let swap_chain3: IDXGISwapChain3 = swap_chain1
                .cast()
                .map_err(|e| AppError::Dxgi(format!("Cast IDXGISwapChain3 falhou: {e}")))?;

            unsafe { swap_chain3.SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020) }
                .map_err(|e| {
                    AppError::Dxgi(format!(
                        "IDXGISwapChain3::SetColorSpace1(G2084_NONE_P2020) falhou: {e}"
                    ))
                })?;

            let swap_chain4 = swap_chain3.cast::<IDXGISwapChain4>().ok();

            let staging_desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R10G10B10A2_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
            };

            let mut staging_opt: Option<ID3D11Texture2D> = None;
            unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging_opt)) }
                .map_err(|e| {
                    AppError::Dxgi(format!("CreateTexture2D(STAGING R10G10B10A2) falhou: {e}"))
                })?;
            let staging = staging_opt
                .ok_or_else(|| AppError::Dxgi("Textura staging D3D11 nula".to_string()))?;

            Ok(Self {
                context,
                swap_chain3,
                swap_chain4,
                staging,
                width,
                height,
                cpu_pixels: vec![0u32; (width * height) as usize],
            })
        }

        fn apply_hdr10_metadata(&self, params: &HdrTestWindowParams) -> AppResult<()> {
            if let Some(ref sc4) = self.swap_chain4 {
                let meta = build_hdr10_metadata(params.min_nits, params.max_nits);
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        (&meta as *const DXGI_HDR_METADATA_HDR10) as *const u8,
                        std::mem::size_of::<DXGI_HDR_METADATA_HDR10>(),
                    )
                };
                unsafe { sc4.SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, Some(bytes)) }.map_err(
                    |e| AppError::Dxgi(format!("SetHDRMetaData(HDR10) falhou: {e}")),
                )?;
            }
            Ok(())
        }

        fn draw_and_present(&mut self, params: &HdrTestWindowParams) -> AppResult<()> {
            let _ = self.apply_hdr10_metadata(params);

            render_pq10_pattern(
                &mut self.cpu_pixels,
                self.width as usize,
                self.height as usize,
                params,
            );

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe {
                self.context
                    .Map(&self.staging, 0, D3D11_MAP_WRITE, 0, Some(&mut mapped))
            }
            .map_err(|e| AppError::Dxgi(format!("ID3D11DeviceContext::Map falhou: {e}")))?;

            let w = self.width as usize;
            let h = self.height as usize;
            let dst_pitch_bytes = mapped.RowPitch as usize;
            let src_row_bytes = w * std::mem::size_of::<u32>();

            unsafe {
                let dst_base = mapped.pData as *mut u8;
                let src_base = self.cpu_pixels.as_ptr() as *const u8;
                for y in 0..h {
                    std::ptr::copy_nonoverlapping(
                        src_base.add(y * src_row_bytes),
                        dst_base.add(y * dst_pitch_bytes),
                        src_row_bytes,
                    );
                }
                self.context.Unmap(&self.staging, 0);
            }

            let back_buffer: ID3D11Texture2D = unsafe { self.swap_chain3.GetBuffer(0) }.map_err(
                |e| AppError::Dxgi(format!("IDXGISwapChain3::GetBuffer(0) falhou: {e}")),
            )?;

            unsafe {
                self.context.CopyResource(&back_buffer, &self.staging);
                self.swap_chain3
                    .Present(1, DXGI_PRESENT(0))
                    .ok()
                    .map_err(|e| AppError::Dxgi(format!("IDXGISwapChain3::Present falhou: {e}")))?;
            }

            Ok(())
        }
    }

    pub fn build_hdr10_metadata(min_nits: f64, max_nits: f64) -> DXGI_HDR_METADATA_HDR10 {
        let max_cll = max_nits.clamp(120.0, 10000.0).round() as u16;
        let max_fall = (max_nits * 0.70).clamp(80.0, max_cll as f64).round() as u16;
        DXGI_HDR_METADATA_HDR10 {
            RedPrimary: [35400, 14600],
            GreenPrimary: [8500, 39850],
            BluePrimary: [6550, 2300],
            WhitePoint: [15635, 16450],
            MaxMasteringLuminance: max_nits.clamp(120.0, 10000.0).round() as u32,
            MinMasteringLuminance: (min_nits.clamp(0.0, 5.0) * 10000.0).round() as u32,
            MaxContentLightLevel: max_cll,
            MaxFrameAverageLightLevel: max_fall,
        }
    }

    unsafe extern "system" fn hdr_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_KEYDOWN if wparam.0 == VK_ESCAPE_CODE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_KEYDOWN if wparam.0 == VK_SPACE_CODE => {
                // Alterna entre Clipping Branco e Detalhes Preto (Min Nits) ao pressionar Espaço
                if let Ok(mut guard) = shared_params().lock() {
                    if let Some(ref mut p) = *guard {
                        p.pattern_type = if p.pattern_type == "black_detail" {
                            "white_clip".to_string()
                        } else {
                            "black_detail".to_string()
                        };
                    }
                }
                let _ = PostMessageW(hwnd, WM_LUMASYNC_REDRAW, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    /// Abre ou atualiza a janela nativa DXGI HDR10 de forma 100% não-bloqueante:
    /// retorna `Ok(())` imediatamente sem prender o comando Tauri nem a UI React.
    pub fn open_or_update(params: HdrTestWindowParams) -> AppResult<()> {
        if let Ok(mut guard) = shared_params().lock() {
            *guard = Some(params);
        }

        // Se uma janela DXGI já está ativa (ou inicializando), apenas solicita redesenho sem criar outra
        if WINDOW_RUNNING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            let raw_hwnd = ACTIVE_HWND.load(Ordering::SeqCst);
            if raw_hwnd != 0 {
                let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
                if unsafe { IsWindow(hwnd).as_bool() } {
                    let _ = unsafe { PostMessageW(hwnd, WM_LUMASYNC_REDRAW, WPARAM(0), LPARAM(0)) };
                }
            }
            return Ok(());
        }

        std::thread::Builder::new()
            .name("lumasync-dxgi-hdr10-window".to_string())
            .spawn(move || {
                let _running_guard = RunningFlagGuard;

                let initial = match shared_params().lock().ok().and_then(|g| g.clone()) {
                    Some(p) => p,
                    None => return,
                };

                let (win_guard, width, height) =
                    match NativeHdrWindowGuard::create_centered(initial.hmonitor) {
                        Ok(v) => v,
                        Err(_) => return,
                    };

                let mut renderer = match DxgiHdr10Renderer::new(win_guard.hwnd, width, height) {
                    Ok(r) => r,
                    Err(_) => return,
                };

                ACTIVE_HWND.store(win_guard.hwnd.0 as isize, Ordering::SeqCst);

                // Lê os parâmetros mais recentes (caso sliders tenham movido durante init D3D11)
                let latest = shared_params()
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
                    .unwrap_or(initial);
                let _ = renderer.draw_and_present(&latest);

                let mut msg = MSG::default();
                loop {
                    let res = unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) };
                    if res.0 <= 0 {
                        break;
                    }
                    if msg.message == WM_LUMASYNC_REDRAW {
                        if let Some(curr) = shared_params().lock().ok().and_then(|g| g.clone()) {
                            let _ = renderer.draw_and_present(&curr);
                        }
                        continue;
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .map_err(|e| {
                WINDOW_RUNNING.store(false, Ordering::SeqCst);
                AppError::Io(e)
            })?;

        Ok(())
    }

    pub fn close() -> AppResult<()> {
        let raw_hwnd = ACTIVE_HWND.load(Ordering::SeqCst);
        if raw_hwnd != 0 {
            let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
            if unsafe { IsWindow(hwnd).as_bool() } {
                let _ = unsafe { PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
        }
        Ok(())
    }

    pub fn is_open() -> bool {
        WINDOW_RUNNING.load(Ordering::SeqCst)
    }
}

/// Abre ou atualiza instantaneamente (não-bloqueante) a janela nativa Direct3D 11 + DXGI HDR10.
pub fn open_or_update_hdr_test_window(params: HdrTestWindowParams) -> AppResult<()> {
    #[cfg(windows)]
    {
        win_hdr_window::open_or_update(params)
    }
    #[cfg(not(windows))]
    {
        let _ = params;
        Err(AppError::Dxgi(
            "Janela nativa DXGI HDR10 disponível apenas no Windows 11/10.".to_string(),
        ))
    }
}

/// Fecha a janela nativa DXGI HDR10 se estiver aberta.
pub fn close_hdr_test_window() -> AppResult<()> {
    #[cfg(windows)]
    {
        win_hdr_window::close()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// Retorna `true` se a janela nativa DXGI HDR10 estiver aberta no momento.
pub fn is_hdr_test_window_open() -> bool {
    #[cfg(windows)]
    {
        win_hdr_window::is_open()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pq_10bit_curve_and_r10g10b10a2_packing_are_accurate() {
        assert_eq!(nits_to_pq(0.0), 0.0);
        assert!((nits_to_pq(10000.0) - 1.0).abs() < 1e-6);
        assert_eq!(nits_to_pq_u10(0.0), 0);
        assert_eq!(nits_to_pq_u10(10000.0), 1023);

        // 100 nits -> pq ~= 0.50808 -> 520
        let p100 = nits_to_pq_u10(100.0);
        assert!((p100 as i32 - 520).abs() <= 2, "p100 = {p100}");

        // 200 nits (borda de referência) -> pq ~= 0.57913 -> 592
        let p200 = nits_to_pq_u10(200.0);
        assert!((p200 as i32 - 592).abs() <= 2, "p200 = {p200}");

        // 400 nits -> pq ~= 0.65258 -> 668
        let p400 = nits_to_pq_u10(400.0);
        assert!((p400 as i32 - 668).abs() <= 2, "p400 = {p400}");

        // 1000 nits -> pq ~= 0.75183 -> 769
        let p1000 = nits_to_pq_u10(1000.0);
        assert!((p1000 as i32 - 769).abs() <= 2, "p1000 = {p1000}");

        let packed = pack_r10g10b10a2(0x123, 0x2AB, 0x3FF);
        assert_eq!(packed & 0x3FF, 0x123);
        assert_eq!((packed >> 10) & 0x3FF, 0x2AB);
        assert_eq!((packed >> 20) & 0x3FF, 0x3FF);
        assert_eq!((packed >> 30) & 0x3, 0b11);
    }

    #[cfg(windows)]
    #[test]
    fn builds_valid_dxgi_hdr10_metadata() {
        let meta = win_hdr_window::build_hdr10_metadata(0.30, 390.0);
        assert_eq!(meta.MaxMasteringLuminance, 390);
        assert_eq!(meta.MinMasteringLuminance, 3000);
        assert_eq!(meta.MaxContentLightLevel, 390);
        assert_eq!(meta.WhitePoint, [15635, 16450]);
    }
}
