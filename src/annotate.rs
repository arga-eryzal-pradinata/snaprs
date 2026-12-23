//! Annotation model and software pixel flattening.
//!
//! Every coordinate in this module is a pixel relative to the top-left
//! corner of the cropped image. Flattening bakes a list of annotations
//! into a copy of the crop in list order: later items draw on top, so a
//! pixelate added after a rect also blurs the rect under it.

use image::{Rgba, RgbaImage};

/// Annotation color: plain RGBA, no premultiplication.
pub type Color = Rgba<u8>;

/// A stroked rectangle outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RectAnn {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub color: Color,
    /// Outline thickness in pixels (min 1).
    pub stroke_width: u32,
}

/// An arrow: a thick line from `(x1, y1)` to `(x2, y2)` with a V head at
/// the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrowAnn {
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub color: Color,
    /// Line thickness in pixels (min 1); the head scales with it.
    pub width: u32,
}

/// A text label rendered with a built-in 3x5 bitmap font and pasted at
/// `(x, y)` (top-left of the first glyph).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextAnn {
    pub x: i32,
    pub y: i32,
    pub text: String,
    pub color: Color,
    /// Font scale: a font pixel becomes `font_size` x `font_size`.
    pub font_size: u32,
}

/// A pixelation (box blur) over a rectangle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelateAnn {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Average block edge in pixels (min 1).
    pub block_size: u32,
}

/// One annotation to bake into the crop.
#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    Rect(RectAnn),
    Arrow(ArrowAnn),
    Text(TextAnn),
    Pixelate(PixelateAnn),
}

/// Undo history: snapshots of the annotation list, taken before each
/// change. LIFO: the last snapshot is undone first.
#[derive(Debug, Default)]
pub struct UndoStack {
    states: Vec<Vec<Annotation>>,
}

impl UndoStack {
    pub fn new() -> Self {
        Self {
            states: Vec::new(),
        }
    }

    /// Remember the current state. Call before mutating the list.
    pub fn push_snapshot(&mut self, items: &[Annotation]) {
        self.states.push(items.to_vec());
    }

    /// Restore the most recent snapshot. `None` when nothing to undo.
    pub fn pop(&mut self) -> Option<Vec<Annotation>> {
        self.states.pop()
    }

    pub fn len(&self) -> usize {
        self.states.len()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }
}

/// The annotation state for one crop: current items plus undo/redo history.
#[derive(Debug, Default)]
pub struct AnnotationLayer {
    pub items: Vec<Annotation>,
    undo: UndoStack,
    redo: UndoStack,
}

impl AnnotationLayer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True when there is a change that [`undo`](Self::undo) can revert.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// True when there is an undone change that [`redo`](Self::redo) can reapply.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Add an annotation, remembering the previous state for undo.
    /// Any redo history is discarded.
    pub fn add(&mut self, ann: Annotation) {
        self.undo.push_snapshot(&self.items);
        self.redo = UndoStack::new();
        self.items.push(ann);
    }

    /// Undo the last change. Returns `true` when a change was undone.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(items) => {
                self.redo.push_snapshot(&self.items);
                self.items = items;
                true
            }
            None => false,
        }
    }

    /// Reapply the last undone change. Returns `true` when one was redone.
    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(items) => {
                self.undo.push_snapshot(&self.items);
                self.items = items;
                true
            }
            None => false,
        }
    }

    /// Remove all annotations (undoable).
    pub fn clear(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.undo.push_snapshot(&self.items);
        self.redo = UndoStack::new();
        self.items.clear();
    }
}

/// Bake all annotations into a copy of `base` (the cropped image).
///
/// Items are applied in list order: each one draws on top of what came
/// before, so a pixelate after a rect also blurs the rect.
pub fn flatten(base: &RgbaImage, items: &[Annotation]) -> RgbaImage {
    let mut img = base.clone();
    for item in items {
        match item {
            Annotation::Rect(r) => draw_rect(&mut img, r),
            Annotation::Arrow(a) => draw_arrow(&mut img, a),
            Annotation::Text(t) => draw_text(&mut img, t),
            Annotation::Pixelate(p) => {
                apply_pixelate(&mut img, p.x, p.y, p.width, p.height, p.block_size);
            }
        }
    }
    img
}

// --- low-level pixel helpers (all software, no GPU) -------------------

/// Write one pixel, dropping writes outside the image.
fn put(img: &mut RgbaImage, x: i32, y: i32, color: Color) {
    if x < 0 || y < 0 {
        return;
    }
    let (ux, uy) = (x as u32, y as u32);
    if ux < img.width() && uy < img.height() {
        img.put_pixel(ux, uy, color);
    }
}

/// Fill a (clamped) rectangle.
fn fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, color: Color) {
    for dy in 0..h.max(0) {
        for dx in 0..w.max(0) {
            put(img, x + dx, y + dy, color);
        }
    }
}

/// A `width` x `width` filled square centered on `(x, y)`.
fn put_thick(img: &mut RgbaImage, x: i32, y: i32, width: u32, color: Color) {
    let half = (width.max(1) as i32 - 1) / 2;
    for dy in -half..=half {
        for dx in -half..=half {
            put(img, x + dx, y + dy, color);
        }
    }
}

/// A thick straight line (Bresenham) sampled at every pixel.
fn thick_line(
    img: &mut RgbaImage,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    width: u32,
    color: Color,
) {
    let dx = (x2 - x1).abs();
    let dy = (y2 - y1).abs();
    let steps = dx.max(dy).max(1);
    let mut px = x1 as f64;
    let mut py = y1 as f64;
    let sx = if x1 < x2 { 1.0 } else { -1.0 };
    let sy = if y1 < y2 { 1.0 } else { -1.0 };
    let mut err = dx as f64 - dy as f64;
    for _ in 0..=steps {
        put_thick(img, px.round() as i32, py.round() as i32, width, color);
        let e2 = 2.0 * err;
        if e2 >= -dy as f64 {
            err -= dy as f64;
            px += sx;
        }
        if e2 <= dx as f64 {
            err += dx as f64;
            py += sy;
        }
    }
}

/// A stroked rectangle outline.
fn draw_rect(img: &mut RgbaImage, r: &RectAnn) {
    let t = r.stroke_width.max(1) as i32;
    let x1 = r.x + r.width.max(t);
    let y1 = r.y + r.height.max(t);
    fill_rect(img, r.x, r.y, x1 - r.x, t, r.color); // top
    fill_rect(img, r.x, y1 - t, x1 - r.x, t, r.color); // bottom
    fill_rect(img, r.x, r.y, t, y1 - r.y, r.color); // left
    fill_rect(img, x1 - t, r.y, t, y1 - r.y, r.color); // right
}

/// A thick line plus a V head at `(x2, y2)`.
fn draw_arrow(img: &mut RgbaImage, a: &ArrowAnn) {
    let width = a.width.max(1);
    let (dx, dy) = (a.x2 as f64 - a.x1 as f64, a.y2 as f64 - a.y1 as f64);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let head = 4.0 * width as f64;
    // The shaft stops before the head so it does not poke through it.
    let lx2 = a.x2 as f64 - dx / len * head;
    let ly2 = a.y2 as f64 - dy / len * head;
    thick_line(img, a.x1, a.y1, lx2.round() as i32, ly2.round() as i32, width, a.color);
    // Head wings at +/-150 degrees from the arrow direction.
    let angle = dy.atan2(dx);
    for da in [150f64.to_radians(), -150f64.to_radians()] {
        let wa = angle + da;
        let ex = a.x2 as f64 + head * wa.cos();
        let ey = a.y2 as f64 + head * wa.sin();
        thick_line(img, a.x2, a.y2, ex.round() as i32, ey.round() as i32, width, a.color);
    }
}

/// Built-in 3x5 bitmap font. Each row is 3 bits: 4 = left pixel,
/// 2 = middle, 1 = right. ASCII letters, digits and a few symbols.
fn glyph(c: char) -> Option<[u8; 5]> {
    match c.to_ascii_uppercase() {
        'A' => Some([2, 5, 7, 5, 5]),
        'B' => Some([6, 5, 6, 5, 6]),
        'C' => Some([3, 4, 4, 4, 3]),
        'D' => Some([6, 5, 5, 5, 6]),
        'E' => Some([7, 4, 6, 4, 7]),
        'F' => Some([7, 4, 6, 4, 4]),
        'G' => Some([3, 4, 5, 5, 3]),
        'H' => Some([5, 5, 7, 5, 5]),
        'I' => Some([7, 2, 2, 2, 7]),
        'J' => Some([1, 1, 1, 5, 2]),
        'K' => Some([5, 5, 6, 5, 5]),
        'L' => Some([4, 4, 4, 4, 7]),
        'M' => Some([5, 7, 7, 5, 5]),
        'N' => Some([5, 7, 5, 5, 5]),
        'O' => Some([7, 5, 5, 5, 7]),
        'P' => Some([6, 5, 6, 4, 4]),
        'Q' => Some([5, 5, 5, 6, 1]),
        'R' => Some([6, 5, 6, 5, 5]),
        'S' => Some([3, 4, 2, 1, 6]),
        'T' => Some([7, 2, 2, 2, 2]),
        'U' => Some([5, 5, 5, 5, 7]),
        'V' => Some([5, 5, 5, 5, 2]),
        'W' => Some([5, 5, 7, 7, 5]),
        'X' => Some([5, 5, 2, 5, 5]),
        'Y' => Some([5, 5, 2, 2, 2]),
        'Z' => Some([7, 1, 2, 4, 7]),
        '0' => Some([2, 5, 5, 5, 2]),
        '1' => Some([2, 6, 2, 2, 7]),
        '2' => Some([6, 1, 2, 4, 7]),
        '3' => Some([6, 1, 2, 1, 6]),
        '4' => Some([5, 5, 7, 1, 1]),
        '5' => Some([7, 4, 6, 1, 6]),
        '6' => Some([3, 4, 6, 5, 6]),
        '7' => Some([7, 1, 2, 2, 2]),
        '8' => Some([6, 5, 6, 5, 6]),
        '9' => Some([6, 5, 7, 1, 6]),
        ' ' => Some([0, 0, 0, 0, 0]),
        '.' => Some([0, 0, 0, 0, 2]),
        ',' => Some([0, 0, 0, 2, 4]),
        ':' => Some([0, 2, 0, 2, 0]),
        '!' => Some([2, 2, 2, 0, 2]),
        '?' => Some([6, 1, 2, 0, 2]),
        '-' => Some([0, 0, 2, 0, 0]),
        '+' => Some([0, 2, 7, 2, 0]),
        '/' => Some([1, 1, 2, 4, 4]),
        '(' => Some([1, 2, 2, 2, 1]),
        ')' => Some([4, 2, 2, 2, 4]),
        '_' => Some([0, 0, 0, 0, 7]),
        '=' => Some([0, 7, 0, 7, 0]),
        '#' => Some([5, 7, 5, 0, 0]),
        '*' => Some([5, 7, 2, 7, 5]),
        '<' => Some([1, 2, 4, 2, 1]),
        '>' => Some([4, 2, 1, 2, 4]),
        '|' => Some([2, 2, 2, 2, 2]),
        '^' => Some([2, 5, 5, 0, 0]),
        '"' => Some([5, 5, 0, 0, 0]),
        '\'' => Some([2, 2, 0, 0, 0]),
        '~' => Some([0, 0, 5, 2, 0]),
        '%' => Some([5, 1, 2, 4, 7]),
        '&' => Some([2, 5, 2, 5, 3]),
        '[' => Some([4, 4, 4, 4, 7]),
        ']' => Some([1, 1, 1, 1, 7]),
        '{' => Some([1, 2, 4, 2, 1]),
        '}' => Some([4, 2, 1, 2, 4]),
        _ => None,
    }
}

/// Render text with the built-in 3x5 font at `(x, y)`.
fn draw_text(img: &mut RgbaImage, t: &TextAnn) {
    let fs = t.font_size.max(1) as i32;
    let mut pen_x = t.x;
    for c in t.text.chars() {
        if let Some(rows) = glyph(c) {
            for (row_i, &row) in rows.iter().enumerate() {
                for col in 0..3 {
                    if row & (4 >> col) != 0 {
                        let px = pen_x + col * fs;
                        let py = t.y + (row_i as i32) * fs;
                        fill_rect(img, px, py, fs, fs, t.color);
                    }
                }
            }
        }
        // Advance one glyph cell (3 wide) plus one gap pixel, scaled.
        pen_x += 4 * fs;
    }
}

/// Pixelate the (clamped) rectangle: every `block_size` x `block_size`
/// block is replaced by the average of its source pixels.
///
/// Averages come from the pre-pixelation pixels, so blocks never feed
/// into each other.
pub fn apply_pixelate(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    block_size: u32,
) {
    let (img_w, img_h) = (img.width() as i32, img.height() as i32);
    let x0 = x.max(0).min(img_w);
    let y0 = y.max(0).min(img_h);
    let x1 = (x + width).max(0).min(img_w);
    let y1 = (y + height).max(0).min(img_h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let block = block_size.max(1) as i32;

    // Source pixels for the region, so blocks average unmodified data.
    let mut src: Vec<Color> = Vec::with_capacity(((y1 - y0) * (x1 - x0)) as usize);
    for py in y0..y1 {
        for px in x0..x1 {
            src.push(*img.get_pixel(px as u32, py as u32));
        }
    }
    let idx = |px: i32, py: i32| ((py - y0) * (x1 - x0) + (px - x0)) as usize;

    let mut py = y0;
    while py < y1 {
        let by1 = (py + block).min(y1);
        let mut px = x0;
        while px < x1 {
            let bx1 = (px + block).min(x1);
            let mut r: u64 = 0;
            let mut g: u64 = 0;
            let mut b: u64 = 0;
            let mut a: u64 = 0;
            for sy in py..by1 {
                for sx in px..bx1 {
                    let s = &src[idx(sx, sy)];
                    r += s[0] as u64;
                    g += s[1] as u64;
                    b += s[2] as u64;
                    a += s[3] as u64;
                }
            }
            let n = ((bx1 - px) * (by1 - py)) as u64;
            let avg = Rgba([(r / n) as u8, (g / n) as u8, (b / n) as u8, (a / n) as u8]);
            for sy in py..by1 {
                for sx in px..bx1 {
                    img.put_pixel(sx as u32, sy as u32, avg);
                }
            }
            px = bx1;
        }
        py = by1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
    const BLACK: Rgba<u8> = Rgba([0, 0, 0, 255]);

    // --- pixelate ----------------------------------------------------

    #[test]
    fn pixelate_uniform_region_stays_uniform() {
        let mut img = RgbaImage::from_fn(8, 8, |_, _| Rgba([10, 20, 30, 255]));
        apply_pixelate(&mut img, 0, 0, 8, 8, 4);
        for py in 0..8 {
            for px in 0..8 {
                assert_eq!(img.get_pixel(px, py), &Rgba([10, 20, 30, 255]));
            }
        }
    }

    #[test]
    fn pixelate_averages_a_two_color_region() {
        // 2x2 checkerboard: average is (0+255+255+0)/4 = 127 per channel.
        let mut img = RgbaImage::from_fn(2, 2, |x, y| {
            if (x + y) % 2 == 0 {
                WHITE
            } else {
                BLACK
            }
        });
        apply_pixelate(&mut img, 0, 0, 2, 2, 2);
        for py in 0..2 {
            for px in 0..2 {
                assert_eq!(img.get_pixel(px, py), &Rgba([127, 127, 127, 255]));
            }
        }
    }

    #[test]
    fn pixelate_clamps_out_of_bounds() {
        // Region extends past every edge; must not panic and must only
        // touch in-bounds pixels.
        let mut img = RgbaImage::from_fn(4, 4, |x, _y| {
            if x < 2 {
                BLACK
            } else {
                WHITE
            }
        });
        let outside_before = *img.get_pixel(3, 3);
        apply_pixelate(&mut img, -5, -5, 20, 20, 3);
        assert_eq!(img.get_pixel(3, 3), &outside_before);
        // Block (0,0) is 3x3: two black columns + one white column,
        // so the average is 3*255/9 = 85 per channel.
        assert_eq!(img.get_pixel(0, 0), &Rgba([85, 85, 85, 255]));
    }

    #[test]
    fn pixelate_blocks_do_not_feed_each_other() {
        // 8x8, left 4 columns black, right 4 columns white, block 4.
        let mut img = RgbaImage::from_fn(8, 8, |x, _| if x < 4 { BLACK } else { WHITE });
        apply_pixelate(&mut img, 0, 0, 8, 8, 4);
        assert_eq!(img.get_pixel(0, 0), &BLACK);
        assert_eq!(img.get_pixel(3, 7), &BLACK);
        assert_eq!(img.get_pixel(4, 0), &WHITE);
        assert_eq!(img.get_pixel(7, 7), &WHITE);
    }

    // --- undo stack ---------------------------------------------------

    fn rect_at(x: i32) -> Annotation {
        Annotation::Rect(RectAnn {
            x,
            y: 0,
            width: 10,
            height: 10,
            color: Rgba([255, 0, 0, 255]),
            stroke_width: 1,
        })
    }

    #[test]
    fn undo_restores_previous_states_in_lifo_order() {
        let mut layer = AnnotationLayer::new();
        layer.add(rect_at(0));
        layer.add(rect_at(1));
        assert_eq!(layer.len(), 2);

        assert!(layer.undo());
        assert_eq!(layer.len(), 1);
        assert_eq!(layer.items[0], rect_at(0));

        assert!(layer.undo());
        assert!(layer.is_empty());

        assert!(!layer.undo()); // nothing left to undo
        assert!(layer.is_empty());
    }

    #[test]
    fn undo_stack_pop_returns_none_when_empty() {
        let mut stack = UndoStack::new();
        assert!(stack.pop().is_none());
        stack.push_snapshot(&[rect_at(0)]);
        let popped = stack.pop().unwrap();
        assert_eq!(popped, vec![rect_at(0)]);
        assert!(stack.is_empty());
    }

    #[test]
    fn clear_is_undoable() {
        let mut layer = AnnotationLayer::new();
        layer.add(rect_at(0));
        layer.add(rect_at(1));
        layer.clear();
        assert!(layer.is_empty());
        assert!(layer.undo());
        assert_eq!(layer.len(), 2);
        assert_eq!(layer.items[1], rect_at(1));
    }

    #[test]
    fn flags_follow_undo_and_redo_history() {
        let mut layer = AnnotationLayer::new();
        assert!(!layer.can_undo());
        assert!(!layer.can_redo());

        layer.add(rect_at(0));
        assert!(layer.can_undo());
        assert!(!layer.can_redo());

        assert!(layer.undo());
        assert!(!layer.can_undo());
        assert!(layer.can_redo());

        assert!(layer.redo());
        assert!(layer.can_undo());
        assert!(!layer.can_redo());
    }

    #[test]
    fn redo_reapplies_undone_changes_in_order() {
        let mut layer = AnnotationLayer::new();
        layer.add(rect_at(0));
        layer.add(rect_at(1));
        layer.add(rect_at(2));

        assert!(layer.undo());
        assert!(layer.undo());
        assert_eq!(layer.len(), 1);

        assert!(layer.redo());
        assert_eq!(layer.len(), 2);
        assert_eq!(layer.items[1], rect_at(1));

        assert!(layer.redo());
        assert_eq!(layer.len(), 3);

        assert!(!layer.redo()); // nothing left to redo
        assert_eq!(layer.len(), 3);
    }

    #[test]
    fn adding_after_undo_discards_redo_history() {
        let mut layer = AnnotationLayer::new();
        layer.add(rect_at(0));
        layer.add(rect_at(1));
        assert!(layer.undo());
        assert!(layer.can_redo());

        layer.add(rect_at(2));
        assert!(!layer.can_redo());
        assert!(!layer.redo());
        assert_eq!(layer.len(), 2);
        assert_eq!(layer.items[1], rect_at(2));
    }

    #[test]
    fn clear_can_be_undone_and_redone() {
        let mut layer = AnnotationLayer::new();
        layer.add(rect_at(0));
        layer.clear();
        assert!(layer.is_empty());
        assert!(layer.undo());
        assert_eq!(layer.len(), 1);
        assert!(layer.redo());
        assert!(layer.is_empty());
    }

    // --- flatten ------------------------------------------------------

    #[test]
    fn flatten_bakes_rect_outline_only() {
        let base = RgbaImage::from_fn(10, 10, |_, _| BLACK);
        let items = vec![Annotation::Rect(RectAnn {
            x: 2,
            y: 2,
            width: 5,
            height: 4,
            color: Rgba([255, 0, 0, 255]),
            stroke_width: 1,
        })];
        let out = flatten(&base, &items);
        let red = Rgba([255, 0, 0, 255]);
        // Corners of the outline are red.
        assert_eq!(out.get_pixel(2, 2), &red);
        assert_eq!(out.get_pixel(6, 2), &red);
        assert_eq!(out.get_pixel(2, 5), &red);
        assert_eq!(out.get_pixel(6, 5), &red);
        // Interior and outside stay black.
        assert_eq!(out.get_pixel(4, 3), &BLACK);
        assert_eq!(out.get_pixel(0, 0), &BLACK);
    }

    #[test]
    fn flatten_bakes_arrow_pixels() {
        let base = RgbaImage::from_fn(20, 10, |_, _| BLACK);
        let items = vec![Annotation::Arrow(ArrowAnn {
            x1: 2,
            y1: 5,
            x2: 17,
            y2: 5,
            color: Rgba([0, 255, 0, 255]),
            width: 1,
        })];
        let out = flatten(&base, &items);
        let green = Rgba([0, 255, 0, 255]);
        assert_eq!(out.get_pixel(2, 5), &green); // start of shaft
        assert_eq!(out.get_pixel(10, 5), &green); // middle of shaft
        assert_eq!(out.get_pixel(17, 5), &green); // tip
        assert_eq!(out.get_pixel(5, 0), &BLACK); // untouched
    }

    #[test]
    fn flatten_bakes_text_pixels() {
        let base = RgbaImage::from_fn(20, 8, |_, _| BLACK);
        let items = vec![Annotation::Text(TextAnn {
            x: 0,
            y: 0,
            text: String::from("I"),
            color: Rgba([255, 255, 0, 255]),
            font_size: 1,
        })];
        let out = flatten(&base, &items);
        let yellow = Rgba([255, 255, 0, 255]);
        // 'I' top row is 0b111: three lit pixels at y = 0.
        assert_eq!(out.get_pixel(0, 0), &yellow);
        assert_eq!(out.get_pixel(1, 0), &yellow);
        assert_eq!(out.get_pixel(2, 0), &yellow);
        assert_eq!(out.get_pixel(3, 0), &BLACK);
    }

    #[test]
    fn flatten_paints_in_list_order_so_later_pixelate_blurs_earlier_rect() {
        // A red rect first, then a pixelate over it: the pixelate is drawn
        // last, so it turns the red border into the averaged grey.
        let base = RgbaImage::from_fn(4, 4, |x, _| if x < 2 { BLACK } else { WHITE });
        let items = vec![
            Annotation::Rect(RectAnn {
                x: 0,
                y: 0,
                width: 4,
                height: 4,
                color: Rgba([255, 0, 0, 255]),
                stroke_width: 1,
            }),
            Annotation::Pixelate(PixelateAnn {
                x: 0,
                y: 0,
                width: 4,
                height: 4,
                block_size: 4,
            }),
        ];
        let out = flatten(&base, &items);
        // If the pixelate were applied first (old behaviour), the red rect
        // would have been drawn after it and the border would stay pure red.
        // In list order the pixelate runs last and averages the whole 4x4:
        // 12 red border pixels + 2 black + 2 white interior pixels.
        assert_eq!(out.get_pixel(0, 0), &Rgba([223, 31, 31, 255]));
        assert_eq!(out.get_pixel(3, 3), &Rgba([223, 31, 31, 255]));
    }

    #[test]
    fn flatten_bakes_pixelate_last_draws_on_top() {
        // Pixelate a half-black, half-white 4x4, then draw a red rect
        // over it; the rect wins on the border.
        let base = RgbaImage::from_fn(4, 4, |x, _| if x < 2 { BLACK } else { WHITE });
        let items = vec![
            Annotation::Pixelate(PixelateAnn {
                x: 0,
                y: 0,
                width: 4,
                height: 4,
                block_size: 4,
            }),
            Annotation::Rect(RectAnn {
                x: 0,
                y: 0,
                width: 4,
                height: 4,
                color: Rgba([255, 0, 0, 255]),
                stroke_width: 1,
            }),
        ];
        let out = flatten(&base, &items);
        assert_eq!(out.get_pixel(1, 1), &Rgba([127, 127, 127, 255])); // averaged interior
        assert_eq!(out.get_pixel(0, 0), &Rgba([255, 0, 0, 255])); // red border on top
    }

    #[test]
    fn flatten_does_not_mutate_base() {
        let base = RgbaImage::from_fn(4, 4, |_, _| BLACK);
        let items = vec![Annotation::Pixelate(PixelateAnn {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
            block_size: 2,
        })];
        let _ = flatten(&base, &items);
        assert_eq!(base.get_pixel(0, 0), &BLACK);
    }
}