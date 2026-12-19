//! Clipboard helpers built on `arboard`.

use std::borrow::Cow;

use arboard::{Clipboard, ImageData};
use image::RgbaImage;

/// Build the `arboard` image payload for `img` without copying pixel data.
fn to_image_data(img: &RgbaImage) -> ImageData<'_> {
    ImageData {
        width: img.width() as usize,
        height: img.height() as usize,
        bytes: Cow::Borrowed(img.as_raw()),
    }
}

/// Copy a captured or cropped image to the OS clipboard.
pub fn copy_image(img: &RgbaImage) -> Result<(), arboard::Error> {
    let mut clipboard = Clipboard::new()?;
    clipboard.set_image(to_image_data(img))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn image_data_carries_raw_pixels() {
        let img = RgbaImage::from_fn(2, 1, |x, _| Rgba([x as u8, 10, 20, 255]));
        let data = to_image_data(&img);
        assert_eq!(data.width, 2);
        assert_eq!(data.height, 1);
        assert_eq!(data.bytes.as_ref(), img.as_raw());
    }
}
