//! Pin window: a frameless, always-on-top floating window that displays
//! a pinned screenshot.
//!
//! Runs as its own short-lived process (`SnapRS.exe --pin`). Drag
//! anywhere to move the window; `Esc` closes it. A short hint is shown
//! for the first few seconds so the controls are easy to find.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, Event, FontId, Key, Pos2, Rect, TextureHandle, ViewportCommand};
use image::RgbaImage;

use crate::ui::make_texture;

/// State of one pin window.
pub struct PinApp {
    texture: TextureHandle,
    /// Window size in points, 1:1 with the image.
    size: egui::Vec2,
    /// Set when the pin should close after this frame.
    done: bool,
    /// True until the first frame has resized the window to the image.
    first_frame: bool,
    /// The hint is visible until this instant.
    hint_until: Option<Instant>,
}

impl PinApp {
    pub fn new(ctx: &egui::Context, snapshot: &RgbaImage) -> Self {
        let scale = ctx.pixels_per_point().max(1.0);
        PinApp {
            texture: make_texture(ctx, "snaprs-pin", snapshot),
            size: egui::vec2(
                snapshot.width() as f32 / scale,
                snapshot.height() as f32 / scale,
            ),
            done: false,
            first_frame: true,
            hint_until: None,
        }
    }

    /// Draw one frame of the pin window.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        let screen = ui.max_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
        painter.image(self.texture.id(), screen, uv, Color32::WHITE);

        if self.first_frame {
            self.first_frame = false;
            // Size the window 1:1 with the image and line it up with
            // the top-left corner of the screen so nothing is cut off.
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(0.0, 0.0)));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(self.size));
            self.hint_until = Some(Instant::now() + Duration::from_secs(3));
        }

        // A press starts a window drag; Esc or a system close request
        // closes the pin.
        let (press, close) = ctx.input(|i| {
            let press = i.events.iter().any(|e| {
                matches!(e, Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                })
            });
            let close = i.key_pressed(Key::Escape) || i.viewport().close_requested();
            (press, close)
        });

        if press {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if close {
            self.done = true;
        }

        // Short-lived hint, fades out over the last 0.6 seconds.
        if let Some(until) = self.hint_until {
            let now = Instant::now();
            if now >= until {
                self.hint_until = None;
            } else {
                let remain = until - now;
                let alpha = (remain.as_secs_f32() / 0.6).clamp(0.0, 1.0);
                if screen.width() > 260.0 && screen.height() > 80.0 {
                    let rect = Rect::from_center_size(
                        Pos2::new(screen.center().x, screen.max.y - 26.0),
                        egui::vec2(250.0, 32.0),
                    );
                    painter.rect_filled(
                        rect,
                        8.0,
                        Color32::from_rgba_unmultiplied(12, 16, 26, (215.0 * alpha) as u8),
                    );
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "Drag to move  -  Esc to close",
                        FontId::proportional(13.0),
                        Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * alpha) as u8),
                    );
                }
                ctx.request_repaint_after(remain.min(Duration::from_millis(100)));
            }
        }
    }
}

impl eframe::App for PinApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        if self.done {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
