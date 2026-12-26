<p align="center">
  <img src="assets/logo.png" alt="SnapRS logo" width="128" height="128">
</p>

<h1 align="center">SnapRS</h1>

<p align="center">
  A lightweight Windows screen capture and annotation tool, written in pure Rust.
  It lives in the system tray and is always one hotkey away.
</p>

<p align="center">
  <a href="https://github.com/arga-eryzal-pradinata/snaprs/releases/latest"><img alt="GitHub release" src="https://img.shields.io/github/v/release/arga-eryzal-pradinata/snaprs?style=flat-square"></a>
  <a href="https://github.com/arga-eryzal-pradinata/snaprs/actions/workflows/release.yml"><img alt="Release workflow" src="https://img.shields.io/github/actions/workflow/status/arga-eryzal-pradinata/snaprs/release.yml?style=flat-square"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue?style=flat-square"></a>
  <img alt="Platform: Windows" src="https://img.shields.io/badge/platform-Windows-0078D6?style=flat-square">
  <img alt="Rust edition 2021" src="https://img.shields.io/badge/rust-2021-orange?style=flat-square">
</p>

---

## Overview

SnapRS is a small, single-binary screen capture tool for Windows. Press
`Ctrl+Shift+S` to freeze the screen and select a region, annotate it with
shapes and text, then copy it to the clipboard or save it as PNG or JPEG
(with an optional quick save to a folder). Press
`Ctrl+P` to pin a screenshot as a floating window that stays on top of other
windows.

There is no installer, no background service and no telemetry. The app runs
from a single portable `SnapRS.exe` and sits in the system tray. The resident
tray process uses about 11 MB of RAM and almost no CPU while idle.

## Features

- **Full-desktop capture** with the global hotkey `Ctrl+Shift+S`, a left click
  on the tray icon, or the tray menu. The overlay spans every monitor, so a
  region can cross screen edges.
- **Capture overlay**: the screen freezes, drag to select a region, and the
  area outside the selection is dimmed.
- **Capture delay**: an optional 0–10 s delay in **Settings** shows a small
  countdown badge before the screen freezes, so menus and tooltips stay
  visible in the shot. `Esc` cancels the pending capture.
- **Annotations**: rectangle, arrow, text, and pixelate, previewed live while
  you drag. Undo with `Ctrl+Z` and redo with `Ctrl+Y` (or the toolbar
  buttons), clear all annotations, pick any color.
- **Copy or save**: `Enter` or the **Copy** button puts the annotated crop on
  the clipboard; the **Save PNG** / **Save JPEG** button opens a save dialog.
  **Quick Save** writes to the folder from **Settings** (default: Pictures)
  with a time-stamped name and no dialog. A short toast
  confirms the action, then the overlay closes by itself.
- **Save format**: PNG or JPEG (with a quality slider) chosen in **Settings**.
- **Clear exit**: `Esc` or **Cancel** closes the overlay and keeps no file.
  If a copy or save fails, a toast says so and the overlay stays open, so
  nothing is lost.
- **Pin window** with `Ctrl+P`: a frameless, always-on-top window that shows
  a screenshot 1:1. Drag anywhere on the image to move it; `Esc` closes it.
- **System tray**: left click captures, right click opens a menu with
  **Capture**, **Pin**, **How to use**, **Settings**, **Quit**, and the app version.
- **Configurable hotkeys**: change the capture and pin shortcuts from the
  Settings window. `Ctrl+Shift+S` and `Ctrl+P` are the defaults.
- **Auto-start on login**: an optional per-user Run entry so SnapRS starts
  with Windows.
- **Easy to start**: the **How to use** guide opens on first launch and is
  always available from the tray menu.
- **Clear overlay**: a hint shows the first step, tools have tooltips, the
  active tool is highlighted, the selection size is shown, and Copy / Save
  confirm with a short message.
- **Low memory**: the hub is a tiny tray-only process (about 11 MB). The
  capture overlay and pin window run in a short-lived process that exits when
  the window closes.
- **Near-zero idle CPU**: the hub has no graphics context and only wakes up
  for a hotkey, tray click, or menu click.
- **Custom logo and app icon**: the tray icon, window icons, and the
  executable icon use the generated SnapRS logo.
- **Single portable exe**: the release binary has no console window, no
  runtime dependencies, and no installer.

## Usage

| Action | How |
| --- | --- |
| Capture screen | `Ctrl+Shift+S` or left click the tray icon |
| Select a region | Drag with the left mouse button |
| Cancel capture | `Esc` or **Cancel (Esc)** in the toolbar |
| Copy result | `Enter` or **Copy (Enter)** in the toolbar (closes after a short toast) |
| Save result | **Save PNG** / **Save JPEG** in the toolbar (closes after a short toast) |
| Quick save (no dialog) | **Quick Save** in the toolbar (folder from Settings) |
| Retry after a failure | The overlay stays open when Copy or Save fails |
| Undo last annotation | `Ctrl+Z` or **Undo** in the toolbar |
| Redo undone annotation | `Ctrl+Y` or **Redo** in the toolbar |
| Pin a screenshot | `Ctrl+P` or tray menu → **Pin screen** |
| Change hotkeys or auto-start | Tray menu → **Settings...** |
| Open the guide | Tray menu → **How to use** |
| Move a pinned image | Drag the pinned image |
| Close a pinned image | `Esc` |
| Quit | Tray menu → **Quit** (closes open SnapRS windows and the tray icon) |

The tray icon may be in the hidden icons area (the `^` button near the clock).
To keep it visible, open **Windows Settings → Personalization → Taskbar →
Other system tray icons** and turn SnapRS on.

## Download and install

1. Open the [Releases](https://github.com/arga-eryzal-pradinata/snaprs/releases) page.
2. Download `SnapRS.exe` from the latest release.
3. Run `SnapRS.exe`. No installer is needed.

Windows SmartScreen may show a warning because the executable is not code
signed yet. Choose **More info → Run anyway**.

## Build from source

Requirements: Windows and a stable Rust toolchain (via [rustup](https://rustup.rs/)).

```sh
git clone https://github.com/arga-eryzal-pradinata/snaprs.git
cd snaprs

cargo build --release
# output: target/release/snaprs.exe
```

Checks and tests:

```sh
cargo check --release --all-targets
cargo test
```

The release profile is tuned for a small binary: `opt-level = "z"`, LTO,
one codegen unit, panic abort, and stripped symbols. Release builds also
use the Windows GUI subsystem, so no console window opens.

## How it works

```
SnapRS.exe (hub process, no graphics context, ~11 MB)
  tray icon · tray menu · global hotkeys · Win32 message loop
                │
                ▼  spawns the same exe with an argument
   ┌────────────┬────────────┬────────────┬────────────┐
   ▼            ▼            ▼            ▼            ▼
 --capture    --pin        --help       --settings   --countdown N
 overlay      pin window   guide window settings     countdown badge
 (eframe)     (eframe)     (eframe)     (eframe)     (eframe)
```

- **Hub process**: runs with no arguments. It owns the tray icon, the tray
  menu, and the global hotkeys, and pumps a plain Win32 message loop. It
  loads no egui and no OpenGL context, so its memory stays at about 11 MB.
- **UI processes**: `--capture`, `--pin`, and `--help` each show one eframe
  window. The hub starts them on demand; they exit when the window closes.
  The graphics driver is only loaded while such a window is open.
- **Single instance**: a named mutex stops a second hub from starting.
- **Input sources**: global hotkeys, tray clicks, and tray menu events send a
  command through an `mpsc` channel and wake the hub loop with a thread
  message.
- **Capture**: the `--capture` process takes the screenshot with `xcap`,
  then shows it 1:1 in a fullscreen borderless overlay.
- **Annotations**: shapes are stored as a simple list. The flattened crop
  is rebuilt only when the annotation list changes, not every frame.
- **Pin**: `--pin` opens a frameless, always-on-top window at the top-left
  of the screen, sized 1:1 to the image. Drag to move, `Esc` to close.
- **Copy and save**: `Enter` copies the annotated crop as raw RGBA pixels
  with `arboard`; **Save PNG**/**Save JPEG** writes the file with `image`
  via `export`; **Quick Save** writes to the quick-save folder with a
  time-stamped name. A short toast
  confirms the action before the overlay closes. On failure the toast says
  what failed and the overlay stays open.
- **Quit**: the tray **Quit** item stops the message loop, closes any open
  capture, pin or guide process, and removes the tray icon before the hub
  exits.

### Project structure

| Path | Purpose |
| --- | --- |
| `src/main.rs` | Entry point: tray hub message loop, hotkeys, and the UI child processes |
| `src/ui.rs` | Fullscreen capture overlay, selection, toolbar, copy and save |
| `src/pin.rs` | Floating pin window (drag to move, `Esc` to close) |
| `src/help.rs` | **How to use** guide window shown on first launch and from the tray |
| `src/settings.rs` | Settings window: hotkeys, auto-start, capture delay, save format/folder |
| `src/config.rs` | Load/save user settings (`%LOCALAPPDATA%\SnapRS\config.txt`) |
| `src/countdown.rs` | Countdown badge shown during a delayed capture |
| `src/export.rs` | PNG/JPEG encoding, time-stamped quick-save names |
| `src/autostart.rs` | Auto-start Run registry value (`HKCU\...\Run`) |
| `src/annotate.rs` | Annotation model and image flattening (rect, arrow, text, pixelate) |
| `src/capture.rs` | Screen capture and crop helpers built on `xcap` |
| `src/clipboard.rs` | Clipboard helpers built on `arboard` |
| `src/lib.rs` | Library module exports |
| `build.rs` | Embeds the exe icon and version info (Windows resource) |
| `examples/make_icon.rs` | Logo generator: draws the assets below with `cargo run --example make_icon` |
| `assets/logo.png` | Project logo (512x512) |
| `assets/icon.png` | App icon used for the tray and windows (256x256) |
| `assets/icon.ico` | Executable icon (16 to 256 px) |

The logo and icons are generated, not drawn by hand. To change the logo, edit
`examples/make_icon.rs` and run `cargo run --example make_icon` from the
project root. It writes `assets/logo.png`, `assets/icon.png`, and
`assets/icon.ico`.
| `.github/workflows/ci.yml` | CI: check, test, and clippy on push and pull request |
| `.github/workflows/release.yml` | Builds and publishes `SnapRS.exe` on version tags |

## Hotkeys

| Hotkey | Action |
| --- | --- |
| `Ctrl+Shift+S` | Open the capture overlay |
| `Ctrl+P` | Open a pin window with a fresh screenshot |
| `Esc` | Close the capture overlay or pin window |
| `Enter` | Copy the annotated crop (inside capture overlay) |
| `Ctrl+Z` | Undo the last annotation (inside capture overlay) |
| `Ctrl+Y` | Redo the last undone annotation (inside capture overlay) |

Hotkeys are global: they work while any other window has focus. They are
registered in `src/main.rs`.

## Versioning and releases

Versioning follows [Semantic Versioning](https://semver.org/): `MAJOR.MINOR.PATCH`.

- The single source of truth for the version is `Cargo.toml` (`version`).
- At build time the version is compiled in with `env!("CARGO_PKG_VERSION")`
  and shown in the tray tooltip and tray menu (`SnapRS v0.2.0`).
- For each release: update `version` in `Cargo.toml`, update
  [`CHANGELOG.md`](CHANGELOG.md), commit, then create and push a tag
  `vX.Y.Z`. The GitHub Actions workflow builds `SnapRS.exe` and publishes
  it to GitHub Releases automatically.

See [`CHANGELOG.md`](CHANGELOG.md) for the full history.

## Tech stack

| Purpose | Crate |
| --- | --- |
| Windowing and immediate-mode UI | `eframe` / `egui` 0.38 |
| Screen capture | `xcap` 0.10 |
| Image processing and PNG/JPEG encoding | `image` 0.25 |
| Clipboard | `arboard` 3.7 |
| Global hotkeys | `global-hotkey` 0.11 |
| System tray icon and menu | `tray-icon` 0.28 |
| Save-file dialog | `rfd` 0.18 |
| Win32 message loop for the hub | `windows-sys` 0.61 |
| Exe icon at build time | `winresource` 0.1 (build dependency) |

Language: Rust (edition 2021).

## Limitations

- Windows only. The tray, hotkeys, and capture code target Windows.
- The capture overlay spans all monitors (the virtual desktop), so a region
  can cross monitor edges. Monitors are assumed to share one DPI scale for
  the overlay's point math; mixed-DPI layouts may place the selection
  slightly off.
- Hotkeys are configurable from **Settings**; there is still no separate
  settings file to edit by hand unless you edit `%LOCALAPPDATA%\SnapRS\config.txt`.
- Saved files are PNG or JPEG; WebP/BMP are not offered.
- The executable is not code signed, so Windows SmartScreen may warn on first run.
- No installer; auto-start on login is available from **Settings**.
- The overlay and pin windows need an OpenGL 2.0 graphics driver (normal on
  Windows with a GPU driver installed).
- The guide opens once automatically; after that, open it from the tray menu.

## License

MIT — see [LICENSE](LICENSE).
