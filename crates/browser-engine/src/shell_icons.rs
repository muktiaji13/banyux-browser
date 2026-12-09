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
    BanyuxCrest,
    Home,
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
    UserProfile,
    LoginKey,
    NewWindow,
    PrivateMask,
    ReopenTab,
    HistoryClock,
    DownloadArrow,
    ExtensionPuzzle,
    DiagnosticsPulse,
    SettingsSliders,
    ZoomIn,
    ZoomOut,
    Printer,
    CodeBrackets,
    InfoCircle,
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
        IconGlyph::BanyuxCrest => {
            // Architectural rounded crest with inner meridian & compass equator
            let outer = sd_round_box(x, y, 16.0, 16.0, 8.2, 8.2, 3.0).abs() - 0.98;
            let globe = (((x - 16.0).powi(2) + (y - 16.0).powi(2)).sqrt() - 4.9).abs() - 0.85;
            let meridian = sd_segment(x, y, 16.0, 11.2, 16.0, 20.8) - 0.82;
            let equator = sd_segment(x, y, 11.2, 16.0, 20.8, 16.0) - 0.82;
            outer.min(globe).min(meridian).min(equator)
        }
        IconGlyph::Home => {
            let roof_l = sd_segment(x, y, 8.6, 15.6, 16.0, 9.2) - stroke;
            let roof_r = sd_segment(x, y, 16.0, 9.2, 23.4, 15.6) - stroke;
            let wall_l = sd_segment(x, y, 10.8, 14.2, 10.8, 22.0) - 0.98;
            let wall_r = sd_segment(x, y, 21.2, 14.2, 21.2, 22.0) - 0.98;
            let floor_l = sd_segment(x, y, 10.8, 22.0, 14.2, 22.0) - 0.98;
            let floor_r = sd_segment(x, y, 17.8, 22.0, 21.2, 22.0) - 0.98;
            let door_l = sd_segment(x, y, 14.2, 22.0, 14.2, 17.2) - 0.88;
            let door_r = sd_segment(x, y, 17.8, 22.0, 17.8, 17.2) - 0.88;
            let door_t = sd_segment(x, y, 14.2, 17.2, 17.8, 17.2) - 0.88;
            roof_l
                .min(roof_r)
                .min(wall_l)
                .min(wall_r)
                .min(floor_l)
                .min(floor_r)
                .min(door_l)
                .min(door_r)
                .min(door_t)
        }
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
        IconGlyph::UserProfile => {
            let dx_h = x - 16.0;
            let dy_h = y - 11.8;
            let head = ((dx_h * dx_h + dy_h * dy_h).sqrt() - 3.6).abs() - stroke;
            let dx_s = x - 16.0;
            let dy_s = y - 24.4;
            let r_s = (dx_s * dx_s + dy_s * dy_s).sqrt();
            let shoulders = if (17.0..=23.2).contains(&y) {
                (r_s - 6.8).abs() - stroke
            } else {
                99.0
            };
            head.min(shoulders)
        }
        IconGlyph::LoginKey => {
            let dx = x - 11.8;
            let dy = y - 16.0;
            let ring = ((dx * dx + dy * dy).sqrt() - 3.6).abs() - stroke;
            let shaft = sd_segment(x, y, 15.4, 16.0, 23.4, 16.0) - stroke;
            let tooth1 = sd_segment(x, y, 19.8, 16.0, 19.8, 19.4) - stroke;
            let tooth2 = sd_segment(x, y, 22.8, 16.0, 22.8, 19.8) - stroke;
            ring.min(shaft).min(tooth1).min(tooth2)
        }
        IconGlyph::NewWindow => {
            let frame = sd_round_box(x, y, 16.0, 16.0, 7.2, 6.2, 1.8).abs() - 0.95;
            let bar = sd_segment(x, y, 9.2, 13.2, 22.8, 13.2) - 0.9;
            frame.min(bar)
        }
        IconGlyph::PrivateMask => {
            let brim = sd_segment(x, y, 7.5, 13.2, 24.5, 13.2) - stroke;
            let crown = sd_round_box(x, y, 16.0, 10.6, 4.4, 2.2, 1.0).abs() - 0.9;
            let l_lens = (((x - 11.8).powi(2) + (y - 18.2).powi(2)).sqrt() - 3.1).abs() - 0.95;
            let r_lens = (((x - 20.2).powi(2) + (y - 18.2).powi(2)).sqrt() - 3.1).abs() - 0.95;
            let bridge = sd_segment(x, y, 14.9, 18.0, 17.1, 18.0) - 0.9;
            brim.min(crown).min(l_lens).min(r_lens).min(bridge)
        }
        IconGlyph::ReopenTab => {
            let top = sd_segment(x, y, 10.2, 13.0, 18.5, 13.0) - stroke;
            let bot = sd_segment(x, y, 13.0, 21.0, 18.5, 21.0) - stroke;
            let dx = x - 18.5;
            let dy = y - 17.0;
            let curve = if x >= 18.2 {
                (((dx * dx + dy * dy).sqrt()) - 4.0).abs() - stroke
            } else {
                99.0
            };
            let head_a = sd_segment(x, y, 10.2, 13.0, 13.8, 9.6) - stroke;
            let head_b = sd_segment(x, y, 10.2, 13.0, 13.8, 16.4) - stroke;
            top.min(bot).min(curve).min(head_a).min(head_b)
        }
        IconGlyph::HistoryClock => {
            let ring = (((x - 16.0).powi(2) + (y - 16.0).powi(2)).sqrt() - 7.2).abs() - stroke;
            let h1 = sd_segment(x, y, 16.0, 11.6, 16.0, 16.0) - stroke;
            let h2 = sd_segment(x, y, 16.0, 16.0, 19.6, 18.2) - stroke;
            ring.min(h1).min(h2)
        }
        IconGlyph::DownloadArrow => {
            let shaft = sd_segment(x, y, 16.0, 8.5, 16.0, 18.4) - stroke;
            let wl = sd_segment(x, y, 11.8, 14.6, 16.0, 18.8) - stroke;
            let wr = sd_segment(x, y, 20.2, 14.6, 16.0, 18.8) - stroke;
            let tray = sd_segment(x, y, 9.5, 22.4, 22.5, 22.4) - stroke;
            shaft.min(wl).min(wr).min(tray)
        }
        IconGlyph::ExtensionPuzzle => {
            let body = sd_round_box(x, y, 15.2, 16.8, 5.4, 5.4, 1.5).abs() - 0.95;
            let top_tab = (((x - 15.2).powi(2) + (y - 9.8).powi(2)).sqrt() - 2.0).abs() - 0.9;
            let right_tab = (((x - 22.2).powi(2) + (y - 16.8).powi(2)).sqrt() - 2.0).abs() - 0.9;
            body.min(top_tab).min(right_tab)
        }
        IconGlyph::DiagnosticsPulse => {
            let s1 = sd_segment(x, y, 7.6, 16.0, 11.6, 16.0);
            let s2 = sd_segment(x, y, 11.6, 16.0, 14.0, 10.0);
            let s3 = sd_segment(x, y, 14.0, 10.0, 17.8, 22.0);
            let s4 = sd_segment(x, y, 17.8, 22.0, 20.4, 16.0);
            let s5 = sd_segment(x, y, 20.4, 16.0, 24.4, 16.0);
            s1.min(s2).min(s3).min(s4).min(s5) - stroke
        }
        IconGlyph::SettingsSliders => {
            let t1 = sd_segment(x, y, 8.8, 11.0, 23.2, 11.0) - 0.9;
            let t2 = sd_segment(x, y, 8.8, 16.0, 23.2, 16.0) - 0.9;
            let t3 = sd_segment(x, y, 8.8, 21.0, 23.2, 21.0) - 0.9;
            let k1 = ((x - 13.0).powi(2) + (y - 11.0).powi(2)).sqrt() - 2.1;
            let k2 = ((x - 19.2).powi(2) + (y - 16.0).powi(2)).sqrt() - 2.1;
            let k3 = ((x - 14.4).powi(2) + (y - 21.0).powi(2)).sqrt() - 2.1;
            t1.min(t2).min(t3).min(k1).min(k2).min(k3)
        }
        IconGlyph::ZoomIn => {
            let lens = (((x - 14.4).powi(2) + (y - 14.4).powi(2)).sqrt() - 5.4).abs() - 0.95;
            let handle = sd_segment(x, y, 18.4, 18.4, 22.8, 22.8) - stroke;
            let h = sd_segment(x, y, 12.1, 14.4, 16.7, 14.4) - 0.9;
            let v = sd_segment(x, y, 14.4, 12.1, 14.4, 16.7) - 0.9;
            lens.min(handle).min(h).min(v)
        }
        IconGlyph::ZoomOut => {
            let lens = (((x - 14.4).powi(2) + (y - 14.4).powi(2)).sqrt() - 5.4).abs() - 0.95;
            let handle = sd_segment(x, y, 18.4, 18.4, 22.8, 22.8) - stroke;
            let h = sd_segment(x, y, 12.1, 14.4, 16.7, 14.4) - 0.9;
            lens.min(handle).min(h)
        }
        IconGlyph::Printer => {
            let body = sd_round_box(x, y, 16.0, 16.2, 7.2, 3.4, 1.4).abs() - 0.95;
            let top_sheet = sd_round_box(x, y, 16.0, 10.6, 4.4, 2.0, 0.6).abs() - 0.85;
            let bot_sheet = sd_round_box(x, y, 16.0, 21.2, 4.4, 2.2, 0.6).abs() - 0.85;
            body.min(top_sheet).min(bot_sheet)
        }
        IconGlyph::CodeBrackets => {
            let l1 = sd_segment(x, y, 13.4, 11.2, 8.8, 16.0);
            let l2 = sd_segment(x, y, 8.8, 16.0, 13.4, 20.8);
            let r1 = sd_segment(x, y, 18.6, 11.2, 23.2, 16.0);
            let r2 = sd_segment(x, y, 23.2, 16.0, 18.6, 20.8);
            l1.min(l2).min(r1).min(r2) - stroke
        }
        IconGlyph::InfoCircle => {
            let ring = (((x - 16.0).powi(2) + (y - 16.0).powi(2)).sqrt() - 7.4).abs() - stroke;
            let stem = sd_segment(x, y, 16.0, 15.2, 16.0, 20.2) - 1.1;
            let dot = ((x - 16.0).powi(2) + (y - 11.8).powi(2)).sqrt() - 1.25;
            ring.min(stem).min(dot)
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
