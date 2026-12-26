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
//! Pin, How to use, Settings, and Quit. Hotkeys are configurable.

use std::process::{Child, Command};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use eframe::NativeOptions;
use egui::ViewportBuilder;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{GetLastError, POINT, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetCursorPos, GetMessageW, KillTimer, PostThreadMessageW, SetTimer,
    TranslateMessage, MSG, WM_APP, WM_TIMER,
};

use snaprs::{capture, config, countdown, help, pin, settings, ui};

/// App version, read from `Cargo.toml`.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Logo embedded in the binary for the tray icon and window icons.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// Thread message used to wake the hub loop when a command arrives.
const WM_HUB: u32 = WM_APP + 1;

/// Win32 timer id used to reload hotkeys once a settings window closes.
/// `SetTimer` with a null window replaces any previous timer for the same
/// id on this thread, so re-arming it keeps its id.
const RELOAD_TIMER: usize = 1;

/// Win32 timer id polled while a delayed capture counts down.
const CAPTURE_TIMER: usize = 2;

/// Start (or re-arm) a thread timer. `SetTimer` returns the id it actually
/// used, which can differ from `id` when the caller has no window; callers
/// must compare `WM_TIMER`'s `wParam` against the returned value.
fn arm_timer(id: usize, ms: u32) -> usize {
    unsafe { SetTimer(std::ptr::null_mut(), id, ms, None) }
}

/// Stop a thread timer. Best effort.
fn disarm_timer(id: usize) {
    unsafe {
        KillTimer(std::ptr::null_mut(), id);
    }
}

/// What a hotkey, tray click or menu click asked the hub to do.
enum HubCommand {
    Capture,
    Pin,
    Help,
    Settings,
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
        Some("--settings") => run_settings(),
        Some("--countdown") => {
            let secs = std::env::args()
                .nth(2)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            run_countdown(secs)
        }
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

    // Global hotkeys from the user's settings (Ctrl+Shift+S and Ctrl+P by
    // default). The handler compares against the current ids in `active`,
    // so replacing the hotkeys at runtime needs only a pointer swap.
    let hotkeys = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
    let (mut loaded, mut load_warning) = load_settings();
    let mut active = register_hotkeys(&hotkeys, &loaded)?;
    let active_handler: Arc<std::sync::Mutex<ActiveHotkeys>> =
        Arc::new(std::sync::Mutex::new(active.clone()));
    {
        let waker = waker.clone();
        let active_handler = active_handler.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state != HotKeyState::Pressed {
                return;
            }
            let a = active_handler.lock().ok();
            let cmd = match a.as_deref() {
                Some(a) if event.id == a.capture_id => Some(HubCommand::Capture),
                Some(a) if event.id == a.pin_id => Some(HubCommand::Pin),
                _ => None,
            };
            if let Some(cmd) = cmd {
                waker.send(cmd);
            }
        }));
    }

    // Tray icon and menu.
    let capture_item = MenuItem::with_id("capture", "", true, None);
    let pin_item = MenuItem::with_id("pin", "", true, None);
    let help_item = MenuItem::with_id("help", "How to use", true, None);
    let settings_item = MenuItem::with_id("settings", "Settings...", true, None);
    let quit_item = MenuItem::with_id("quit", "Quit", true, None);
    let version_item =
        MenuItem::with_id("version", format!("SnapRS v{VERSION}"), false, None);
    let separator = PredefinedMenuItem::separator();
    let menu = Menu::with_items(&[
        &capture_item,
        &pin_item,
        &help_item,
        &settings_item,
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
        .with_tooltip(desired_tooltip(&loaded, load_warning.as_deref()))
        .build()
        .map_err(|e| e.to_string())?;
    refresh_menu_labels(&capture_item, &pin_item, &loaded);

    {
        let waker = waker.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let cmd = match event.id.0.as_str() {
                "capture" => HubCommand::Capture,
                "pin" => HubCommand::Pin,
                "help" => HubCommand::Help,
                "settings" => HubCommand::Settings,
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
    // Settings windows, tracked so the hub can reload hotkeys when they close.
    let mut settings_children: Vec<Child> = Vec::new();
    let mut other_children: Vec<Child> = Vec::new();
    // Pending delayed capture: the countdown badge child and the instant
    // the delay started. `None` when no capture is waiting.
    let mut pending_capture: Option<(Child, Instant)> = None;
    // Timer ids returned by SetTimer (see `arm_timer`); 0 = not armed.
    let mut capture_timer_id: usize = 0;
    let mut reload_timer_id: usize = 0;
    let mut running = true;
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while running {
        let ret = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        if msg.message != WM_HUB {
            let is_reload_tick =
                msg.message == WM_TIMER && reload_timer_id != 0 && msg.wParam == reload_timer_id;
            let is_capture_tick =
                msg.message == WM_TIMER && capture_timer_id != 0 && msg.wParam == capture_timer_id;
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if is_capture_tick {
                if let Some((child, started)) = pending_capture.as_mut() {
                    // Esc in the countdown closed it early; do not capture.
                    if child.try_wait().ok().flatten().is_some() {
                        pending_capture = None;
                        disarm_timer(capture_timer_id);
                        capture_timer_id = 0;
                    } else if started.elapsed() >= Duration::from_secs(loaded.delay_secs as u64) {
                        stop_child(child);
                        pending_capture = None;
                        disarm_timer(capture_timer_id);
                        capture_timer_id = 0;
                        spawn_capture(&mut capture_child);
                    } else {
                        // Still counting down: check again shortly.
                        capture_timer_id = arm_timer(CAPTURE_TIMER, 120);
                    }
                } else {
                    disarm_timer(capture_timer_id);
                    capture_timer_id = 0;
                }
            }
            if is_reload_tick {
                disarm_timer(reload_timer_id);
                reload_timer_id = 0;
                let (next, warning) = load_settings();
                load_warning = warning;
                let re_registered = match register_hotkeys(&hotkeys, &next) {
                    Ok(new_active) => {
                        unregister_old(&hotkeys, &active);
                        active = new_active;
                        if let Ok(mut handler) = active_handler.lock() {
                            *handler = active.clone();
                        }
                        refresh_menu_labels(&capture_item, &pin_item, &next);
                        loaded = next;
                        true
                    }
                    Err(e) => {
                        eprintln!("SnapRS: could not apply new hotkeys: {e}");
                        false
                    }
                };
                if re_registered {
                    let _ = tray.set_tooltip(Some(desired_tooltip(&loaded, load_warning.as_deref())));
                }
            }
            continue;
        }
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                HubCommand::Capture => {
                    // A capture already waiting: ignore the extra press.
                    if pending_capture.is_none() {
                        let delay_secs = loaded.delay_secs;
                        if delay_secs == 0 {
                            spawn_capture(&mut capture_child);
                        } else if let Some(badge) = spawn_countdown(delay_secs) {
                            pending_capture = Some((badge, Instant::now()));
                            capture_timer_id = arm_timer(CAPTURE_TIMER, 120);
                        } else {
                            // No badge to show: capture immediately.
                            spawn_capture(&mut capture_child);
                        }
                    }
                }
                HubCommand::Pin => spawn_ui("--pin", &mut other_children),
                HubCommand::Help => spawn_ui("--help", &mut other_children),
                HubCommand::Settings => {
                    // One settings window at a time; a second click focuses
                    // nothing but is harmless.
                    settings_children.retain_mut(|c| c.try_wait().ok().flatten().is_none());
                    if settings_children.is_empty() {
                        spawn_ui("--settings", &mut settings_children);
                        // Check back shortly: hotkeys apply once it closes.
                        reload_timer_id = arm_timer(RELOAD_TIMER, 1500);
                    }
                }
                HubCommand::Quit => {
                    running = false;
                    break;
                }
            }
        }
    }

    // Quit cleanly: close the UI children, then remove the tray icon.
    if capture_timer_id != 0 {
        disarm_timer(capture_timer_id);
    }
    if reload_timer_id != 0 {
        disarm_timer(reload_timer_id);
    }
    if let Some((child, _)) = pending_capture.as_mut() {
        stop_child(child);
    }
    if let Some(child) = capture_child.as_mut() {
        stop_child(child);
    }
    for child in settings_children.iter_mut() {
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

/// The ids the hotkey event handler currently maps to an action.
#[derive(Clone)]
struct ActiveHotkeys {
    capture_id: u32,
    pin_id: u32,
    /// Registered hotkeys, kept so they can be unregistered on reload.
    capture: HotKey,
    pin: HotKey,
}

/// Register `capture` and `pin` on `manager` and return them.
fn register_hotkeys(
    manager: &GlobalHotKeyManager,
    settings: &config::Settings,
) -> Result<ActiveHotkeys, String> {
    manager.register(settings.capture).map_err(|e| e.to_string())?;
    if let Err(e) = manager.register(settings.pin) {
        let _ = manager.unregister(settings.capture);
        return Err(e.to_string());
    }
    Ok(ActiveHotkeys {
        capture_id: settings.capture.id(),
        pin_id: settings.pin.id(),
        capture: settings.capture,
        pin: settings.pin,
    })
}

/// Unregister a previous set of hotkeys (best effort).
fn unregister_old(manager: &GlobalHotKeyManager, old: &ActiveHotkeys) {
    let _ = manager.unregister(old.capture);
    let _ = manager.unregister(old.pin);
}

/// Load settings, falling back to defaults with a warning on parse errors.
fn load_settings() -> (config::Settings, Option<String>) {
    let settings = config::Settings::load();
    let warning = if settings.is_valid() {
        None
    } else {
        Some("capture and pin hotkeys are identical; using defaults".to_string())
    };
    (settings, warning)
}

/// Update the tray menu items and tooltip to match `settings`.
fn refresh_menu_labels(capture_item: &MenuItem, pin_item: &MenuItem, settings: &config::Settings) {
    capture_item.set_text(format!("Capture ({})", config::hotkey_label(&settings.capture)));
    pin_item.set_text(format!("Pin screen ({})", config::hotkey_label(&settings.pin)));
}

/// The tray tooltip, showing the active hotkeys and any load warning.
fn desired_tooltip(settings: &config::Settings, warning: Option<&str>) -> String {
    let base = format!(
        "SnapRS v{VERSION} - {}: capture, {}: pin",
        config::hotkey_label(&settings.capture),
        config::hotkey_label(&settings.pin)
    );
    match warning {
        Some(w) => format!("{base}\n{w}"),
        None => base,
    }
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

/// Start the countdown badge child (`--countdown N`), or `None` if the
/// child could not be started.
fn spawn_countdown(seconds: u32) -> Option<Child> {
    let exe = std::env::current_exe().ok()?;
    Command::new(exe)
        .arg("--countdown")
        .arg(seconds.to_string())
        .spawn()
        .ok()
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
    let Ok(dir) = config::config_dir() else {
        return false;
    };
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

/// Capture the whole desktop, then show the fullscreen annotate overlay
/// spanning every monitor.
fn run_capture() -> Result<(), String> {
    let Some((snapshot, origin)) = grab_desktop() else {
        return Ok(());
    };
    let size = egui::vec2(
        snapshot.width() as f32,
        snapshot.height() as f32,
    );
    let mut viewport = ViewportBuilder::default()
        .with_title("SnapRS")
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_position([origin.0 as f32, origin.1 as f32])
        .with_inner_size(size)
        .with_resizable(false);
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

/// Capture the monitor under the cursor, then show it as a floating
/// always-on-top pin.
fn run_pin() -> Result<(), String> {
    let at = cursor_position();
    let Some(snapshot) = grab_monitor_at(at) else {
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
        .with_inner_size(egui::vec2(500.0, 560.0))
        .with_min_inner_size(egui::vec2(460.0, 520.0))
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

/// Show the countdown badge before a delayed capture.
fn run_countdown(seconds: u32) -> Result<(), String> {
    let mut viewport = ViewportBuilder::default()
        .with_title("SnapRS: Countdown")
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_inner_size(egui::vec2(84.0, 44.0));
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native = NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "SnapRS: Countdown",
        native,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(countdown::CountdownApp::new(seconds)) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| e.to_string())
}

/// Show the settings window (hotkeys and auto-start).
fn run_settings() -> Result<(), String> {
    let mut viewport = ViewportBuilder::default()
        .with_title("SnapRS - Settings")
        .with_inner_size(egui::vec2(520.0, 340.0))
        .with_min_inner_size(egui::vec2(480.0, 300.0))
        .with_resizable(false);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native = NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "SnapRS - Settings",
        native,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(settings::SettingsApp::new()) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| e.to_string())
}

/// Take a fresh screenshot of the whole desktop. On failure show a
/// dialog so the user knows what happened.
fn grab_desktop() -> Option<(image::RgbaImage, (i32, i32))> {
    match capture::grab_desktop() {
        Ok(v) => Some(v),
        Err(e) => {
            show_capture_error(&e);
            None
        }
    }
}

/// Take a fresh screenshot of the monitor under `(x, y)`.
fn grab_monitor_at((x, y): (i32, i32)) -> Option<image::RgbaImage> {
    match capture::grab_monitor_at(x, y) {
        Ok(img) => Some(img),
        Err(e) => {
            show_capture_error(&e);
            None
        }
    }
}

/// Show the capture failure dialog.
fn show_capture_error(e: &impl std::fmt::Display) {
    rfd::MessageDialog::new()
        .set_title("SnapRS")
        .set_description(format!("Could not capture the screen:\n{e}"))
        .set_level(rfd::MessageLevel::Error)
        .show();
}

/// The cursor position in physical pixels, in monitor coordinates.
fn cursor_position() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
