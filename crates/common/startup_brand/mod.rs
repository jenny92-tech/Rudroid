//! INPUT:  embedded Jenny92 half-body character artwork and measured drawable dimensions
//! OUTPUT:  bounded startup vertices and immutable RGBA8 mascot pixels
//! POS:    lays out the one-shot RUDROID loading frame without native calls or runtime image decoding

#![forbid(unsafe_code)]

include!("design.rs");
pub(super) const MASCOT: &[u8; MASCOT_LEN] = include_bytes!("assets/mascot.rgba");

/// One attribute carries clip coordinates and either image UVs or a solid
/// color selector. The fresh startup context submits this batch only once.
pub(super) fn vertices(width: u32, height: u32) -> Vec<[f32; 4]> {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let unit = w.min(h);
    let mut out = Vec::with_capacity(2048);
    out.extend([
        [-1.0, -1.0, -1.0, 0.0],
        [3.0, -1.0, -1.0, 0.0],
        [-1.0, 3.0, -1.0, 0.0],
    ]);
    let side = unit * ART_SIZE;
    // Retain the artwork's transparent border for padding from the screen
    // edge. Verification samples the background outside all brand content.
    quad(&mut out, w, h, [(w - side) * 0.5, h * 0.5 + unit * ART_BOTTOM - side, side, side], None);
    text(&mut out, w, h, TITLE, h * 0.5 + unit * TITLE_TOP, unit / TITLE_GRID, -2.0);
    text(&mut out, w, h, SUBTITLE, h * 0.5 + unit * LABEL_TOP, unit / LABEL_GRID, -3.0);
    out
}

/// Animated shader-precompile screen reusing the Jenny Loong mascot and
/// single-batch GLES2/3 vertex stream. Solid selectors:
/// -1.0 background, -2.0 title, -3.0 status label, -4.0 bar track,
/// -5.0 progress fill, -6.0 animated shimmer highlight.
#[cfg(target_os = "linux")]
pub(super) fn progress_vertices(
    width: u32,
    height: u32,
    done: usize,
    total: usize,
    phase: f32,
) -> Vec<[f32; 4]> {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let unit = w.min(h);
    let mut out = Vec::with_capacity(4096);
    out.extend([
        [-1.0, -1.0, -1.0, 0.0],
        [3.0, -1.0, -1.0, 0.0],
        [-1.0, 3.0, -1.0, 0.0],
    ]);
    let bob = (phase * 3.1415927).sin() * unit * 0.008;
    let side = unit * (ART_SIZE * 0.88);
    quad(
        &mut out,
        w,
        h,
        [
            (w - side) * 0.5,
            h * 0.5 + unit * (ART_BOTTOM - 0.03) - side + bob,
            side,
            side,
        ],
        None,
    );
    text_with(
        &mut out,
        w,
        h,
        TITLE,
        h * 0.5 + unit * (TITLE_TOP - 0.01),
        unit / (TITLE_GRID * 1.05),
        -2.0,
        progress_glyph,
    );

    let ratio = if total == 0 {
        1.0
    } else {
        (done.min(total) as f32) / (total as f32)
    };
    let pct = (ratio * 100.0).round() as usize;
    let label = format!("SHADER CACHE {done}/{total} {pct}%");
    text_with(
        &mut out,
        w,
        h,
        &label,
        h * 0.5 + unit * (LABEL_TOP - 0.015),
        unit / (LABEL_GRID * 1.1),
        -3.0,
        progress_glyph,
    );

    let bar_w = (w * 0.62).min(unit * 0.96).max(unit * 0.40);
    let bar_h = (unit * 0.036).max(6.0);
    let bar_x = (w - bar_w) * 0.5;
    let bar_y = h * 0.5 + unit * (LABEL_TOP + 0.075);
    let pad = (bar_h * 0.16).max(1.5);
    // Outer track frame + inner track.
    quad(&mut out, w, h, [bar_x, bar_y, bar_w, bar_h], Some(-4.0));
    let inner_w = (bar_w - pad * 2.0).max(0.0);
    let inner_h = (bar_h - pad * 2.0).max(1.0);
    let fill_w = inner_w * ratio;
    if fill_w > 0.5 {
        quad(
            &mut out,
            w,
            h,
            [bar_x + pad, bar_y + pad, fill_w, inner_h],
            Some(-5.0),
        );
        // Animated sliding highlight pulse inside the filled segment.
        let pulse_w = (inner_w * 0.14).min(fill_w);
        let travel = (fill_w - pulse_w).max(0.0);
        let t = phase.fract();
        let pulse_x = bar_x + pad + travel * t;
        if pulse_w > 1.0 {
            quad(
                &mut out,
                w,
                h,
                [pulse_x, bar_y + pad, pulse_w, inner_h],
                Some(-6.0),
            );
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn progress_glyph(letter: u8) -> [u8; 7] {
    match letter {
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'H' => [17, 17, 17, 31, 17, 17, 17],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'0' => [14, 17, 19, 21, 25, 17, 14],
        b'1' => [4, 12, 4, 4, 4, 4, 14],
        b'2' => [14, 17, 1, 2, 4, 8, 31],
        b'3' => [30, 1, 1, 14, 1, 1, 30],
        b'4' => [2, 6, 10, 18, 31, 2, 2],
        b'5' => [31, 16, 30, 1, 1, 17, 14],
        b'6' => [14, 16, 30, 17, 17, 17, 14],
        b'7' => [31, 1, 2, 4, 8, 8, 8],
        b'8' => [14, 17, 17, 14, 17, 17, 14],
        b'9' => [14, 17, 17, 15, 1, 1, 14],
        b'/' => [1, 2, 2, 4, 8, 8, 16],
        b'%' => [25, 25, 2, 4, 8, 19, 19],
        other => glyph(other),
    }
}

fn text_with(
    out: &mut Vec<[f32; 4]>,
    w: f32,
    h: f32,
    value: &str,
    top: f32,
    scale: f32,
    solid: f32,
    lookup: fn(u8) -> [u8; 7],
) {
    let left = (w - (value.len() * 6 - 1) as f32 * scale) * 0.5;
    for (column, letter) in value.bytes().enumerate() {
        for (row, bits) in lookup(letter).into_iter().enumerate() {
            let mut x = 0;
            while x < 5 {
                if bits & (1 << (4 - x)) == 0 { x += 1; continue; }
                let start = x;
                while x < 5 && bits & (1 << (4 - x)) != 0 { x += 1; }
                quad(out, w, h, [left + (column * 6 + start) as f32 * scale,
                    top + row as f32 * scale, (x - start) as f32 * scale, scale], Some(solid));
            }
        }
    }
}

fn quad(out: &mut Vec<[f32; 4]>, w: f32, h: f32, rect: [f32; 4], solid: Option<f32>) {
    let [x, y, width, height] = rect;
    let point = |u: f32, v: f32| [
        (x + u * width) * 2.0 / w - 1.0,
        1.0 - (y + v * height) * 2.0 / h,
        solid.unwrap_or(u),
        if solid.is_some() { 0.0 } else { v },
    ];
    out.extend([point(0.0, 0.0), point(0.0, 1.0), point(1.0, 0.0),
        point(1.0, 0.0), point(0.0, 1.0), point(1.0, 1.0)]);
}

fn text(out: &mut Vec<[f32; 4]>, w: f32, h: f32, value: &str, top: f32, scale: f32, solid: f32) {
    let left = (w - (value.len() * 6 - 1) as f32 * scale) * 0.5;
    for (column, letter) in value.bytes().enumerate() {
        for (row, bits) in glyph(letter).into_iter().enumerate() {
            // Merge adjacent pixels into runs to keep the single batch small.
            let mut x = 0;
            while x < 5 {
                if bits & (1 << (4 - x)) == 0 { x += 1; continue; }
                let start = x;
                while x < 5 && bits & (1 << (4 - x)) != 0 { x += 1; }
                quad(out, w, h, [left + (column * 6 + start) as f32 * scale,
                    top + row as f32 * scale, (x - start) as f32 * scale, scale], Some(solid));
            }
        }
    }
}
