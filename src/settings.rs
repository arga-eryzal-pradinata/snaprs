//! Settings window: hotkeys, capture delay, save options, and auto-start.
//!
//! Runs as its own short-lived process (`SnapRS.exe --settings`). It
//! edits a working copy of [`Settings`], validates it, writes the config
//! and applies the auto-start registry value on Save. The hub picks the
//! new hotkeys up through a brief reload timer it starts when this
//! window closes.

use egui::{Color32, Key, RichText, ViewportCommand};
use rfd::FileDialog;

use crate::export::Format;
use crate::{autostart, config};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// State of the settings window.
pub struct SettingsApp {
    /// The working copy being edited.
    capture: String,
    pin: String,
    autostart: bool,
    /// Capture delay in seconds (0 = capture at once).
    delay_secs: u32,
    /// Save format for Save / Quick save.
    format: Format,
    /// JPEG quality (1-100).
    quality: u8,
    /// Quick-save folder (empty = Pictures).
    quick_dir: String,
    /// Error text shown under the fields, or `None`.
    error: Option<String>,
    done: bool,
}

impl SettingsApp {
    pub fn new() -> Self {
        let s = config::Settings::load();
        SettingsApp {
            capture: config::hotkey_label(&s.capture),
            pin: config::hotkey_label(&s.pin),
            autostart: autostart::is_enabled(),
            delay_secs: s.delay_secs,
            format: s.format,
            quality: s.quality,
            quick_dir: s.quick_dir,
            error: None,
            done: false,
        }
    }

    /// Validate and persist the edits; close on success.
    fn save(&mut self) {
        let Some(capture) = config::parse_hotkey(&self.capture) else {
            self.error = Some(format!("\"{}\" is not a valid hotkey.", self.capture));
            return;
        };
        let Some(pin) = config::parse_hotkey(&self.pin) else {
            self.error = Some(format!("\"{}\" is not a valid hotkey.", self.pin));
            return;
        };
        let settings = config::Settings {
            capture,
            pin,
            autostart: self.autostart,
            delay_secs: self.delay_secs.min(config::MAX_DELAY_SECS),
            format: self.format,
            quality: self.quality.clamp(1, 100),
            quick_dir: self.quick_dir.trim().to_string(),
        };
        if !settings.is_valid() {
            self.error = Some("The capture and pin hotkeys must be different.".to_string());
            return;
        }
        if let Err(e) = settings.save() {
            self.error = Some(format!("Could not save settings: {e}"));
            return;
        }
        if let Err(e) = autostart::set_enabled(settings.autostart) {
            self.error = Some(format!("Could not update auto-start: {e}"));
            return;
        }
        self.done = true;
    }
}

impl Default for SettingsApp {
    fn default() -> Self {
        Self::new()
    }
}

impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(Key::Escape) || i.viewport().close_requested()) {
            self.done = true;
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                ui.heading(format!("SnapRS v{VERSION} - Settings"));
            });
            ui.add_space(14.0);

            ui.label(RichText::new("Hotkeys").strong().size(15.0));
            ui.label(
                RichText::new("Write modifiers first, e.g. Ctrl+Shift+S or Alt+F2.")
                    .small()
                    .color(Color32::from_gray(160)),
            );
            ui.add_space(6.0);
            egui::Grid::new("hotkeys_edit")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Capture");
                    ui.add(egui::TextEdit::singleline(&mut self.capture).desired_width(180.0));
                    ui.end_row();
                    ui.label("Pin");
                    ui.add(egui::TextEdit::singleline(&mut self.pin).desired_width(180.0));
                    ui.end_row();
                });

            ui.add_space(14.0);
            ui.label(RichText::new("Capture").strong().size(15.0));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Delay before capture");
                ui.add(
                    egui::Slider::new(&mut self.delay_secs, 0..=config::MAX_DELAY_SECS)
                        .suffix(" s"),
                );
            });
            ui.label(
                RichText::new("A countdown gives menus and tooltips time to appear.")
                    .small()
                    .color(Color32::from_gray(160)),
            );

            ui.add_space(14.0);
            ui.label(RichText::new("Startup").strong().size(15.0));
            ui.add_space(4.0);
            ui.checkbox(&mut self.autostart, "Start SnapRS when I log in");

            ui.add_space(14.0);
            ui.label(RichText::new("Save").strong().size(15.0));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Format");
                ui.selectable_value(&mut self.format, Format::Png, "PNG");
                ui.selectable_value(&mut self.format, Format::Jpeg, "JPEG");
            });
            if self.format == Format::Jpeg {
                ui.horizontal(|ui| {
                    ui.label("JPEG quality");
                    ui.add(egui::Slider::new(&mut self.quality, 1..=100));
                });
            }
            ui.horizontal(|ui| {
                ui.label("Quick save folder");
                ui.add(
                    egui::TextEdit::singleline(&mut self.quick_dir)
                        .desired_width(200.0)
                        .hint_text("Pictures"),
                );
                if ui.button("Browse...").clicked() {
                    if let Some(dir) = FileDialog::new().pick_folder() {
                        self.quick_dir = dir.display().to_string();
                    }
                }
            });
            ui.label(
                RichText::new("Leave empty to use your Pictures folder.")
                    .small()
                    .color(Color32::from_gray(160)),
            );

            ui.add_space(14.0);
            if let Some(err) = &self.error {
                ui.colored_label(Color32::from_rgb(230, 120, 120), err);
                ui.add_space(6.0);
            }

            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    self.save();
                }
                if ui.button("Cancel").clicked() {
                    self.done = true;
                }
            });
        });

        if self.done {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
