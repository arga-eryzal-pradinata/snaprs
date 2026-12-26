//! "How to use" window: a short guide and the hotkey list.
//!
//! Opened once on first launch and from the tray menu (How to use).

use std::process::Command;

use egui::{Color32, Key, RichText, ViewportCommand};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// State of the help window.
#[derive(Default)]
pub struct HelpApp {
    done: bool,
}

impl HelpApp {
    pub fn new() -> Self {
        Self::default()
    }
}

impl eframe::App for HelpApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(Key::Escape) || i.viewport().close_requested()) {
            self.done = true;
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                ui.heading(format!("SnapRS v{VERSION}"));
                ui.label(
                    RichText::new("Screen capture, annotated in seconds.")
                        .color(Color32::from_gray(170)),
                );
            });
            ui.add_space(12.0);

            ui.label(RichText::new("Capture a region").strong().size(15.0));
            ui.add_space(2.0);
            for line in [
                "1. Press Ctrl+Shift+S, or left-click the SnapRS tray icon.",
                "2. Drag to select an area of the screen.",
                "3. Use the toolbar to add a rectangle, arrow, text, or pixelate.",
                "4. Press Enter to copy, or click Save / Quick Save.",
            ] {
                ui.label(line);
            }

            ui.add_space(10.0);
            ui.label(RichText::new("Pin a screenshot").strong().size(15.0));
            ui.add_space(2.0);
            ui.label("Press Ctrl+P to pin the screen on top of other windows.");
            ui.label("Drag the pinned image to move it. Press Esc to close it.");

            ui.add_space(10.0);
            ui.label(RichText::new("Capture delay").strong().size(15.0));
            ui.add_space(2.0);
            ui.label("Set a delay in Settings to give menus time to appear.");
            ui.label("A countdown shows; press Esc to cancel it.");

            ui.add_space(10.0);
            ui.label(RichText::new("Saving").strong().size(15.0));
            ui.add_space(2.0);
            ui.label("Save opens a dialog; Quick Save writes straight to a folder.");
            ui.label("Pick PNG or JPEG, and the Quick Save folder, in Settings.");

            ui.add_space(10.0);
            ui.label(RichText::new("Hotkeys").strong().size(15.0));
            ui.add_space(2.0);
            egui::Grid::new("hotkeys")
                .num_columns(2)
                .spacing([18.0, 4.0])
                .show(ui, |ui| {
                    for (key, what) in [
                        ("Ctrl+Shift+S", "Capture and annotate the screen"),
                        ("Ctrl+P", "Pin a screenshot on top"),
                        ("Enter", "Copy the selected area"),
                        ("Ctrl+Z", "Undo the last annotation"),
                        ("Ctrl+Y", "Redo the last undone annotation"),
                        ("Esc", "Cancel or close a window"),
                    ] {
                        ui.label(RichText::new(key).monospace());
                        ui.label(what);
                        ui.end_row();
                    }
                });

            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "SnapRS stays in the system tray. Right-click the tray icon for \
                     Capture, Pin, How to use, Settings, and Quit.",
                )
                .small()
                .color(Color32::from_gray(160)),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Hotkeys are shown by default; change them in Settings.")
                    .small()
                    .color(Color32::from_gray(160)),
            );

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Capture now").clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = Command::new(exe).arg("--capture").spawn();
                    }
                    self.done = true;
                }
                if ui.button("Close").clicked() {
                    self.done = true;
                }
            });
        });

        if self.done {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
