// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist
//
// Pure-Rust 2x supersampled SDF icon rasterizer for the Firefox-inspired BANYUX Browser shell.
// Produces anti-aliased RGBA_8888 CefImages for normal, hovered, pressed, and disabled states
// without relying on system font glyphs or boxy native button borders.

use cef::*;
use std::os::raw::c_int;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconGlyph {
    Back,
    Forward,
    Reload,
    Stop,
    Plus,
    TabClose,
    TabGlobe,
    Shield,
    StarOutline,
    StarFilled,
    Fullscreen,
    AppMenu,
}

#[inline]
fn unpack_argb(argb: u32) -> (f32, f32, f32, f32) {
    let a = ((argb >> 24) & 0xFF) as f32 / 255.0;
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    (r, g, b, a)
}

#[inline]
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

// Signed distance from point `p` to line segment `a`..`b`.
#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        clamp01((pax * bax + pay * bay) / denom)
    } else {
        0.0
    };
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

// Signed distance from point `(px, py)` to a centered rounded box.
#[inline]
fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let qx = (px - cx).abs() - (half_w - radius);
    let qy = (py - cy).abs() - (half_h - radius);
    let out_x = qx.max(0.0);
    let out_y = qy.max(0.0);
    let outside = (out_x * out_x + out_y * out_y).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - radius
}

// Signed distance to a 5-pointed star centered at `(cx, cy)` with outer radius `r_out`.
fn sd_five_star(px: f32, py: f32, cx: f32, cy: f32, r_out: f32, r_in: f32) -> f32 {
    let mut verts = [(0.0f32, 0.0f32); 10];
    let start_angle = -std::f32::consts::FRAC_PI_2;
    let step = std::f32::consts::PI / 5.0;
    let mut i = 0usize;
    while i < 10 {
        let ang = start_angle + (i as f32) * step;
        let rad = if i % 2 == 0 { r_out } else { r_in };
        verts[i] = (cx + rad * ang.cos(), cy + rad * ang.sin());
        i += 1;
    }

    let mut min_dist = f32::MAX;
    let mut inside = false;
    let mut j = 9usize;
    i = 0;
    while i < 10 {
        let (xi, yi) = verts[i];
        let (xj, yj) = verts[j];
        let d = sd_segment(px, py, xi, yi, xj, yj);
        if d < min_dist {
            min_dist = d;
        }
        if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi + 1e-7) + xi) {
            inside = !inside;
        }
        j = i;
        i += 1;
    }
    if inside {
        -min_dist
    } else {
        min_dist
    }
}

// Signed distance to the glyph stroke/shape in normalized 32x32 DIP coordinates.
fn glyph_sd_32(glyph: IconGlyph, x: f32, y: f32) -> f32 {
    let stroke = 1.05f32;
    match glyph {
        IconGlyph::Back => {
            let shaft = sd_segment(x, y, 10.0, 16.0, 22.5, 16.0);
            let top = sd_segment(x, y, 10.0, 16.0, 15.8, 10.2);
            let bot = sd_segment(x, y, 10.0, 16.0, 15.8, 21.8);
            shaft.min(top).min(bot) - stroke
        }
        IconGlyph::Forward => {
            let shaft = sd_segment(x, y, 9.5, 16.0, 22.0, 16.0);
            let top = sd_segment(x, y, 22.0, 16.0, 16.2, 10.2);
            let bot = sd_segment(x, y, 22.0, 16.0, 16.2, 21.8);
            shaft.min(top).min(bot) - stroke
        }
        IconGlyph::Reload => {
            let dx = x - 16.0;
            let dy = y - 16.0;
            let r = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);
            // Clockwise arc ending at upper-right (21.9, 13.8) with an open 56-degree gap below
            let in_gap = (-0.36..0.62).contains(&ang);
            let ring = if in_gap {
                99.0
            } else {
                (r - 6.3).abs() - stroke
            };
            let head_outer = sd_segment(x, y, 21.9, 13.8, 22.6, 9.5) - stroke;
            let head_inner = sd_segment(x, y, 21.9, 13.8, 17.7, 12.6) - stroke;
            ring.min(head_outer).min(head_inner)
        }
        IconGlyph::Stop => {
            let a = sd_segment(x, y, 11.0, 11.0, 21.0, 21.0);
            let b = sd_segment(x, y, 21.0, 11.0, 11.0, 21.0);
            a.min(b) - stroke
        }
        IconGlyph::Plus => {
            let h = sd_segment(x, y, 10.2, 16.0, 21.8, 16.0);
            let v = sd_segment(x, y, 16.0, 10.2, 16.0, 21.8);
            h.min(v) - stroke
        }
        IconGlyph::TabClose => {
            let a = sd_segment(x, y, 11.6, 11.6, 20.4, 20.4);
            let b = sd_segment(x, y, 20.4, 11.6, 11.6, 20.4);
            a.min(b) - 0.95
        }
        IconGlyph::TabGlobe => {
            let dx = x - 16.0;
            let dy = y - 16.0;
            let r = (dx * dx + dy * dy).sqrt();
            let outer = (r - 9.2).abs() - 1.25;
            let equator = sd_segment(x, y, 7.2, 16.0, 24.8, 16.0) - 1.05;
            let ex = dx / 4.7;
            let ey = dy / 9.2;
            let meridian = ((ex * ex + ey * ey).sqrt() - 1.0).abs() * 5.6 - 1.05;
            let meridian_clipped = if r <= 9.6 { meridian } else { 99.0 };
            outer.min(equator).min(meridian_clipped)
        }
        IconGlyph::Shield => {
            // Clean Firefox-style shield crest + subtle left half fill
            let top_l = sd_segment(x, y, 16.0, 8.6, 10.2, 10.8);
            let top_r = sd_segment(x, y, 16.0, 8.6, 21.8, 10.8);
            let side_l = sd_segment(x, y, 10.2, 10.8, 10.8, 17.2);
            let side_r = sd_segment(x, y, 21.8, 10.8, 21.2, 17.2);
            let bot_l = sd_segment(x, y, 10.8, 17.2, 16.0, 23.2);
            let bot_r = sd_segment(x, y, 21.2, 17.2, 16.0, 23.2);
            let outline = top_l
                .min(top_r)
                .min(side_l)
                .min(side_r)
                .min(bot_l)
                .min(bot_r)
                - 0.95;

            // Left-half diagonal accent fill inside the shield
            let in_left_half = (11.0..=16.0).contains(&x)
                && y >= 10.4 + (16.0 - x) * 0.38
                && y <= 22.4 - (16.0 - x) * 1.05;
            if in_left_half {
                outline.min(-0.8)
            } else {
                outline
            }
        }
        IconGlyph::StarOutline => sd_five_star(x, y, 16.0, 16.3, 7.2, 3.1).abs() - 0.88,
        IconGlyph::StarFilled => sd_five_star(x, y, 16.0, 16.3, 7.4, 3.3),
        IconGlyph::Fullscreen => {
            let tl_h = sd_segment(x, y, 10.0, 10.0, 14.2, 10.0);
            let tl_v = sd_segment(x, y, 10.0, 10.0, 10.0, 14.2);
            let tr_h = sd_segment(x, y, 22.0, 10.0, 17.8, 10.0);
            let tr_v = sd_segment(x, y, 22.0, 10.0, 22.0, 14.2);
            let bl_h = sd_segment(x, y, 10.0, 22.0, 14.2, 22.0);
            let bl_v = sd_segment(x, y, 10.0, 22.0, 10.0, 17.8);
            let br_h = sd_segment(x, y, 22.0, 22.0, 17.8, 22.0);
            let br_v = sd_segment(x, y, 22.0, 22.0, 22.0, 17.8);
            tl_h.min(tl_v)
                .min(tr_h)
                .min(tr_v)
                .min(bl_h)
                .min(bl_v)
                .min(br_h)
                .min(br_v)
                - 0.95
        }
        IconGlyph::AppMenu => {
            let top = sd_segment(x, y, 9.5, 11.2, 22.5, 11.2);
            let mid = sd_segment(x, y, 9.5, 16.0, 22.5, 16.0);
            let bot = sd_segment(x, y, 9.5, 20.8, 22.5, 20.8);
            top.min(mid).min(bot) - 1.05
        }
    }
}

pub fn render_icon_image(
    glyph: IconGlyph,
    dip_size: u32,
    fg_argb: u32,
    pill_bg_argb: Option<u32>,
    pill_radius_dip: f32,
) -> Option<Image> {
    let px_size = (dip_size * 2).max(16);
    let mut rgba = vec![0u8; (px_size * px_size * 4) as usize];

    let (fg_r, fg_g, fg_b, fg_a) = unpack_argb(fg_argb);
    let bg_rgba = pill_bg_argb.map(unpack_argb);

    let dip_f = dip_size as f32;
    let scale_to_32 = 32.0 / dip_f;
    // Anti-aliasing feather width in 32-DIP space (half a physical pixel at 2x scale)
    let aa_32 = 0.55 * scale_to_32;

    for py in 0..px_size {
        let y_dip = (py as f32 + 0.5) * 0.5;
        let y32 = y_dip * scale_to_32;
        for px in 0..px_size {
            let x_dip = (px as f32 + 0.5) * 0.5;
            let x32 = x_dip * scale_to_32;

            let mut out_r = 0.0f32;
            let mut out_g = 0.0f32;
            let mut out_b = 0.0f32;
            let mut out_a = 0.0f32;

            if let Some((br, bg, bb, ba)) = bg_rgba {
                let half = dip_f * 0.5 - 1.0;
                let d_box = sd_round_box(
                    x_dip,
                    y_dip,
                    dip_f * 0.5,
                    dip_f * 0.5,
                    half,
                    half,
                    pill_radius_dip,
                );
                let cov_bg = clamp01(0.5 - d_box / 0.55) * ba;
                out_r = br;
                out_g = bg;
                out_b = bb;
                out_a = cov_bg;
            }

            let d_glyph = glyph_sd_32(glyph, x32, y32);
            let cov_fg = clamp01(0.5 - d_glyph / aa_32) * fg_a;
            if cov_fg > 0.001 {
                let inv = 1.0 - cov_fg;
                let new_a = cov_fg + out_a * inv;
                if new_a > 1e-5 {
                    out_r = (fg_r * cov_fg + out_r * out_a * inv) / new_a;
                    out_g = (fg_g * cov_fg + out_g * out_a * inv) / new_a;
                    out_b = (fg_b * cov_fg + out_b * out_a * inv) / new_a;
                }
                out_a = new_a;
            }

            let offset = ((py * px_size + px) * 4) as usize;
            rgba[offset] = (clamp01(out_r) * 255.0 + 0.5) as u8;
            rgba[offset + 1] = (clamp01(out_g) * 255.0 + 0.5) as u8;
            rgba[offset + 2] = (clamp01(out_b) * 255.0 + 0.5) as u8;
            rgba[offset + 3] = (clamp01(out_a) * 255.0 + 0.5) as u8;
        }
    }

    let img = image_create()?;
    let ok = img.add_bitmap(
        2.0,
        px_size as c_int,
        px_size as c_int,
        ColorType::RGBA_8888,
        AlphaType::POSTMULTIPLIED,
        Some(&rgba),
    );
    if ok != 0 {
        Some(img)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy)]
pub struct IconButtonPalette {
    pub normal_fg: u32,
    pub hover_fg: u32,
    pub hover_bg: u32,
    pub press_bg: u32,
    pub disabled_fg: u32,
    pub radius_dip: f32,
}

pub fn apply_icon_button_states(
    btn: &LabelButton,
    glyph: IconGlyph,
    dip_size: u32,
    pal: IconButtonPalette,
) {
    if let Some(mut img_norm) =
        render_icon_image(glyph, dip_size, pal.normal_fg, None, pal.radius_dip)
    {
        btn.set_image(ButtonState::NORMAL, Some(&mut img_norm));
    }
    if let Some(mut img_hov) = render_icon_image(
        glyph,
        dip_size,
        pal.hover_fg,
        Some(pal.hover_bg),
        pal.radius_dip,
    ) {
        btn.set_image(ButtonState::HOVERED, Some(&mut img_hov));
    }
    if let Some(mut img_prs) = render_icon_image(
        glyph,
        dip_size,
        0xFFFF_FFFF,
        Some(pal.press_bg),
        pal.radius_dip,
    ) {
        btn.set_image(ButtonState::PRESSED, Some(&mut img_prs));
    }
    if let Some(mut img_dis) =
        render_icon_image(glyph, dip_size, pal.disabled_fg, None, pal.radius_dip)
    {
        btn.set_image(ButtonState::DISABLED, Some(&mut img_dis));
    }
}
