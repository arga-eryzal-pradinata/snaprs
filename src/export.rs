//! Saving a captured image to disk: PNG or JPEG, the user's quick-save
//! folder, and time-stamped file names.

use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, RgbaImage};

/// Image format for saves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Png,
    Jpeg,
}

impl Format {
    /// The extension without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
        }
    }

    /// Friendly name for the settings UI.
    pub fn label(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
        }
    }
}

/// Write `img` to `path` in `format`. JPEG has no alpha, so the image is
/// flattened onto white first; `quality` (1-100) applies to JPEG only.
pub fn write_image(path: &Path, img: &RgbaImage, format: Format, quality: u8) -> bool {
    let Ok(file) = std::fs::File::create(path) else {
        return false;
    };
    match format {
        Format::Png => PngEncoder::new(file)
            .write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                ExtendedColorType::Rgba8,
            )
            .is_ok(),
        Format::Jpeg => {
            let rgb = flatten_to_rgb(img);
            JpegEncoder::new_with_quality(file, quality.clamp(1, 100))
                .encode(
                    rgb.as_raw(),
                    img.width(),
                    img.height(),
                    ExtendedColorType::Rgb8,
                )
                .is_ok()
        }
    }
}

/// Convert RGBA to RGB over a white background (JPEG has no alpha).
fn flatten_to_rgb(img: &RgbaImage) -> image::RgbImage {
    image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y);
        let a = p[3] as u32;
        let over = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        image::Rgb([over(p[0]), over(p[1]), over(p[2])])
    })
}

/// A unique file name for a quick save: `snaprs-YYYYMMDD-HHMMSS.ext`.
/// `now` is passed in so the naming can be tested.
pub fn timestamped_name(now: (u32, u32, u32, u32, u32, u32), format: Format) -> String {
    let (y, mo, d, h, mi, s) = now;
    format!(
        "snaprs-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.{}",
        format.extension()
    )
}

/// The current local time as (year, month, day, hour, minute, second).
pub fn local_time_parts() -> (u32, u32, u32, u32, u32, u32) {
    let st = current_local_system_time();
    (
        st.wYear as u32,
        st.wMonth as u32,
        st.wDay as u32,
        st.wHour as u32,
        st.wMinute as u32,
        st.wSecond as u32,
    )
}

#[cfg(windows)]
fn current_local_system_time() -> windows_sys::Win32::Foundation::SYSTEMTIME {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut st = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    unsafe { GetLocalTime(&mut st) };
    st
}

#[cfg(not(windows))]
fn current_local_system_time() -> windows_sys::Win32::Foundation::SYSTEMTIME {
    windows_sys::Win32::Foundation::SYSTEMTIME {
        wYear: 1970,
        wMonth: 1,
        wDayOfWeek: 4,
        wDay: 1,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    }
}

/// The file path for a quick save into `dir`: the time-stamped name,
/// bumped with a counter if a file with that name already exists.
pub fn quick_save_path(dir: &Path, now: (u32, u32, u32, u32, u32, u32), format: Format) -> PathBuf {
    let name = timestamped_name(now, format);
    let mut path = dir.join(&name);
    if !path.exists() {
        return path;
    }
    let stem = format!(
        "snaprs-{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.0, now.1, now.2, now.3, now.4, now.5
    );
    let ext = format.extension();
    for n in 2..1000 {
        path = dir.join(format!("{stem}-{n}.{ext}"));
        if !path.exists() {
            return path;
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn timestamped_name_is_sortable_and_has_extension() {
        let name = timestamped_name((2026, 12, 26, 9, 5, 7), Format::Png);
        assert_eq!(name, "snaprs-20261226-090507.png");
        let jpg = timestamped_name((2026, 12, 26, 9, 5, 7), Format::Jpeg);
        assert_eq!(jpg, "snaprs-20261226-090507.jpg");
    }

    #[test]
    fn jpeg_has_no_alpha_and_flattens_to_white() {
        let img = RgbaImage::from_fn(2, 2, |_, _| Rgba([0, 0, 0, 0]));
        let rgb = flatten_to_rgb(&img);
        assert_eq!(*rgb.get_pixel(0, 0), image::Rgb([255, 255, 255]));
    }

    #[test]
    fn quick_save_path_bumps_a_taken_name() {
        let dir = std::env::temp_dir().join(format!(
            "snaprs-export-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = (2026, 12, 26, 9, 5, 7);
        let first = quick_save_path(&dir, now, Format::Png);
        assert_eq!(first.file_name().unwrap(), "snaprs-20261226-090507.png");
        std::fs::write(&first, b"x").unwrap();
        let second = quick_save_path(&dir, now, Format::Png);
        assert_eq!(
            second.file_name().unwrap(),
            "snaprs-20261226-090507-2.png"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_png_then_jpeg_files_exist() {
        let dir = std::env::temp_dir().join(format!(
            "snaprs-export-write-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = RgbaImage::from_fn(4, 4, |x, y| Rgba([x as u8 * 50, y as u8 * 60, 120, 255]));
        assert!(write_image(&dir.join("a.png"), &img, Format::Png, 90));
        assert!(write_image(&dir.join("b.jpg"), &img, Format::Jpeg, 90));
        assert!(dir.join("a.png").exists());
        assert!(dir.join("b.jpg").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
