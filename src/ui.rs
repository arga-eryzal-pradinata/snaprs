//! Fullscreen overlay for capture selection and annotation.
//!
//! Shows the frozen screenshot 1:1 across the whole monitor in a
//! borderless, fullscreen, always-on-top window. Drag to select a
//! region; the area outside the selection is dimmed. Once a region is
//! selected, a compact floating toolbar appears: pick a tool (rect,
//! arrow, text, pixelate), a color, then draw on the crop. `Ctrl+Z`
//! undoes the last annotation. `Enter` (or the Copy button) copies the
//! annotated crop to the clipboard, the Save button writes a PNG.
//! `Esc` cancels.
//!
//! The overlay runs as a deferred child viewport of the resident hub
//! (see `main.rs`); `CaptureApp::draw` is called for every frame of
//! that viewport.

use egui::{Color32, Event, Key, Pos2, Rect, Stroke, StrokeKind, TextureHandle};
use image::{
    codecs::png::PngEncoder, ExtendedColorType, ImageEncoder, Rgba, RgbaImage,
};
use rfd::FileDialog;

use crate::{annotate, capture, clipboard};

/// The tool the next drag on the crop will draw.
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    Rect,
    Arrow,
    Text,
    Pixelate,
}

/// The capture overlay state, created per capture session.
pub struct CaptureApp {
    snapshot: RgbaImage,
    texture: TextureHandle,
    /// DPI scale: physical pixels per egui point.
    scale: f32,
    /// Where the current drag started, in points.
    drag_start: Option<Pos2>,
    /// Last pointer position while dragging, in points.
    drag_end: Option<Pos2>,
    /// Current selection rectangle, in points.
    selection: Option<Rect>,
    // --- annotation state (active once a crop exists) ---
    tool: Tool,
    layer: annotate::AnnotationLayer,
    color: Color32,
    /// Pixelate block edge and text font scale (slider values).
    block_size: f32,
    font_size: f32,
    /// Text placed by the Text tool.
    text_draft: String,
    /// Pixel rectangle of the crop in the snapshot.
    crop_px: Option<(i32, i32, u32, u32)>,
    /// The raw cropped image (annotation source).
    crop_image: Option<RgbaImage>,
    /// Texture of the flattened (annotated) crop, drawn over the crop.
    preview_tex: Option<TextureHandle>,
    /// Bump on every annotation change to rebuild the preview texture.
    revision: u64,
    /// The revision the current preview texture was built from.
    preview_rev: u64,
    /// Screen-space rect of the toolbar (from the previous frame), so
    /// clicks on it do not start a drawing drag.
    toolbar_rect: Option<Rect>,
    /// Set when the overlay should close after this frame.
    done: bool,
}

impl CaptureApp {
    pub fn new(ctx: &egui::Context, snapshot: RgbaImage) -> Self {
        CaptureApp {
            scale: ctx.pixels_per_point(),
            texture: make_texture(ctx, "snaprs-snapshot", &snapshot),
            snapshot,
            drag_start: None,
            drag_end: None,
            selection: None,
            tool: Tool::Select,
            layer: annotate::AnnotationLayer::new(),
            color: Color32::WHITE,
            block_size: 8.0,
            font_size: 3.0,
            text_draft: String::from("Text"),
            crop_px: None,
            crop_image: None,
            preview_tex: None,
            revision: 0,
            preview_rev: 0,
            toolbar_rect: None,
            done: false,
        }
    }

    /// True once the overlay has closed and should be dropped.
    pub fn done(&self) -> bool {
        self.done
    }

    /// Ask the hub to close this overlay after the current frame.
    fn finish(&mut self, ctx: &egui::Context) {
        self.done = true;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    /// Convert a point-space rectangle to physical image pixels.
    fn pixel_rect(&self, rect: Rect) -> (i32, i32, u32, u32) {
        let x0 = (rect.min.x * self.scale).round() as i32;
        let y0 = (rect.min.y * self.scale).round() as i32;
        let x1 = (rect.max.x * self.scale).round() as i32;
        let y1 = (rect.max.y * self.scale).round() as i32;
        let w = x1.saturating_sub(x0).max(0) as u32;
        let h = y1.saturating_sub(y0).max(0) as u32;
        (x0, y0, w, h)
    }

    /// A screen point, in pixels relative to the crop top-left, clamped
    /// to the crop bounds.
    fn crop_point(&self, pos: Pos2) -> Option<(i32, i32)> {
        let (cx, cy, cw, ch) = self.crop_px?;
        let sel = self.selection?;
        let px = ((pos.x - sel.min.x) * self.scale).round() as i32;
        let py = ((pos.y - sel.min.y) * self.scale).round() as i32;
        let px = (px + cx).clamp(cx, cx + cw as i32 - 1);
        let py = (py + cy).clamp(cy, cy + ch as i32 - 1);
        let px = px - cx;
        let py = py - cy;
        Some((px, py))
    }

    /// The flattened crop, or the raw crop when there are no
    /// annotations.
    fn current_image(&self) -> RgbaImage {
        match &self.crop_image {
            Some(crop) if !self.layer.is_empty() => annotate::flatten(crop, &self.layer.items),
            _ => self.crop_image.clone().unwrap_or_default(),
        }
    }

    /// Copy the current (annotated) crop to the clipboard.
    fn do_copy(&self) {
        let img = self.current_image();
        if !img.as_raw().is_empty() {
            let _ = clipboard::copy_image(&img);
        }
    }

    /// Save the current (annotated) crop as PNG via a file dialog.
    fn do_save_png(&self) {
        let img = self.current_image();
        if img.as_raw().is_empty() {
            return;
        }
        let path = FileDialog::new()
            .set_title("SnapRS: Save PNG")
            .add_filter("PNG image", &["png"])
            .set_file_name("snaprs.png")
            .save_file();
        let Some(mut path) = path else { return };
        // Make sure the extension is .png so the encoder is unambiguous.
        if path.extension().map(|e| e != "png").unwrap_or(true) {
            path.set_extension("png");
        }
        if let Ok(file) = std::fs::File::create(&path) {
            let _ = PngEncoder::new(file).write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                ExtendedColorType::Rgba8,
            );
        }
    }

    /// Show the floating toolbar and remember its screen rect.
    fn draw_toolbar(&mut self, ui: &mut egui::Ui) {
        let Some(sel) = self.selection else {
            self.toolbar_rect = None;
            return;
        };
        let screen = ui.max_rect();
        // Below the selection, clamped to the screen; above if no room.
        let est_h = 78.0;
        let mut pos = Pos2::new(sel.min.x, sel.max.y + 6.0);
        if pos.y + est_h > screen.max.y {
            pos = Pos2::new(sel.min.x, (sel.min.y - est_h).max(2.0));
        }
        pos.x = pos.x.min(screen.max.x - 340.0).max(2.0);

        let window = egui::Window::new("tools")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .current_pos(pos)
            .min_size(egui::vec2(330.0, 70.0));
        let resp = window.show(ui.ctx(), |ui| {
            // Row 1: tools + color
            ui.horizontal(|ui| {
                for (t, label) in [
                    (Tool::Select, "Select"),
                    (Tool::Rect, "Rect"),
                    (Tool::Arrow, "Arrow"),
                    (Tool::Text, "Text"),
                    (Tool::Pixelate, "Pixelate"),
                ] {
                    if ui
                        .add_sized(
                            egui::vec2(56.0, 22.0),
                            egui::Button::new(label).small(),
                        )
                        .clicked()
                    {
                        self.tool = t;
                    }
                }
                ui.separator();
                ui.color_edit_button_srgba(&mut self.color);
            });

            // Row 2: per-tool settings
            ui.horizontal(|ui| {
                match self.tool {
                    Tool::Pixelate => {
                        ui.label("block");
                        ui.add(
                            egui::Slider::new(&mut self.block_size, 2.0..=32.0).suffix(" px"),
                        );
                    }
                    Tool::Text => {
                        ui.label("text");
                        ui.text_edit_singleline(&mut self.text_draft);
                        ui.add(egui::Slider::new(&mut self.font_size, 1.0..=12.0).suffix("x"));
                    }
                    _ => {
                        ui.label(match self.tool {
                            Tool::Rect | Tool::Arrow => "Drag on the crop to draw",
                            _ => "Drag on the crop to select a new region",
                        });
                    }
                }
            });

            // Row 3: actions
            ui.horizontal(|ui| {
                if ui.button("Undo (Ctrl+Z)").clicked() {
                    self.layer.undo();
                    self.revision += 1;
                }
                if ui.button("Clear").clicked() {
                    self.layer.clear();
                    self.revision += 1;
                }
                ui.separator();
                if ui.button("Copy").clicked() {
                    self.do_copy();
                    self.finish(ui.ctx());
                }
                if ui.button("Save PNG").clicked() {
                    self.do_save_png();
                    self.finish(ui.ctx());
                }
            });
        });
        self.toolbar_rect = resp.as_ref().map(|r| r.response.rect);
    }

    /// The annotation color as image RGBA.
    fn ann_color(&self) -> annotate::Color {
        Rgba([self.color.r(), self.color.g(), self.color.b(), self.color.a()])
    }

    /// Commit a finished drag for the active tool (crop pixels).
    fn commit_drag(&mut self, start: Pos2, end: Pos2) {
        let color = self.ann_color();
        match self.tool {
            Tool::Rect | Tool::Pixelate => {
                if let (Some((ax, ay)), Some((bx, by))) =
                    (self.crop_point(start), self.crop_point(end))
                {
                    let x = ax.min(bx);
                    let y = ay.min(by);
                    let w = (bx.max(ax) - x).max(1);
                    let h = (by.max(ay) - y).max(1);
                    match self.tool {
                        Tool::Rect => {
                            self.layer.add(annotate::Annotation::Rect(annotate::RectAnn {
                                x,
                                y,
                                width: w,
                                height: h,
                                color,
                                stroke_width: 2,
                            }));
                        }
                        Tool::Pixelate => {
                            self.layer.add(annotate::Annotation::Pixelate(
                                annotate::PixelateAnn {
                                    x,
                                    y,
                                    width: w,
                                    height: h,
                                    block_size: self.block_size.max(1.0) as u32,
                                },
                            ));
                        }
                        _ => {}
                    }
                    self.revision += 1;
                }
            }
            Tool::Arrow => {
                if let (Some((ax, ay)), Some((bx, by))) =
                    (self.crop_point(start), self.crop_point(end))
                {
                    self.layer.add(annotate::Annotation::Arrow(annotate::ArrowAnn {
                        x1: ax,
                        y1: ay,
                        x2: bx,
                        y2: by,
                        color,
                        width: 3,
                    }));
                    self.revision += 1;
                }
            }
            Tool::Text => {
                if let Some((px, py)) = self.crop_point(end) {
                    self.layer.add(annotate::Annotation::Text(annotate::TextAnn {
                        x: px,
                        y: py,
                        text: self.text_draft.clone(),
                        color,
                        font_size: self.font_size.max(1.0) as u32,
                    }));
                    self.revision += 1;
                }
            }
            Tool::Select => {}
        }
    }

    /// Draw one frame of the capture overlay.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let screen = ctx
            .input(|i| i.viewport().inner_rect)
            .unwrap_or_else(|| ui.max_rect());
        let painter = ctx.layer_painter(egui::LayerId::background());

        // The window manager asked to close (Alt+F4, system close).
        if ctx.input(|i| i.viewport().close_requested()) {
            self.finish(&ctx);
        }

        // 1. The frozen screenshot, 1:1 with the monitor.
        let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
        painter.image(self.texture.id(), screen, uv, Color32::WHITE);

        // 2. This frame's input.
        let (press_pos, released, moved, cancel, copy, undo) = ctx.input(|i| {
            let press_pos = i.events.iter().find_map(|e| match e {
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => Some(*pos),
                _ => None,
            });
            let released = i.events.iter().any(|e| {
                matches!(e, Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                })
            });
            let moved = i
                .events
                .iter()
                .find_map(|e| match e {
                    Event::PointerMoved(pos) => Some(*pos),
                    _ => None,
                });
            let cancel = i.key_pressed(Key::Escape);
            let copy = i.key_pressed(Key::Enter);
            let undo = i.modifiers.ctrl && i.key_pressed(Key::Z);
            (press_pos, released, moved, cancel, copy, undo)
        });

        // 3. Pointer handling. Presses on the toolbar do not draw.
        let press_on_toolbar = press_pos
            .and_then(|p| self.toolbar_rect.filter(|r| r.contains(p)))
            .is_some();
        if let Some(pos) = press_pos.filter(|_| !press_on_toolbar) {
            self.drag_start = Some(pos);
            self.drag_end = Some(pos);
            if self.tool == Tool::Select {
                self.selection = Some(Rect::from_pos(pos));
            }
        }
        if let (Some(start), Some(pos)) = (self.drag_start, moved) {
            self.drag_end = Some(pos);
            if self.tool == Tool::Select {
                self.selection = Some(Rect::from_min_max(
                    Pos2::new(start.x.min(pos.x), start.y.min(pos.y)),
                    Pos2::new(start.x.max(pos.x), start.y.max(pos.y)),
                ));
            }
        }
        if released {
            if let (Some(start), Some(end)) = (self.drag_start.take(), self.drag_end) {
                if self.tool == Tool::Select {
                    // Confirm the crop from the final selection.
                    if let Some(sel) = self.selection {
                        let (x, y, w, h) = self.pixel_rect(sel);
                        if w > 0 && h > 0 {
                            if let Some(crop) =
                                capture::crop_region(&self.snapshot, x, y, w, h)
                            {
                                self.crop_px = Some((x, y, w, h));
                                self.crop_image = Some(crop);
                                self.revision += 1;
                            }
                        }
                    }
                } else {
                    self.commit_drag(start, end);
                }
            }
        }

        // 4. Undo (Ctrl+Z) on the annotation layer.
        if undo && self.layer.undo() {
            self.revision += 1;
        }

        // 5. Annotated preview over the crop region.
        //    The flattened texture is rebuilt only when the annotation
        //    state changes (revision bump on add/undo/clear).
        if self.layer.is_empty() {
            self.preview_tex = None;
            self.preview_rev = 0;
        } else if self.preview_rev != self.revision {
            if let Some(crop) = &self.crop_image {
                let flat = annotate::flatten(crop, &self.layer.items);
                let tex = make_texture(
                    &ctx,
                    &format!("snaprs-ann-{}", self.revision),
                    &flat,
                );
                self.preview_tex = Some(tex);
                self.preview_rev = self.revision;
            }
        }
        if let (Some(tex), Some((px, py, pw, ph))) = (self.preview_tex.as_ref(), self.crop_px) {
            let rect = Rect::from_min_max(
                Pos2::new(px as f32 / self.scale, py as f32 / self.scale),
                Pos2::new(
                    (px + pw as i32) as f32 / self.scale,
                    (py + ph as i32) as f32 / self.scale,
                ),
            );
            painter.image(tex.id(), rect, uv, Color32::WHITE);
        }

        // 6. Dim everything outside the selection, draw the outline.
        if let Some(sel) = self.selection {
            let dim = Color32::from_rgba_unmultiplied(0, 0, 0, 128);
            painter.rect_filled(
                Rect::from_min_max(screen.min, Pos2::new(sel.max.x, sel.min.y)),
                0.0,
                dim,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(sel.min.x, sel.max.y), screen.max),
                0.0,
                dim,
            );
            painter.rect_filled(
                Rect::from_min_max(screen.min, Pos2::new(sel.min.x, sel.max.y)),
                0.0,
                dim,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(sel.max.x, sel.min.y), screen.max),
                0.0,
                dim,
            );
            painter.rect_stroke(sel, 0.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Middle);
        }

        // 7. The floating toolbar (only once a crop exists).
        if self.crop_px.is_some() {
            self.draw_toolbar(ui);
        }

        // 8. Actions.
        if cancel {
            self.finish(&ctx);
            return;
        }
        if copy {
            self.do_copy();
            self.finish(&ctx);
        }
    }
}

/// Load `img` as an egui texture (shared with the pin window).
pub(crate) fn make_texture(ctx: &egui::Context, name: &str, img: &RgbaImage) -> TextureHandle {
    let (w, h) = (img.width(), img.height());
    let mut pixels = Vec::with_capacity((w as usize) * (h as usize));
    for p in img.pixels() {
        pixels.push(Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]));
    }
    let data = egui::ImageData::Color(std::sync::Arc::new(
        egui::ColorImage::new([w as usize, h as usize], pixels),
    ));
    ctx.load_texture(name, data, egui::TextureOptions::default())
}