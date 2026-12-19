#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! SnapRS binary entry point.
//!
//! Two kinds of process share the same executable:
//!
//! - **Hub** (no arguments): a tiny resident process with no graphics
//!   context. It owns the system tray icon and the global hotkeys and
//!   runs a plain Win32 message loop, so idle memory stays very low.
//! - **UI child** (`--capture`, `--pin`, `--help`): a short-lived
//!   eframe/egui process that shows one window. The hub starts it on
//!   demand and it exits when the window closes.
//!
//! `Ctrl+Shift+S` (or a left click on the tray icon) opens the capture
//! overlay; `Ctrl+P` opens a pin window; the tray menu offers Capture,
//! Pin, How to use and Quit.

use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::{mpsc, Arc};

use eframe::NativeOptions;
use egui::ViewportBuilder;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostThreadMessageW, TranslateMessage, MSG, WM_APP,
};

use snaprs::{capture, help, pin, ui};

/// App version, read from `Cargo.toml`.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Logo embedded in the binary for the tray icon and window icons.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// Thread message used to wake the hub loop when a command arrives.
const WM_HUB: u32 = WM_APP + 1;

/// What a hotkey, tray click or menu click asked the hub to do.
enum HubCommand {
    Capture,
    Pin,
    Help,
    Quit,
}

/// Handle used by event callbacks (on other threads) to queue a command
/// and wake the hub message loop.
#[derive(Clone)]
struct Waker {
    tx: mpsc::Sender<HubCommand>,
    tid: u32,
}

impl Waker {
    fn send(&self, cmd: HubCommand) {
        if self.tx.send(cmd).is_ok() {
            unsafe { PostThreadMessageW(self.tid, WM_HUB, 0, 0) };
        }
    }
}

fn main() -> Result<(), String> {
    match std::env::args().nth(1).as_deref() {
        Some("--capture") => run_capture(),
        Some("--pin") => run_pin(),
        Some("--help") => run_help(),
        _ => run_hub(),
    }
}

// --- hub process -------------------------------------------------------

fn run_hub() -> Result<(), String> {
    // Single instance: the second launch exits quietly.
    let mut name: Vec<u16> = "Local\\SnapRS_Hub".encode_utf16().collect();
    name.push(0);
    unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Ok(());
    }

    let (tx, rx) = mpsc::channel::<HubCommand>();
    let waker = Waker {
        tx,
        tid: unsafe { GetCurrentThreadId() },
    };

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
    {
        let waker = waker.clone();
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
            waker.send(cmd);
        }));
    }

    // Tray icon and menu.
    let capture_item =
        MenuItem::with_id("capture", "Capture (Ctrl+Shift+S)", true, None);
    let pin_item = MenuItem::with_id("pin", "Pin screen (Ctrl+P)", true, None);
    let help_item = MenuItem::with_id("help", "How to use", true, None);
    let quit_item = MenuItem::with_id("quit", "Quit", true, None);
    let version_item =
        MenuItem::with_id("version", format!("SnapRS v{VERSION}"), false, None);
    let separator = PredefinedMenuItem::separator();
    let menu = Menu::with_items(&[
        &capture_item,
        &pin_item,
        &help_item,
        &separator,
        &version_item,
        &quit_item,
    ])
    .map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        // Left click must capture, not open the menu.
        .with_menu_on_left_click(false)
        .with_icon(load_tray_icon()?)
        .with_tooltip(format!(
            "SnapRS v{VERSION} - Ctrl+Shift+S: capture, Ctrl+P: pin"
        ))
        .build()
        .map_err(|e| e.to_string())?;

    {
        let waker = waker.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let cmd = match event.id.0.as_str() {
                "capture" => HubCommand::Capture,
                "pin" => HubCommand::Pin,
                "help" => HubCommand::Help,
                _ => HubCommand::Quit,
            };
            waker.send(cmd);
        })));
    }
    {
        let waker = waker.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if matches!(
                &event,
                TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Down,
                    ..
                }
            ) {
                waker.send(HubCommand::Capture);
            }
        }));
    }

    // First launch: open the short guide once.
    if first_run() {
        waker.send(HubCommand::Help);
    }

    // Plain Win32 message loop: pumps the tray icon window and our
    // wake-up messages. No window, no OpenGL, no egui in this process.
    let mut capture_child: Option<Child> = None;
    let mut other_children: Vec<Child> = Vec::new();
    let mut running = true;
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while running {
        let ret = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        if msg.message != WM_HUB {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            continue;
        }
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                HubCommand::Capture => spawn_capture(&mut capture_child),
                HubCommand::Pin => spawn_ui("--pin", &mut other_children),
                HubCommand::Help => spawn_ui("--help", &mut other_children),
                HubCommand::Quit => {
                    running = false;
                    break;
                }
            }
        }
    }

    // Quit cleanly: close the UI children, then remove the tray icon.
    if let Some(child) = capture_child.as_mut() {
        stop_child(child);
    }
    for child in other_children.iter_mut() {
        stop_child(child);
    }
    let _ = tray.set_visible(false);
    drop(tray);
    drop(hotkeys);
    Ok(())
}

/// Start a UI child process for `arg` (`--pin` or `--help`) and track it.
fn spawn_ui(arg: &str, children: &mut Vec<Child>) {
    children.retain_mut(|child| child.try_wait().ok().flatten().is_none());
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(child) = Command::new(exe).arg(arg).spawn() {
            children.push(child);
        }
    }
}

/// Start the capture overlay unless one is already open.
fn spawn_capture(slot: &mut Option<Child>) {
    if let Some(child) = slot {
        if child.try_wait().ok().flatten().is_none() {
            return;
        }
        *slot = None;
    }
    if let Ok(exe) = std::env::current_exe() {
        *slot = Command::new(exe).arg("--capture").spawn().ok();
    }
}

/// Close a UI child process and wait until it is gone.
fn stop_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// True on the first launch only; creates the marker file.
fn first_run() -> bool {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("SnapRS");
    let marker = dir.join("welcomed");
    if marker.exists() {
        return false;
    }
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&marker, VERSION);
    true
}

/// Decode the embedded logo into a 32x32 tray icon.
fn load_tray_icon() -> Result<Icon, String> {
    let img = image::load_from_memory(ICON_PNG)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let small = image::imageops::resize(&img, 32, 32, image::imageops::FilterType::Lanczos3);
    Icon::from_rgba(small.into_raw(), 32, 32).map_err(|e| e.to_string())
}

/// The logo as a window icon for the UI processes.
fn window_icon() -> Option<Arc<egui::IconData>> {
    eframe::icon_data::from_png_bytes(ICON_PNG)
        .ok()
        .map(Arc::new)
}

// --- UI child processes ------------------------------------------------

/// Capture the screen, then show the fullscreen annotate overlay.
fn run_capture() -> Result<(), String> {
    let Some(snapshot) = grab_snapshot() else {
        return Ok(());
    };
    let mut viewport = ViewportBuilder::default()
        .with_title("SnapRS")
        .with_decorations(false)
        .with_fullscreen(true)
        .with_always_on_top()
        .with_taskbar(false);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native = NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "SnapRS",
        native,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(ui::CaptureApp::new(&cc.egui_ctx, snapshot)) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| e.to_string())
}

/// Capture the screen, then show it as a floating always-on-top pin.
fn run_pin() -> Result<(), String> {
    let Some(snapshot) = grab_snapshot() else {
        return Ok(());
    };
    let mut viewport = ViewportBuilder::default()
        .with_title("SnapRS: Pinned")
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native = NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "SnapRS: Pinned",
        native,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(pin::PinApp::new(&cc.egui_ctx, &snapshot)) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| e.to_string())
}

/// Show the short "How to use" guide window.
fn run_help() -> Result<(), String> {
    let mut viewport = ViewportBuilder::default()
        .with_title("SnapRS - How to use")
        .with_inner_size(egui::vec2(500.0, 480.0))
        .with_min_inner_size(egui::vec2(460.0, 440.0))
        .with_resizable(false);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native = NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "SnapRS - How to use",
        native,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(help::HelpApp::new()) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| e.to_string())
}

/// Take a fresh screenshot of the primary monitor. On failure show a
/// dialog so the user knows what happened.
fn grab_snapshot() -> Option<image::RgbaImage> {
    match capture::grab_primary_monitor() {
        Ok(img) => Some(img),
        Err(e) => {
            rfd::MessageDialog::new()
                .set_title("SnapRS")
                .set_description(format!("Could not capture the screen:\n{e}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
            None
        }
    }
}
