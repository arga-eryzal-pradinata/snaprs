# Changelog

All notable changes to SnapRS are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and the project follows [Semantic Versioning](https://semver.org/).

## [0.7.0] - 2026-12-26

### Added

- **Save format**: choose **PNG** or **JPEG** in **Settings**, with a JPEG
  quality slider (1–100). JPEG flattens transparency onto white.
- **Quick save**: a new **Quick Save** toolbar button writes the crop to a
  folder from **Settings** (default: your Pictures folder) with a
  time-stamped name (`snaprs-YYYYMMDD-HHMMSS.png`/`.jpg`), no dialog. A
  taken name gets a `-2`, `-3`, ... suffix.
- New `export` module for encoding, file naming and the quick-save path.

### Changed

- The toolbar **Save** button now uses the chosen format (its label reads
  **Save PNG** or **Save JPEG**); the copy failure hint mentions **Save**.
- `image` crate now enables the `jpeg` feature; `windows-sys` enables
  `Win32_System_SystemInformation` for the local-time call.

## [0.6.0] - 2026-12-26

### Added

- **Capture delay**: a new **Delay before capture** slider in **Settings**
  (0–10 seconds, default 0) waits before the screen freezes, so menus,
  tooltips and dropdowns stay visible in the shot. A small countdown badge
  appears near the cursor; `Esc` cancels the pending capture.
- New `--countdown N` child mode for the countdown badge.

## [0.5.0] - 2026-12-23

### Added

- **Live annotation preview**: rectangles, arrows and pixelation are drawn
  while you drag, instead of only appearing after the mouse is released.
- **Redo** with `Ctrl+Y` or the **Redo (Ctrl+Y)** toolbar button; a new
  annotation after an undo discards the redo history.

### Fixed

- Annotations are painted in the order they were added, so a pixelate drawn
  after a rectangle now blurs it instead of leaving it crisp. The module
  docs said pixelate was always applied first, which did not match the code.

## [0.4.0] - 2026-12-23

### Added

- **Multi-monitor capture**: the capture overlay now spans the whole virtual
  desktop, so a region can be selected across several monitors. Every monitor
  is captured and stitched into one image.
- **Pin follows the cursor**: Pin (`Ctrl+P` or the tray menu) captures the
  monitor under the cursor, so the pinned image matches the screen you are on.

### Changed

- Captures are composed from every monitor instead of the primary one only.

## [0.3.0] - 2026-12-23

### Added

- **Settings window** (tray menu → **Settings...**): edit the capture and pin
  hotkeys and toggle auto-start. Settings are saved to
  `%LOCALAPPDATA%\SnapRS\config.txt`.
- **Auto-start on login**: an optional per-user Run registry entry
  (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`) so SnapRS starts
  with Windows.
- The hub reloads the hotkeys when the settings window closes, and the tray
  menu labels and tooltip show the active hotkeys.

### Changed

- Hotkeys are no longer fixed; `Ctrl+Shift+S` and `Ctrl+P` are just the
  defaults and can be changed in Settings.
- The tray menu gains a **Settings...** item.

## [0.2.0] - 2026-12-19

### Added

- Custom SnapRS logo used for the tray icon, window icons, and exe icon.
- **How to use** guide window, shown once on first launch and from the tray menu.
- First-step hint, tooltips, active-tool highlight, selection size, and short
  confirmation toasts in the capture overlay.
- Short move/close hint when a pin window opens.
- Error dialog when screen capture fails.
- Single-instance guard for the tray hub.

### Changed

- The resident tray hub is now a small process with no graphics context
  (about 11 MB idle instead of over 100 MB).
- The capture overlay, pin window, and guide run as short-lived child
  processes that exit when their window closes.
- Switched eframe to the OpenGL (glow) renderer with built-in fonts only,
  removing wgpu, system font scanning, and accesskit.
- Pin windows now open at the top-left of the screen, sized 1:1 to the image.
- A new crop resets the annotation layer.

## [0.1.0] - 2026-12-19

### Added

- Full primary-monitor capture with the global hotkey `Ctrl+Shift+S`.
- Capture overlay with annotations: rectangle, arrow, text, pixelate, undo,
  copy to clipboard, and save as PNG.
- Floating, always-on-top pin window opened with `Ctrl+P`.
- System tray icon and menu with Capture / Pin / Quit; left click captures.
- Resident app with near-zero CPU usage while idle.
- App version shown in the tray tooltip and tray menu.
