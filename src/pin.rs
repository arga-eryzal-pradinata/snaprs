//! Pin window: a frameless, always-on-top floating window that displays
//! a pinned screenshot.
//!
//! Runs as a deferred child viewport of the resident hub (see
//! `main.rs`). Drag anywhere to move the window; `Esc` closes it.

use egui::{Color32, Event, Key, Pos2, Rect, TextureHandle, ViewportCommand};
use image::RgbaImage;

use crate::ui::make_texture;

/// State of one pin window.
pub struct PinApp {
    texture: TextureHandle,
    /// Window size in points, 1:1 with the image.
    size: egui::Vec2,
    /// Set when the pin should close after this frame.
    done: bool,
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
        }
    }

    /// Window size in points.
    pub fn size(&self) -> egui::Vec2 {
        self.size
    }

    /// True once the pin has closed and should be dropped.
    pub fn done(&self) -> bool {
        self.done
    }

    /// Draw one frame of the pin window.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        // The window was sized to the image, so 1:1 fill is exact.
        let screen = ui.max_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
        painter.image(self.texture.id(), screen, uv, Color32::WHITE);

        // A press starts a window drag (works because the press is in
        // this same frame); Esc or a system close request closes the pin.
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
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}
