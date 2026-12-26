//! Fullscreen overlay for capture selection and annotation.
//!
//! Shows the frozen screenshot 1:1 across the whole desktop in a
//! borderless, always-on-top window. Drag to select a region; the area
//! outside the selection is dimmed. Once a region is selected, a compact
//! floating toolbar appears: pick a tool (rect, arrow, text, pixelate), a
//! color, then draw on the crop; the drag is previewed live. `Ctrl+Z`
//! undoes the last annotation and `Ctrl+Y` redoes it. `Enter` (or the
//! Copy button) copies the annotated crop to the clipboard, the Save
//! button writes a PNG. `Esc` cancels.
//!
//! The overlay runs as its own short-lived process (`SnapRS.exe
//! --capture`) started by the resident hub (see `main.rs`).

use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, Event, FontId, Key, Pos2, Rect, Stroke, StrokeKind, TextureHandle,
};
use image::{Rgba, RgbaImage};
use rfd::FileDialog;

use crate::export::{self, Format};
use crate::{annotate, capture, clipboard, config};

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
    /// Save format, JPEG quality, and quick-save folder from Settings.
    format: Format,
    quality: u8,
    quick_dir: String,
    /// Short message shown at the bottom, with its expiry time.
    toast: Option<(String, Instant)>,
    /// When set, the overlay closes at this instant (after a toast).
    close_at: Option<Instant>,
    /// Set when the overlay should close after this frame.
    done: bool,
}

impl CaptureApp {
    pub fn new(ctx: &egui::Context, snapshot: RgbaImage) -> Self {
        let settings = config::Settings::load();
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
            format: settings.format,
            quality: settings.quality,
            quick_dir: settings.quick_dir,
            toast: None,
            close_at: None,
            done: false,
        }
    }

    /// True once the overlay has closed and should be dropped.
    pub fn done(&self) -> bool {
        self.done
    }

    /// Ask the overlay to close after the current frame.
    fn finish(&mut self, ctx: &egui::Context) {
        self.done = true;
        ctx.request_repaint();
    }

    /// Show a short toast; when `close` is true, close after it fades.
    fn show_toast(&mut self, text: &str, seconds: f32, close: bool) {
        let until = Instant::now() + Duration::from_secs_f32(seconds);
        self.toast = Some((text.to_string(), until));
        if close {
            self.close_at = Some(until);
        }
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
    fn do_copy(&self) -> bool {
        let img = self.current_image();
        if img.as_raw().is_empty() {
            return false;
        }
        clipboard::copy_image(&img).is_ok()
    }

    /// Copy the crop and confirm with a short toast, then close.
    fn copy_now(&mut self) {
        if self.do_copy() {
            self.show_toast("Copied to clipboard", 0.7, true);
        } else {
            self.show_toast("Copy failed - try Save", 1.5, false);
        }
    }

    /// Save the current (annotated) crop via a file dialog in the chosen
    /// format. `None` when the dialog was cancelled.
    fn do_save_dialog(&self) -> Option<bool> {
        let img = self.current_image();
        if img.as_raw().is_empty() {
            return None;
        }
        let ext = self.format.extension();
        let name = format!("snaprs.{ext}");
        let path = FileDialog::new()
            .set_title("SnapRS: Save")
            .add_filter(self.format.label(), &[ext])
            .set_file_name(&name)
            .save_file();
        let mut path = path?;
        // Make sure the extension matches the encoder.
        if path.extension().map(|e| e != ext).unwrap_or(true) {
            path.set_extension(ext);
        }
        Some(export::write_image(&path, &img, self.format, self.quality))
    }

    /// Save the crop and confirm with a short toast.
    fn save_now(&mut self) {
        match self.do_save_dialog() {
            None => {}
            Some(true) => {
                self.show_toast(&format!("Saved as {}", self.format.label()), 0.7, true);
            }
            Some(false) => self.show_toast("Save failed", 1.5, false),
        }
    }

    /// Save the crop to the quick-save folder without a dialog, using a
    /// time-stamped name.
    fn quick_save_now(&mut self) {
        let img = self.current_image();
        if img.as_raw().is_empty() {
            return;
        }
        let dir = {
            let settings = config::Settings {
                quick_dir: self.quick_dir.clone(),
                ..config::Settings::load()
            };
            settings.quick_save_dir()
        };
        if std::fs::create_dir_all(&dir).is_err() {
            self.show_toast("Quick save: could not create the folder", 1.5, false);
            return;
        }
        let path = export::quick_save_path(&dir, export::local_time_parts(), self.format);
        if export::write_image(&path, &img, self.format, self.quality) {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.show_toast(&format!("Saved {name}"), 0.9, true);
        } else {
            self.show_toast("Quick save failed", 1.5, false);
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
        let est_h = 108.0;
        let mut pos = Pos2::new(sel.min.x, sel.max.y + 8.0);
        if pos.y + est_h > screen.max.y {
            pos = Pos2::new(sel.min.x, (sel.min.y - est_h).max(4.0));
        }
        pos.x = pos.x.min(screen.max.x - 460.0).max(4.0);

        let window = egui::Window::new("tools")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .current_pos(pos)
            .min_size(egui::vec2(450.0, 96.0));
        let resp = window.show(ui.ctx(), |ui| {
            // Row 1: tools + color
            ui.horizontal(|ui| {
                for (t, label, tip) in [
                    (Tool::Select, "Select", "Drag to select a new area"),
                    (Tool::Rect, "Rect", "Drag on the selected area to draw a rectangle"),
                    (Tool::Arrow, "Arrow", "Drag on the selected area to draw an arrow"),
                    (Tool::Text, "Text", "Click on the selected area to place the text"),
                    (Tool::Pixelate, "Pixelate", "Drag on the selected area to blur it"),
                ] {
                    if ui
                        .selectable_label(self.tool == t, label)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        self.tool = t;
                    }
                }
                ui.separator();
                ui.color_edit_button_srgba(&mut self.color)
                    .on_hover_text("Annotation color");
            });

            // Row 2: per-tool settings and selection size
            ui.horizontal(|ui| {
                match self.tool {
                    Tool::Pixelate => {
                        ui.label("Block size");
                        ui.add(
                            egui::Slider::new(&mut self.block_size, 2.0..=32.0).suffix(" px"),
                        );
                    }
                    Tool::Text => {
                        ui.label("Text");
                        ui.add(egui::TextEdit::singleline(&mut self.text_draft).desired_width(120.0));
                        ui.add(egui::Slider::new(&mut self.font_size, 1.0..=12.0).suffix("x"));
                    }
                    Tool::Select => {
                        ui.label("Drag on the image to select a new area");
                    }
                    Tool::Rect | Tool::Arrow => {
                        ui.label("Drag on the selected area to draw");
                    }
                }
                if let Some((_, _, w, h)) = self.crop_px {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("{w} x {h} px"));
                    });
                }
            });

            // Row 3: actions
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.layer.can_undo(), egui::Button::new("Undo (Ctrl+Z)"))
                    .clicked()
                {
                    self.layer.undo();
                    self.revision += 1;
                }
                if ui
                    .add_enabled(self.layer.can_redo(), egui::Button::new("Redo (Ctrl+Y)"))
                    .clicked()
                {
                    self.layer.redo();
                    self.revision += 1;
                }
                if ui
                    .add_enabled(!self.layer.is_empty(), egui::Button::new("Clear"))
                    .clicked()
                {
                    self.layer.clear();
                    self.revision += 1;
                }
                ui.separator();
                if ui.button("Copy (Enter)").clicked() {
                    self.copy_now();
                }
                if ui.button(format!("Save {}", self.format.label())).clicked() {
                    self.save_now();
                }
                if ui
                    .button("Quick Save")
                    .on_hover_text("Save to the quick-save folder without a dialog")
                    .clicked()
                {
                    self.quick_save_now();
                }
                if ui.button("Cancel (Esc)").clicked() {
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

    /// Build the annotation the active tool would create for a finished
    /// drag from `start` to `end`, in crop pixels. `None` when the drag
    /// produces nothing (Select tool, or no crop yet).
    fn ann_from_drag(&self, start: Pos2, end: Pos2) -> Option<annotate::Annotation> {
        let color = self.ann_color();
        match self.tool {
            Tool::Rect | Tool::Pixelate => {
                let (ax, ay) = self.crop_point(start)?;
                let (bx, by) = self.crop_point(end)?;
                let x = ax.min(bx);
                let y = ay.min(by);
                let w = (bx.max(ax) - x).max(1);
                let h = (by.max(ay) - y).max(1);
                match self.tool {
                    Tool::Rect => Some(annotate::Annotation::Rect(annotate::RectAnn {
                        x,
                        y,
                        width: w,
                        height: h,
                        color,
                        stroke_width: 2,
                    })),
                    Tool::Pixelate => Some(annotate::Annotation::Pixelate(
                        annotate::PixelateAnn {
                            x,
                            y,
                            width: w,
                            height: h,
                            block_size: self.block_size.max(1.0) as u32,
                        },
                    )),
                    _ => None,
                }
            }
            Tool::Arrow => {
                let (ax, ay) = self.crop_point(start)?;
                let (bx, by) = self.crop_point(end)?;
                Some(annotate::Annotation::Arrow(annotate::ArrowAnn {
                    x1: ax,
                    y1: ay,
                    x2: bx,
                    y2: by,
                    color,
                    width: 3,
                }))
            }
            Tool::Text => {
                let (px, py) = self.crop_point(end)?;
                Some(annotate::Annotation::Text(annotate::TextAnn {
                    x: px,
                    y: py,
                    text: self.text_draft.clone(),
                    color,
                    font_size: self.font_size.max(1.0) as u32,
                }))
            }
            Tool::Select => None,
        }
    }

    /// Commit a finished drag for the active tool (crop pixels).
    fn commit_drag(&mut self, start: Pos2, end: Pos2) {
        if let Some(ann) = self.ann_from_drag(start, end) {
            self.layer.add(ann);
            self.revision += 1;
        }
    }

    /// Draw one frame of the capture overlay.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let screen = ctx
            .input(|i| i.viewport().inner_rect)
            .unwrap_or_else(|| ui.max_rect());
        let painter = ctx.layer_painter(egui::LayerId::background());
        let now = Instant::now();

        // Finish a pending close once its toast has expired.
        if self.close_at.is_some_and(|at| now >= at) {
            self.finish(&ctx);
            return;
        }
        // Drop an expired informational toast.
        if let Some((_, until)) = &self.toast {
            if now >= *until {
                self.toast = None;
            }
        }

        // The window manager asked to close (Alt+F4, system close).
        if ctx.input(|i| i.viewport().close_requested()) {
            self.finish(&ctx);
            return;
        }

        // 1. The frozen screenshot, 1:1 with the monitor.
        let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
        painter.image(self.texture.id(), screen, uv, Color32::WHITE);

        // 2. This frame's input (ignored while a closing toast shows).
        let closing = self.close_at.is_some();
        let (press_pos, released, moved, cancel, copy, undo, redo) = ctx.input(|i| {
            if closing {
                return (None, false, None, false, false, false, false);
            }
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
            let redo = i.modifiers.ctrl && i.key_pressed(Key::Y);
            (press_pos, released, moved, cancel, copy, undo, redo)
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
                                // A new area starts with a clean annotation layer.
                                self.layer = annotate::AnnotationLayer::new();
                                self.preview_tex = None;
                                self.preview_rev = 0;
                                self.revision += 1;
                            }
                        }
                    }
                } else {
                    self.commit_drag(start, end);
                }
            }
        }

        // 4. Undo (Ctrl+Z) and redo (Ctrl+Y) on the annotation layer.
        if undo && self.layer.undo() {
            self.revision += 1;
        }
        if redo && self.layer.redo() {
            self.revision += 1;
        }

        // 5. Annotated preview over the crop region.
        //    While a tool drag is in progress the pending annotation is
        //    drawn on top as a live preview; the flattened texture is only
        //    rebuilt when the annotation state changes (revision bump).
        let preview_ann = match (self.tool, self.drag_start, self.drag_end) {
            (Tool::Select, _, _) => None,
            (tool, Some(start), Some(end)) => match tool {
                Tool::Text => self.ann_from_drag(start, start),
                _ => self.ann_from_drag(start, end),
            },
            _ => None,
        };
        let dirty = self.preview_rev != self.revision || preview_ann.is_some();
        if self.layer.is_empty() && preview_ann.is_none() {
            self.preview_tex = None;
            self.preview_rev = 0;
        } else if dirty {
            if let Some(crop) = &self.crop_image {
                let mut items = self.layer.items.clone();
                if let Some(ann) = preview_ann {
                    items.push(ann);
                }
                let flat = annotate::flatten(crop, &items);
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

        // 7. First-step hint before anything is selected.
        if self.selection.is_none() && !closing {
            let rect = Rect::from_center_size(
                Pos2::new(screen.center().x, screen.min.y + 96.0),
                egui::vec2(430.0, 78.0),
            );
            painter.rect_filled(
                rect,
                14.0,
                Color32::from_rgba_unmultiplied(12, 16, 26, 220),
            );
            painter.text(
                Pos2::new(rect.center().x, rect.center().y - 12.0),
                Align2::CENTER_CENTER,
                "Drag to select an area",
                FontId::proportional(20.0),
                Color32::WHITE,
            );
            painter.text(
                Pos2::new(rect.center().x, rect.center().y + 16.0),
                Align2::CENTER_CENTER,
                "Esc to cancel",
                FontId::proportional(13.0),
                Color32::from_gray(190),
            );
        }

        // 8. The floating toolbar (only once a crop exists).
        if self.crop_px.is_some() {
            self.draw_toolbar(ui);
        }

        // 9. Toast message near the bottom.
        if let Some((text, until)) = &self.toast {
            let remain = until.saturating_duration_since(now);
            if remain > Duration::ZERO {
                let rect = Rect::from_center_size(
                    Pos2::new(screen.center().x, screen.max.y - 80.0),
                    egui::vec2(320.0, 46.0),
                );
                painter.rect_filled(
                    rect,
                    12.0,
                    Color32::from_rgba_unmultiplied(12, 16, 26, 225),
                );
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(16.0),
                    Color32::WHITE,
                );
                ctx.request_repaint_after(remain);
            }
        }

        // 10. Actions.
        if cancel {
            self.finish(&ctx);
            return;
        }
        if copy && self.crop_px.is_some() {
            self.copy_now();
        }
    }
}

impl eframe::App for CaptureApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        if self.done {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Load `img` as an egui texture.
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
