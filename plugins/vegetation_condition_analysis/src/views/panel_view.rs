//! Perender murni kanvas komparatif 2x3 resolusi tinggi di Rust (tanpa I/O disk).
//!
//! Menggunakan font bitmap 5x7 tersemat serta skala warna *RdYlGn* 5-stop secara deklaratif
//! tanpa ketergantungan pustaka gambar luar atau perulangan imperatif.

use image::RgbImage;

use crate::models::{PluginError, Result, VegetationAnalysisOutput};
use crate::utils::cartesian;

const BG_CANVAS: [u8; 3] = [15, 23, 42];
const BG_PANEL: [u8; 3] = [30, 41, 59];
const BORDER_PANEL: [u8; 3] = [51, 65, 85];
const TEXT_WHITE: [u8; 3] = [248, 250, 252];
const TEXT_SUB: [u8; 3] = [203, 213, 225];

/// Spesifikasi pinjaman masukan menuju perender panel komparatif 2x3.
pub struct PanelRenderSpec<'a> {
    /// Referensi hasil analisis lengkap Modul 6.
    pub output: &'a VegetationAnalysisOutput,
}

/// Deskripsi satu label teks bitmap yang dirender pada kanvas panel komparatif.
struct TextLabel {
    x: u32,
    y: u32,
    scale: u32,
    color: [u8; 3],
    text: String,
}

/// Tata letak geometri dan daftar label kanvas panel 2x3.
struct PanelCanvasLayout<'a> {
    output: &'a VegetationAnalysisOutput,
    canvas_w: u32,
    canvas_h: u32,
    panel_w: u32,
    panel_h: u32,
    col_xs: [u32; 3],
    row_ys: [u32; 2],
    cbar_x0: u32,
    cbar_x1: u32,
    legend_rect: [u32; 4],
    labels: Vec<TextLabel>,
}

/// Mengembalikan bitmap baris 5x7 bagi karakter ASCII cetak untuk penulisan judul dan legenda PNG.
const fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        'a' => [
            0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111,
        ],
        'b' => [
            0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'c' => [
            0b00000, 0b00000, 0b01110, 0b10001, 0b10000, 0b10001, 0b01110,
        ],
        'd' => [
            0b00001, 0b00001, 0b01111, 0b10001, 0b10001, 0b10001, 0b01111,
        ],
        'e' => [
            0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110,
        ],
        'f' => [
            0b00110, 0b01001, 0b01000, 0b11100, 0b01000, 0b01000, 0b01000,
        ],
        'g' => [
            0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110,
        ],
        'h' => [
            0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001,
        ],
        'i' => [
            0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'j' => [
            0b00010, 0b00000, 0b00110, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
        'k' => [
            0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010,
        ],
        'l' => [
            0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'm' => [
            0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10001, 0b10001,
        ],
        'n' => [
            0b00000, 0b00000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001,
        ],
        'o' => [
            0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'p' => [
            0b00000, 0b00000, 0b11110, 0b10001, 0b11110, 0b10000, 0b10000,
        ],
        'q' => [
            0b00000, 0b00000, 0b01111, 0b10001, 0b01111, 0b00001, 0b00001,
        ],
        'r' => [
            0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000,
        ],
        's' => [
            0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110,
        ],
        't' => [
            0b01000, 0b01000, 0b11100, 0b01000, 0b01000, 0b01001, 0b00110,
        ],
        'u' => [
            0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101,
        ],
        'v' => [
            0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'w' => [
            0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010,
        ],
        'x' => [
            0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001,
        ],
        'y' => [
            0b00000, 0b00000, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110,
        ],
        'z' => [
            0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100,
        ],
        ',' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000,
        ],
        ':' => [
            0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        '_' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111,
        ],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        '|' => [
            0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        '(' => [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
        ')' => [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
        '%' => [
            0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011,
        ],
        '>' => [
            0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000,
        ],
        '<' => [
            0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010,
        ],
        '=' => [
            0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000,
        ],
        '&' => [
            0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101,
        ],
        '+' => [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
        _ => [0; 7],
    }
}

/// Mengevaluasi apakah satu [`TextLabel`] mewarnai koordinat kanvas `(px, py)`.
fn sample_single_label(lbl: &TextLabel, coord: (u32, u32)) -> Option<[u8; 3]> {
    let (px, py) = coord;
    let adv = 6 * lbl.scale;
    let char_count = lbl.text.chars().count() as u32;
    let total_w = char_count * adv;
    let total_h = 7 * lbl.scale;
    if px < lbl.x || py < lbl.y || px >= lbl.x + total_w || py >= lbl.y + total_h {
        return None;
    }
    let rel_x = px - lbl.x;
    let char_idx = (rel_x / adv) as usize;
    let gx = (rel_x % adv) / lbl.scale;
    if gx >= 5 {
        return None;
    }
    let gy = ((py - lbl.y) / lbl.scale) as usize;
    let ch = lbl.text.chars().nth(char_idx)?;
    let row_bits = glyph_5x7(ch)[gy];
    ((row_bits >> (4 - gx)) & 1 == 1).then_some(lbl.color)
}

/// Mengevaluasi warna piksel label teks bitmap pada koordinat kanvas `(x, y)`.
fn sample_labels_pixel(labels: &[TextLabel], coord: (u32, u32)) -> Option<[u8; 3]> {
    labels
        .iter()
        .find_map(|lbl| sample_single_label(lbl, coord))
}

/// Menghitung warna gradasi *RdYlGn* 5-stop bagi rentang nilai ternormalisasi `t` dalam `[0.0, 1.0]`.
fn rdylgn_color(t: f64) -> [u8; 3] {
    let clamped = t.clamp(0.0, 1.0);
    let stops: [(f64, [f64; 3]); 5] = [
        (0.00, [165.0, 0.0, 38.0]),
        (0.25, [244.0, 109.0, 67.0]),
        (0.50, [255.0, 255.0, 191.0]),
        (0.75, [102.0, 189.0, 99.0]),
        (1.00, [0.0, 104.0, 55.0]),
    ];
    let seg = if clamped < 0.25 {
        (stops[0], stops[1])
    } else if clamped < 0.50 {
        (stops[1], stops[2])
    } else if clamped < 0.75 {
        (stops[2], stops[3])
    } else {
        (stops[3], stops[4])
    };
    let ((t0, c0), (t1, c1)) = seg;
    let alpha = ((clamped - t0) / (t1 - t0)).clamp(0.0, 1.0);
    [
        (c0[0] + (c1[0] - c0[0]) * alpha).round() as u8,
        (c0[1] + (c1[1] - c0[1]) * alpha).round() as u8,
        (c0[2] + (c1[2] - c0[2]) * alpha).round() as u8,
    ]
}

/// Mencampur piksel RGB kanopi terhadap warna sorotan gejala memakai bobot tetap `0.3` / `0.7`.
fn tint_pixel(rgb: [f64; 3], accent: [f64; 3]) -> [u8; 3] {
    let to_u8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        to_u8(rgb[0] * 0.3 + accent[0] * 0.7),
        to_u8(rgb[1] * 0.3 + accent[1] * 0.7),
        to_u8(rgb[2] * 0.3 + accent[2] * 0.7),
    ]
}

/// Mengambil warna piksel sumber pada satu panel berdasarkan `(panel_idx, src_idx)`.
fn sample_panel_source_pixel(
    output: &VegetationAnalysisOutput,
    panel_and_idx: (usize, usize),
) -> [u8; 3] {
    let (panel_idx, src_idx) = panel_and_idx;
    let px @ [r, g, b] = output.normalized_rgb.pixels[src_idx];
    let mask = output.canopy.data[src_idx] != 0;
    let to_u8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;

    match panel_idx {
        0 => [to_u8(r), to_u8(g), to_u8(b)],
        1 => {
            if mask {
                [
                    to_u8(r * 0.4 + 0.13 * 0.6),
                    to_u8(g * 0.4 + 0.77 * 0.6),
                    to_u8(b * 0.4 + 0.36 * 0.6),
                ]
            } else {
                let gray = (0.2989 * r + 0.5870 * g + 0.1140 * b) * 0.4;
                let g8 = to_u8(gray);
                [g8, g8, g8]
            }
        }
        2 => {
            if mask {
                let norm_vari = (output.vari_grid[src_idx] - (-0.1)) / (0.45 - (-0.1));
                rdylgn_color(norm_vari)
            } else {
                BG_PANEL
            }
        }
        3 => match output.classes[src_idx] {
            3 => [16, 185, 129],
            2 => [245, 158, 11],
            1 => [239, 68, 68],
            _ => BG_PANEL,
        },
        4 => {
            if output.yellowing_mask.data[src_idx] != 0 {
                tint_pixel(px, [1.00, 0.90, 0.05])
            } else {
                [to_u8(r * 0.6), to_u8(g * 0.6), to_u8(b * 0.6)]
            }
        }
        _ => {
            if output.browning_mask.data[src_idx] != 0 {
                tint_pixel(px, [0.95, 0.35, 0.05])
            } else {
                [to_u8(r * 0.6), to_u8(g * 0.6), to_u8(b * 0.6)]
            }
        }
    }
}

/// Menentukan warna piksel kotak legenda pada Panel 4 apabila beririsan.
fn sample_legend_box(layout: &PanelCanvasLayout<'_>, coord: (u32, u32)) -> Option<[u8; 3]> {
    let (px, py) = coord;
    let [lx0, ly0, lx1, ly1] = layout.legend_rect;
    if px < lx0 || px >= lx1 || py < ly0 || py >= ly1 {
        return None;
    }
    if px == lx0 || px + 1 == lx1 || py == ly0 || py + 1 == ly1 {
        return Some(BORDER_PANEL);
    }
    let swatch_colors: [(u32, [u8; 3]); 4] = [
        (ly0 + 10, [16, 185, 129]),
        (ly0 + 30, [245, 158, 11]),
        (ly0 + 50, [239, 68, 68]),
        (ly0 + 70, BG_PANEL),
    ];
    swatch_colors
        .into_iter()
        .find_map(|(sy, color)| {
            (px >= lx0 + 10 && px < lx0 + 28 && py >= sy && py < sy + 12).then_some(color)
        })
        .or(Some(BG_CANVAS))
}

/// Menguji apakah koordinat kanvas `(px, py)` jatuh pada slot panel `(row, col)` dan mengembalikan koordinat lokalnya.
fn hit_test_panel_slot(
    layout: &PanelCanvasLayout<'_>,
    slot_and_coord: ((usize, usize), (u32, u32)),
) -> Option<(usize, u32, u32)> {
    let ((row, col), (px, py)) = slot_and_coord;
    let x0 = layout.col_xs[col];
    let y0 = layout.row_ys[row];
    let x1 = x0 + layout.panel_w;
    let y1 = y0 + layout.panel_h;
    if px >= x0 && px < x1 && py >= y0 && py < y1 {
        Some((row * 3 + col, px - x0, py - y0))
    } else {
        None
    }
}

/// Menghitung warna piksel kanvas komparatif 2x3 pada koordinat `(x, y)` secara murni.
fn sample_canvas_pixel(layout: &PanelCanvasLayout<'_>, coord: (u32, u32)) -> [u8; 3] {
    let (px, py) = coord;

    if let Some(lbl_color) = sample_labels_pixel(&layout.labels, coord) {
        return lbl_color;
    }
    if let Some(leg_color) = sample_legend_box(layout, coord) {
        return leg_color;
    }

    let cbar_y0 = layout.row_ys[0];
    let cbar_y1 = cbar_y0 + layout.panel_h;
    if px >= layout.cbar_x0 && px < layout.cbar_x1 && py >= cbar_y0 && py < cbar_y1 {
        if px == layout.cbar_x0 || px + 1 == layout.cbar_x1 || py == cbar_y0 || py + 1 == cbar_y1 {
            return BORDER_PANEL;
        }
        let t = 1.0 - ((py - cbar_y0) as f64 / layout.panel_h.max(1) as f64);
        return rdylgn_color(t);
    }

    let panel_hit =
        cartesian(0..2usize, 0..3usize).find_map(|slot| hit_test_panel_slot(layout, (slot, coord)));

    match panel_hit {
        Some((panel_idx, local_x, local_y)) => {
            if local_x == 0
                || local_x + 1 == layout.panel_w
                || local_y == 0
                || local_y + 1 == layout.panel_h
            {
                return BORDER_PANEL;
            }
            let src_x =
                ((local_x as usize) * layout.output.canopy.width) / (layout.panel_w as usize);
            let src_y =
                ((local_y as usize) * layout.output.canopy.height) / (layout.panel_h as usize);
            let src_idx = src_y.min(layout.output.canopy.height - 1) * layout.output.canopy.width
                + src_x.min(layout.output.canopy.width - 1);
            sample_panel_source_pixel(layout.output, (panel_idx, src_idx))
        }
        None => BG_CANVAS,
    }
}

/// Membuat satu label rata tengah terhadap titik tengah horizontal `center_x`.
fn centered_label(text: String, placement: (u32, u32, u32, [u8; 3])) -> TextLabel {
    let (center_x, y, scale, color) = placement;
    let width = (text.chars().count() as u32) * 6 * scale;
    TextLabel {
        x: center_x.saturating_sub(width / 2),
        y,
        scale,
        color,
        text,
    }
}

/// Merakit konfigurasi tata letak serta seluruh label teks panel komparatif 2x3.
fn build_panel_layout(output: &VegetationAnalysisOutput) -> PanelCanvasLayout<'_> {
    let panel_w: u32 = 700;
    let img_w = output.canopy.width.max(1) as u32;
    let img_h = output.canopy.height.max(1) as u32;
    let panel_h = ((panel_w * img_h) / img_w).clamp(360, 620);

    let col_xs = [40, 780, 1520];
    let row_ys = [180, 180 + panel_h + 90];
    let canvas_w: u32 = 2400;
    let canvas_h = row_ys[1] + panel_h + 45;
    let cbar_x0: u32 = 2245;
    let cbar_x1: u32 = 2275;

    let leg_w: u32 = 410;
    let leg_h: u32 = 92;
    let leg_x0 = col_xs[0] + panel_w - leg_w - 12;
    let leg_y0 = row_ys[1] + panel_h - leg_h - 12;
    let legend_rect = [leg_x0, leg_y0, leg_x0 + leg_w, leg_y0 + leg_h];

    let labels = vec![
        centered_label(
            "Aerial Analytics Platform - Module 6 Vegetation Condition Analysis".into(),
            (canvas_w / 2, 22, 3, TEXT_WHITE),
        ),
        centered_label(
            format!(
                "Asset: {} | Canopy Coverage: {:.2}% | Mean VARI: {:.3} | Mean Hue: {:.1} deg",
                output.image_name,
                output.vegetation_coverage_pct,
                output.mean_vari,
                output.color_stats.mean_hue_deg
            ),
            (canvas_w / 2, 58, 2, TEXT_SUB),
        ),
        centered_label(
            "1. Original Drone RGB Imagery".into(),
            (col_xs[0] + panel_w / 2, row_ys[0] - 42, 2, [56, 189, 248]),
        ),
        centered_label(
            "2. Module 4 Vegetation Canopy Mask".into(),
            (col_xs[1] + panel_w / 2, row_ys[0] - 54, 2, [74, 222, 128]),
        ),
        centered_label(
            format!(
                "Coverage: {:.2}% ({} px)",
                output.vegetation_coverage_pct, output.vegetation_pixels
            ),
            (col_xs[1] + panel_w / 2, row_ys[0] - 30, 2, [74, 222, 128]),
        ),
        centered_label(
            "3. M6.1 VARI Greenness Intensity Map".into(),
            (col_xs[2] + panel_w / 2, row_ys[0] - 54, 2, [163, 230, 53]),
        ),
        centered_label(
            format!("Mean VARI: {:.3} (Coswosk et al., 2024)", output.mean_vari),
            (col_xs[2] + panel_w / 2, row_ys[0] - 30, 2, [163, 230, 53]),
        ),
        centered_label(
            "4. M6.3 Canopy Condition Classification".into(),
            (col_xs[0] + panel_w / 2, row_ys[1] - 42, 2, [252, 211, 77]),
        ),
        centered_label(
            "5. M6.4 Foliar Chlorosis / Yellowing".into(),
            (col_xs[1] + panel_w / 2, row_ys[1] - 54, 2, [250, 204, 21]),
        ),
        centered_label(
            format!("Detected: {:.2}% (Hue 50-75 deg)", output.yellowing_pct),
            (col_xs[1] + panel_w / 2, row_ys[1] - 30, 2, [250, 204, 21]),
        ),
        centered_label(
            "6. M6.5 Necrosis / Browning Mask".into(),
            (col_xs[2] + panel_w / 2, row_ys[1] - 54, 2, [251, 146, 60]),
        ),
        centered_label(
            format!("Detected: {:.2}% (RBVI>0.15 & R>0.9G)", output.browning_pct),
            (col_xs[2] + panel_w / 2, row_ys[1] - 30, 2, [251, 146, 60]),
        ),
        TextLabel {
            x: cbar_x1 + 10,
            y: row_ys[0],
            scale: 2,
            color: TEXT_SUB,
            text: "0.45".into(),
        },
        TextLabel {
            x: cbar_x1 + 10,
            y: row_ys[0] + panel_h / 2 - 7,
            scale: 2,
            color: TEXT_SUB,
            text: "0.18".into(),
        },
        TextLabel {
            x: cbar_x1 + 10,
            y: row_ys[0] + panel_h - 14,
            scale: 2,
            color: TEXT_SUB,
            text: "-0.1".into(),
        },
        TextLabel {
            x: cbar_x0 - 4,
            y: row_ys[0] - 26,
            scale: 2,
            color: TEXT_WHITE,
            text: "VARI".into(),
        },
        TextLabel {
            x: leg_x0 + 36,
            y: leg_y0 + 9,
            scale: 2,
            color: TEXT_WHITE,
            text: format!(
                "Vigorous (>=0.25): {:.1}%",
                output.condition_stats.vigorous_pct
            ),
        },
        TextLabel {
            x: leg_x0 + 36,
            y: leg_y0 + 29,
            scale: 2,
            color: TEXT_WHITE,
            text: format!(
                "Moderate (0.05-0.25): {:.1}%",
                output.condition_stats.moderate_pct
            ),
        },
        TextLabel {
            x: leg_x0 + 36,
            y: leg_y0 + 49,
            scale: 2,
            color: TEXT_WHITE,
            text: format!("Severe (<0.05): {:.1}%", output.condition_stats.severe_pct),
        },
        TextLabel {
            x: leg_x0 + 36,
            y: leg_y0 + 69,
            scale: 2,
            color: TEXT_SUB,
            text: "Non-vegetation".into(),
        },
    ];

    PanelCanvasLayout {
        output,
        canvas_w,
        canvas_h,
        panel_w,
        panel_h,
        col_xs,
        row_ys,
        cbar_x0,
        cbar_x1,
        legend_rect,
        labels,
    }
}

/// Merender panel visual komparatif 2x3 sebagai [`RgbImage`] murni tanpa penulisan ke disk.
///
/// # Arguments
/// * `spec` - Referensi [`PanelRenderSpec`] berisi keluaran analisis lengkap Modul 6.
///
/// # Returns
/// [`RgbImage`] kanvas komparatif 2x3 siap simpan oleh controller I/O.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika ukuran kanvas gagal dibentuk atau citra sumber kosong.
///
/// # Examples
/// ```
/// use rgb_vegetation::RgbArray;
/// use vegetation_condition::domain::analyze_vegetation_scene;
/// use vegetation_condition::models::{AnalysisInput, BinaryMask, PipelineConfig};
/// use vegetation_condition::views::{render_multipanel_image, PanelRenderSpec};
///
/// let raw = RgbArray { width: 2, height: 2, pixels: vec![[30.0, 180.0, 30.0]; 4] };
/// let canopy = BinaryMask { width: 2, height: 2, data: vec![1; 4] };
/// let cfg = PipelineConfig::canonical();
/// let out = analyze_vegetation_scene(&AnalysisInput {
///     image_name: "p.png", raw_rgb: &raw, canopy: &canopy, config: &cfg,
///     bounds: None, aoi_ring: None, plot_requests: &[],
/// })?;
/// let img = render_multipanel_image(&PanelRenderSpec { output: &out })?;
/// assert_eq!(img.width(), 2400);
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn render_multipanel_image(spec: &PanelRenderSpec<'_>) -> Result<RgbImage> {
    if spec.output.canopy.width == 0 || spec.output.canopy.height == 0 {
        return Err(PluginError::Value("cannot render empty image".into()));
    }
    let layout = build_panel_layout(spec.output);
    let raw_pixels: Vec<u8> = cartesian(0..layout.canvas_h, 0..layout.canvas_w)
        .flat_map(|(y, x)| sample_canvas_pixel(&layout, (x, y)))
        .collect();

    RgbImage::from_raw(layout.canvas_w, layout.canvas_h, raw_pixels)
        .ok_or_else(|| PluginError::Value("Failed to construct multipanel RGB image".into()))
}
