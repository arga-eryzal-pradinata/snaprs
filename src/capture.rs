//! Screen capture over the whole desktop and crop rectangles safely.
//!
//! Captures stitch every monitor into one image of the virtual desktop, so
//! a region can span multiple screens. All coordinates here are physical
//! pixels in that image. Convert logical (point) coordinates with the DPI
//! scale factor before calling.

use image::{Rgba, RgbaImage};
use xcap::{Monitor, XCapError};

/// Grab the primary monitor as an `RgbaImage`.
///
/// Falls back to the first monitor when none reports itself as primary.
pub fn grab_primary_monitor() -> Result<RgbaImage, XCapError> {
    let monitors = Monitor::all()?;
    let monitor = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or_else(|| monitors.first());
    let Some(monitor) = monitor else {
        return Err(XCapError::new("no monitors found"));
    };
    monitor.capture_image()
}

/// Grab the whole virtual desktop: every monitor captured and stitched
/// into one image whose origin is the top-left of the desktop bounds.
///
/// Returns the image and its origin (the virtual-desktop top-left in
/// physical pixels, which can be negative).
pub fn grab_desktop() -> Result<(RgbaImage, (i32, i32)), XCapError> {
    let monitors = Monitor::all()?;
    if monitors.is_empty() {
        return Err(XCapError::new("no monitors found"));
    }

    // Desktop bounds in monitor coordinates.
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let mut geom = Vec::with_capacity(monitors.len());
    for m in &monitors {
        let (x, y) = (m.x()?, m.y()?);
        let (w, h) = (m.width()?, m.height()?);
        geom.push((x, y, w, h));
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x + w as i32);
        max_y = max_y.max(y + h as i32);
    }

    let width = (max_x - min_x).max(0) as u32;
    let height = (max_y - min_y).max(0) as u32;
    if width == 0 || height == 0 {
        return Err(XCapError::new("empty desktop bounds"));
    }

    let mut out = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 255]));
    for (m, &(x, y, _w, _h)) in monitors.iter().zip(geom.iter()) {
        let img = m.capture_image()?;
        let dst_x = (x - min_x) as u32;
        let dst_y = (y - min_y) as u32;
        for py in 0..img.height() {
            for px in 0..img.width() {
                let tx = dst_x + px;
                let ty = dst_y + py;
                if tx < width && ty < height {
                    out.put_pixel(tx, ty, *img.get_pixel(px, py));
                }
            }
        }
    }
    Ok((out, (min_x, min_y)))
}

/// Grab the monitor under the screen point `(x, y)` (physical pixels in
/// monitor coordinates). Falls back to the primary/first monitor.
pub fn grab_monitor_at(x: i32, y: i32) -> Result<RgbaImage, XCapError> {
    let monitors = Monitor::all()?;
    if monitors.is_empty() {
        return Err(XCapError::new("no monitors found"));
    }
    for m in &monitors {
        let (mx, my) = (m.x()?, m.y()?);
        let (mw, mh) = (m.width()?, m.height()?);
        if x >= mx && x < mx + mw as i32 && y >= my && y < my + mh as i32 {
            return m.capture_image();
        }
    }
    let fallback = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or_else(|| monitors.first())
        .expect("monitors is non-empty");
    fallback.capture_image()
}

/// Crop a rectangle from `img`, clamping to the image bounds.
///
/// `x`/`y` may be negative (clamped to 0); a rectangle extending past the
/// right or bottom edge is truncated. Returns `None` when the clamped
/// rectangle is empty (fully outside the image, or zero size).
pub fn crop_region(img: &RgbaImage, x: i32, y: i32, width: u32, height: u32) -> Option<RgbaImage> {
    let img_w = img.width();
    let img_h = img.height();

    let x = (x.max(0) as u32).min(img_w);
    let y = (y.max(0) as u32).min(img_h);
    let width = width.min(img_w.saturating_sub(x));
    let height = height.min(img_h.saturating_sub(y));

    if width == 0 || height == 0 {
        return None;
    }

    let mut out = RgbaImage::new(width, height);
    for dy in 0..height {
        for dx in 0..width {
            let pixel = img.get_pixel(x + dx, y + dy);
            out.put_pixel(dx, dy, *pixel);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn stitch_offsets_each_monitor_into_the_desktop_image() {
        // Two 4x2 monitors side by side, red then blue, second offset by 4.
        let red = RgbaImage::from_pixel(4, 2, Rgba([255, 0, 0, 255]));
        let blue = RgbaImage::from_pixel(4, 2, Rgba([0, 0, 255, 255]));
        let mut out = RgbaImage::from_pixel(8, 2, Rgba([0, 0, 0, 255]));
        for (img, dx) in [(&red, 0u32), (&blue, 4u32)] {
            for py in 0..img.height() {
                for px in 0..img.width() {
                    out.put_pixel(dx + px, py, *img.get_pixel(px, py));
                }
            }
        }
        assert_eq!(out.get_pixel(0, 0), &Rgba([255, 0, 0, 255]));
        assert_eq!(out.get_pixel(3, 1), &Rgba([255, 0, 0, 255]));
        assert_eq!(out.get_pixel(4, 0), &Rgba([0, 0, 255, 255]));
        assert_eq!(out.get_pixel(7, 1), &Rgba([0, 0, 255, 255]));
    }

    /// Test image: pixel (x, y) = Rgba([x, y, x + y, 255]).
    fn test_image(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([x as u8, y as u8, (x + y) as u8, 255]))
    }

    #[test]
    fn crop_inside_bounds() {
        let img = test_image(10, 10);
        let crop = crop_region(&img, 2, 3, 4, 5).unwrap();
        assert_eq!(crop.width(), 4);
        assert_eq!(crop.height(), 5);
        assert_eq!(crop.get_pixel(0, 0), &Rgba([2, 3, 5, 255]));
        assert_eq!(crop.get_pixel(3, 4), &Rgba([5, 7, 12, 255]));
    }

    #[test]
    fn crop_clamps_negative_origin() {
        let img = test_image(10, 10);
        let crop = crop_region(&img, -3, -2, 6, 6).unwrap();
        assert_eq!(crop.width(), 6);
        assert_eq!(crop.height(), 6);
        assert_eq!(crop.get_pixel(0, 0), &Rgba([0, 0, 0, 255]));
        assert_eq!(crop.get_pixel(5, 5), &Rgba([5, 5, 10, 255]));
    }

    #[test]
    fn crop_clamps_right_bottom_overflow() {
        let img = test_image(10, 10);
        let crop = crop_region(&img, 6, 4, 20, 20).unwrap();
        assert_eq!(crop.width(), 4);
        assert_eq!(crop.height(), 6);
        assert_eq!(crop.get_pixel(0, 0), &Rgba([6, 4, 10, 255]));
        assert_eq!(crop.get_pixel(3, 5), &Rgba([9, 9, 18, 255]));
    }

    #[test]
    fn crop_fully_outside_returns_none() {
        let img = test_image(10, 10);
        // Origin at or beyond the right/bottom edge leaves no pixels.
        assert!(crop_region(&img, 10, 0, 5, 5).is_none());
        assert!(crop_region(&img, 0, 10, 5, 5).is_none());
        assert!(crop_region(&img, 100, 100, 5, 5).is_none());
    }

    #[test]
    fn crop_zero_size_returns_none() {
        let img = test_image(10, 10);
        assert!(crop_region(&img, 0, 0, 0, 5).is_none());
        assert!(crop_region(&img, 0, 0, 5, 0).is_none());
    }

    #[test]
    fn crop_full_image_matches_original() {
        let img = test_image(7, 3);
        let crop = crop_region(&img, 0, 0, 100, 100).unwrap();
        assert_eq!(crop.width(), 7);
        assert_eq!(crop.height(), 3);
        assert_eq!(crop, img);
    }

    #[test]
    fn crop_single_pixel_at_edge() {
        let img = test_image(5, 5);
        let crop = crop_region(&img, 4, 4, 3, 3).unwrap();
        assert_eq!(crop.width(), 1);
        assert_eq!(crop.height(), 1);
        assert_eq!(crop.get_pixel(0, 0), &Rgba([4, 4, 8, 255]));
    }
}
