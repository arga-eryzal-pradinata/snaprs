//! Countdown window shown before a delayed capture.
//!
//! Runs as a short-lived process (`SnapRS.exe --countdown N`). It shows
//! a small frameless always-on-top badge counting down N seconds before
//! the hub freezes the screen. `Esc` cancels: the window closes, and the
//! hub sees it exited before the delay elapsed and skips the capture.
//!
//! The badge stays open until the hub closes it (after the delay), so
//! the hub stays in control of the timing; the window itself never
//! triggers the capture.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Key, Rect, ViewportCommand};

/// State of the countdown badge.
pub struct CountdownApp {
    /// When the countdown started.
    started: Instant,
    /// Total delay, in seconds.
    seconds: u32,
    /// Set when the window should close after this frame.
    done: bool,
}

impl CountdownApp {
    pub fn new(seconds: u32) -> Self {
        CountdownApp {
            started: Instant::now(),
            seconds,
            done: false,
        }
    }

    /// Seconds still to wait (0 once the countdown is over).
    fn remaining(&self) -> u32 {
        let elapsed = self.started.elapsed().as_secs_f32();
        (self.seconds as f32 - elapsed).ceil().max(0.0) as u32
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        let screen = ui.max_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());

        let cancel = ctx.input(|i| {
            i.key_pressed(Key::Escape) || i.viewport().close_requested()
        });
        if cancel {
            self.done = true;
        }

        let rect = Rect::from_min_size(screen.min, screen.size());
        painter.rect_filled(
            rect,
            12.0,
            Color32::from_rgba_unmultiplied(12, 16, 26, 235),
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            self.remaining().to_string(),
            FontId::proportional(22.0),
            Color32::WHITE,
        );

        // Repaint soon enough for the next second to show.
        ctx.request_repaint_after(Duration::from_millis(80));
    }
}

impl eframe::App for CountdownApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        if self.done {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
