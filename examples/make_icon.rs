//! Generator for the SnapRS icon assets (`cargo run --example make_icon`).
//!
//! Draws the logo procedurally at 1024x1024 with signed-distance shapes
//! (smooth anti-aliasing) and writes:
//! - assets/logo.png   (512x512)
//! - assets/icon.png   (256x256, embedded in the exe for tray and windows)
//! - assets/icon.ico   (16..256 px, embedded as the exe file icon)
//!
//! Run it from the project root; the output is deterministic, so the
//! committed PNG and ICO files can be regenerated at any time.

use std::fs::File;
use std::io::Write;

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};

const RENDER: u32 = 1024;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

fn rgb(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 0xff) as f32,
        ((hex >> 8) & 0xff) as f32,
        (hex & 0xff) as f32,
    ]
}

/// Signed distance to a rounded rectangle centered at `c` with half-size `h`.
fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hx + r;
    let qy = (py - cy).abs() - hy + r;
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
}

fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

/// Distance to a line segment `a`-`b`.
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (vx, vy) = (bx - ax, by - ay);
    let (wx, wy) = (px - ax, py - ay);
    let t = ((wx * vx + wy * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    let (dx, dy) = (wx - vx * t, wy - vy * t);
    (dx * dx + dy * dy).sqrt()
}

/// Distance to a polyline.
fn sd_polyline(px: f32, py: f32, pts: &[(f32, f32)]) -> f32 {
    let mut d = f32::MAX;
    for w in pts.windows(2) {
        d = d.min(sd_segment(px, py, w[0].0, w[0].1, w[1].0, w[1].1));
    }
    d
}

/// Coverage from a signed distance; `aa` is the pixel size in shape units.
fn cover(d: f32, aa: f32) -> f32 {
    (0.5 - d / aa).clamp(0.0, 1.0)
}

/// Blend `color` over `dst` (straight alpha).
fn over(dst: &mut [f32; 4], color: [f32; 3], a: f32) {
    let a = a.clamp(0.0, 1.0);
    let out_a = a + dst[3] * (1.0 - a);
    if out_a <= 0.0 {
        return;
    }
    for i in 0..3 {
        dst[i] = (color[i] * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
    }
    dst[3] = out_a;
}

fn render() -> RgbaImage {
    let px_size = 512.0 / RENDER as f32;
    let aa = px_size * 1.25;
    let mut img = RgbaImage::new(RENDER, RENDER);
    // Shapes are authored in a 512x512 space; scale to the render size.
    let mut buf = vec![0f32; (RENDER * RENDER * 4) as usize];

    for y in 0..RENDER {
        for x in 0..RENDER {
            let sx = (x as f32 + 0.5) * px_size;
            let sy = (y as f32 + 0.5) * px_size;
            let mut c = [0.0f32, 0.0, 0.0, 0.0];

            // Tile background: dark navy gradient.
            let d = sd_round_box(sx, sy, 256.0, 256.0, 256.0, 256.0, 112.0);
            let t = ((sx + sy) / 1024.0).clamp(0.0, 1.0);
            let bg = mix(rgb(0x2c3d73), rgb(0x0b0f1a), t);
            over(&mut c, bg, cover(d, aa));

            // Selection corner brackets.
            let bw = 13.0;
            let brackets: [&[(f32, f32)]; 4] = [
                &[(128.0, 200.0), (128.0, 128.0), (200.0, 128.0)],
                &[(312.0, 128.0), (384.0, 128.0), (384.0, 200.0)],
                &[(384.0, 312.0), (384.0, 384.0), (312.0, 384.0)],
                &[(200.0, 384.0), (128.0, 384.0), (128.0, 312.0)],
            ];
            let mut db = f32::MAX;
            for b in brackets {
                db = db.min(sd_polyline(sx, sy, b) - bw);
            }
            over(&mut c, rgb(0xeef2ff), cover(db, aa));

            // Camera viewfinder bump, then body, both with a blue gradient.
            let d_vf = sd_round_box(sx, sy, 256.0, 204.0, 34.0, 26.0, 13.0);
            let blue_t = ((sy - 190.0) / 140.0).clamp(0.0, 1.0);
            let blue = mix(rgb(0x8fc0ff), rgb(0x2d5ff0), blue_t);
            over(&mut c, blue, cover(d_vf, aa));

            let d_body = sd_round_box(sx, sy, 256.0, 266.0, 80.0, 54.0, 24.0);
            over(&mut c, blue, cover(d_body, aa));

            // Soft highlight strip on the camera body.
            let d_strip = sd_round_box(sx, sy, 256.0, 224.0, 60.0, 6.0, 6.0);
            over(&mut c, rgb(0xcfe4ff), cover(d_strip, aa) * 0.35 * cover(d_body, aa));

            // Lens: dark ring, white ring, blue iris, highlight dot.
            let lens_c = (256.0, 266.0);
            over(&mut c, rgb(0x0b0f1a), cover(sd_circle(sx, sy, lens_c.0, lens_c.1, 40.0), aa));
            over(&mut c, rgb(0xf2f6ff), cover(sd_circle(sx, sy, lens_c.0, lens_c.1, 26.0), aa));
            over(&mut c, rgb(0x3a6ff7), cover(sd_circle(sx, sy, lens_c.0, lens_c.1, 15.0), aa));
            over(&mut c, rgb(0xbfe0ff), cover(sd_circle(sx, sy, lens_c.0 + 7.0, lens_c.1 - 8.0, 5.0), aa));

            let i = ((y * RENDER + x) * 4) as usize;
            buf[i] = c[0];
            buf[i + 1] = c[1];
            buf[i + 2] = c[2];
            buf[i + 3] = c[3] * 255.0;
        }
    }
    for (i, p) in buf.chunks(4).enumerate() {
        let x = (i as u32) % RENDER;
        let y = (i as u32) / RENDER;
        img.put_pixel(
            x,
            y,
            Rgba([
                p[0].round().clamp(0.0, 255.0) as u8,
                p[1].round().clamp(0.0, 255.0) as u8,
                p[2].round().clamp(0.0, 255.0) as u8,
                p[3].round().clamp(0.0, 255.0) as u8,
            ]),
        );
    }
    img
}

fn encode_png(img: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8)
        .unwrap();
    out
}

fn main() {
    let big = render();
    let logo = image::imageops::resize(&big, 512, 512, image::imageops::FilterType::Lanczos3);
    let icon = image::imageops::resize(&big, 256, 256, image::imageops::FilterType::Lanczos3);

    std::fs::write("assets/logo.png", encode_png(&logo)).unwrap();
    std::fs::write("assets/icon.png", encode_png(&icon)).unwrap();

    // ICO with PNG-compressed entries.
    let sizes: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    let mut images = Vec::new();
    for &s in &sizes {
        let small = image::imageops::resize(&big, s, s, image::imageops::FilterType::Lanczos3);
        images.push(encode_png(&small));
    }
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (i, &s) in sizes.iter().enumerate() {
        let len = images[i].len() as u32;
        let b = if s >= 256 { 0u8 } else { s as u8 };
        ico.push(b); // width
        ico.push(b); // height
        ico.push(0); // colors
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&len.to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += len;
    }
    for data in &images {
        ico.extend_from_slice(data);
    }
    let mut f = File::create("assets/icon.ico").unwrap();
    f.write_all(&ico).unwrap();
    println!("wrote assets/logo.png, assets/icon.png, assets/icon.ico");
}
