#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! SnapRS binary entry point.
//!
//! Resident app: lives in the Windows system tray with a 1x1
//! transparent, click-through root window. `Ctrl+Shift+S` (or a left
//! click on the tray icon) opens the fullscreen capture overlay;
//! `Ctrl+P` opens a floating pin window showing the current screenshot;
//! the tray menu offers Capture, Pin and Quit.
//!
//! The root window repaints only when a hotkey, tray click or menu
//! click wakes it, so idle CPU is near zero.

use std::sync::{mpsc, Arc, Mutex};

use eframe::{App, CreationContext, NativeOptions};
use egui::{Context, ViewportBuilder, ViewportCommand, ViewportId};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use snaprs::{capture, pin, ui};

/// App version, read from `Cargo.toml`. Bump `version` there on every
/// release so the tray, tooltip and release tags stay in sync.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a hotkey, tray click or menu click asked the hub to do.
enum HubCommand {
    Capture,
    Pin,
    Quit,
}

/// The resident hub: tiny invisible root window, tray icon, global hotkeys.
struct HubApp {
    ctx: Context,
    rx: mpsc::Receiver<HubCommand>,
    _hotkeys: GlobalHotKeyManager,
    _tray: TrayIcon,
    /// Live capture overlay state, if open.
    capture: Option<Arc<Mutex<ui::CaptureApp>>>,
    /// Live pin window state, if open.
    pin: Option<Arc<Mutex<pin::PinApp>>>,
}

impl HubApp {
    /// Create tray icon and global hotkeys.
    ///
    /// Must run on the thread that owns the winit event loop (main),
    /// as Windows requires for global hotkeys. The eframe app creator
    /// runs there.
    fn new(cc: &CreationContext<'_>) -> Result<Self, String> {
        let ctx = cc.egui_ctx.clone();
        let (tx, rx) = mpsc::channel();

        // Global hotkeys: Ctrl+Shift+S captures, Ctrl+P pins.
        let hotkeys = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let capture_hk = HotKey::new(
            Some(Modifiers::CONTROL | Modifiers::SHIFT),
            Code::KeyS,
        );
        let pin_hk = HotKey::new(Some(Modifiers::CONTROL), Code::KeyP);
        hotkeys.register(capture_hk).map_err(|e| e.to_string())?;
        hotkeys.register(pin_hk).map_err(|e| e.to_string())?;
        let capture_id = capture_hk.id();
        let pin_id = pin_hk.id();

        // Tray icon with menu.
        let capture_item =
            MenuItem::with_id("capture", "Capture (Ctrl+Shift+S)", true, None);
        let pin_item = MenuItem::with_id("pin", "Pin (Ctrl+P)", true, None);
        let quit_item = MenuItem::with_id("quit", "Quit", true, None);
        let version_item =
            MenuItem::with_id("version", format!("SnapRS v{VERSION}"), false, None);
        let menu = Menu::with_items(&[&capture_item, &pin_item, &quit_item, &version_item])
            .map_err(|e| e.to_string())?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            // Left click must capture, not open the menu: tray-icon shows
            // the menu on left click by default on Windows.
            .with_menu_on_left_click(false)
            .with_icon(tray_icon().map_err(|e| e.to_string())?)
            .with_tooltip(format!("SnapRS v{VERSION}"))
            .build()
            .map_err(|e| e.to_string())?;

        // Platform events arrive on their own threads; forward them to
        // the app queue and wake the render loop with a repaint
        // request.
        {
            let (tx, wake) = (tx.clone(), ctx.clone());
            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                if event.state != HotKeyState::Pressed {
                    return;
                }
                let cmd = if event.id == capture_id {
                    HubCommand::Capture
                } else if event.id == pin_id {
                    HubCommand::Pin
                } else {
                    return;
                };
                let _ = tx.send(cmd);
                wake.request_repaint();
            }));
        }
        {
            let (tx, wake) = (tx.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(Arc::new(
                move |event: MenuEvent| {
                    let cmd = match event.id.0.as_str() {
                        "capture" => HubCommand::Capture,
                        "pin" => HubCommand::Pin,
                        _ => HubCommand::Quit,
                    };
                    let _ = tx.send(cmd);
                    wake.request_repaint();
                },
            )));
        }
        {
            let (tx, wake) = (tx.clone(), ctx.clone());
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if matches!(
                    &event,
                    TrayIconEvent::Click {
                        button: tray_icon::MouseButton::Left,
                        button_state: tray_icon::MouseButtonState::Down,
                        ..
                    }
                ) {
                    let _ = tx.send(HubCommand::Capture);
                    wake.request_repaint();
                }
            }));
        }

        Ok(HubApp {
            ctx,
            rx,
            _hotkeys: hotkeys,
            _tray: tray,
            capture: None,
            pin: None,
        })
    }

    /// Drain the command queue. Runs on every wake, from `ui` or (when
    /// the root is not visible) from `logic`.
    fn poll_commands(&mut self, ctx: &Context) {
        let mut opened = false;
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                HubCommand::Capture => {
                    self.open_capture(ctx);
                    opened = true;
                }
                HubCommand::Pin => {
                    self.open_pin(ctx);
                    opened = true;
                }
                HubCommand::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
        if opened {
            // The child viewport is only announced to eframe by a full
            // pass; ask for one more root pass so its window gets made.
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    /// Start the fullscreen capture overlay for a fresh snapshot.
    fn open_capture(&mut self, ctx: &Context) {
        if let Some(snapshot) = grab_snapshot() {
            self.capture = Some(Arc::new(Mutex::new(ui::CaptureApp::new(ctx, snapshot))));
        }
    }

    /// Start the floating pin window for a fresh snapshot, sized 1:1 to
    /// the image.
    fn open_pin(&mut self, ctx: &Context) {
        if let Some(snapshot) = grab_snapshot() {
            self.pin = Some(Arc::new(Mutex::new(pin::PinApp::new(ctx, &snapshot))));
        }
    }

    /// Register the live child viewports on every root pass (egui drops
    /// children that were not shown this pass), and drop state whose
    /// window asked to close.
    fn sync_viewports(&mut self, ctx: &Context) {
        if self.capture.as_ref().is_some_and(|s| s.lock().unwrap().done()) {
            self.capture = None;
        }
        if let Some(state) = self.capture.clone() {
            ctx.show_viewport_deferred(
                ViewportId(egui::Id::unique("snaprs-capture")),
                ViewportBuilder::default()
                    .with_title("SnapRS")
                    .with_decorations(false)
                    .with_fullscreen(true)
                    .with_always_on_top(),
                move |ui, _class| {
                    state.lock().unwrap().draw(ui);
                },
            );
        }

        if self.pin.as_ref().is_some_and(|s| s.lock().unwrap().done()) {
            self.pin = None;
        }
        if let Some(state) = self.pin.clone() {
            let size = state.lock().unwrap().size();
            ctx.show_viewport_deferred(
                ViewportId(egui::Id::unique("snaprs-pin")),
                ViewportBuilder::default()
                    .with_title("SnapRS: Pinned")
                    .with_decorations(false)
                    .with_always_on_top()
                    .with_inner_size(size),
                move |ui, _class| {
                    state.lock().unwrap().draw(ui);
                },
            );
        }
    }
}

/// Take a fresh screenshot of the primary monitor, or log and return
/// `None` on failure.
fn grab_snapshot() -> Option<image::RgbaImage> {
    match capture::grab_primary_monitor() {
        Ok(img) => Some(img),
        Err(e) => {
            eprintln!("SnapRS: capture failed: {e}");
            None
        }
    }
}

/// Simple 16x16 camera glyph for the system tray.
fn tray_icon() -> Result<Icon, tray_icon::BadIcon> {
    const S: u32 = 16;
    let mut rgba = vec![0u8; (S * S * 4) as usize];
    let set = |rgba: &mut [u8], x: u32, y: u32, c: [u8; 4]| {
        let i = ((y * S + x) as usize) * 4;
        rgba[i..i + 4].copy_from_slice(&c);
    };
    for y in 0..S {
        for x in 0..S {
            set(&mut rgba, x, y, [24, 24, 28, 255]); // dark background
        }
    }
    for y in 5..11 {
        for x in 3..13 {
            set(&mut rgba, x, y, [235, 235, 240, 255]); // camera body
        }
    }
    for x in 6..10 {
        set(&mut rgba, x, 4, [235, 235, 240, 255]); // viewfinder notch
    }
    for y in 7..9 {
        for x in 7..9 {
            set(&mut rgba, x, y, [90, 110, 150, 255]); // lens
        }
    }
    Icon::from_rgba(rgba, S, S)
}

impl App for HubApp {
    /// Runs instead of `ui` when the root window is not visible
    /// (minimized or occluded): keeps the command queue drained.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll_commands(ctx);
    }

    /// Runs on every root pass. The root window is a 1x1 transparent,
    /// click-through window; this pass keeps the child viewports alive.
    fn ui(&mut self, _ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = self.ctx.clone();
        self.poll_commands(&ctx);
        self.sync_viewports(&ctx);
    }
}

fn main() -> Result<(), String> {
    let native = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("SnapRS")
            .with_inner_size(egui::vec2(1.0, 1.0))
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_mouse_passthrough(true)
            .with_active(false)
            .with_resizable(false),
        ..Default::default()
    };
    eframe::run_native(
        "SnapRS",
        native,
        Box::new(|cc: &CreationContext<'_>| {
            Ok(Box::new(HubApp::new(cc)?) as Box<dyn App>)
        }),
    )
    .map_err(|e| e.to_string())
}