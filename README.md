# Rust Desktop Widgets

[![Windows build](https://github.com/zenden2k/RustDesktopWidgets/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/zenden2k/RustDesktopWidgets/actions/workflows/build.yml)
[![Latest release](https://img.shields.io/github/v/release/zenden2k/RustDesktopWidgets)](https://github.com/zenden2k/RustDesktopWidgets/releases/latest)

Customizable desktop widgets for Windows 10 and Windows 11, built with Rust and [Slint](https://slint.dev/). Monitor your computer and Keenetic router directly from the desktop.

Widgets stay behind regular application windows and do not appear in the taskbar. They can be moved without taking keyboard focus, and their positions are restored automatically when the application starts.

## Features

- Live CPU and GPU utilization and disk space usage.
- System activity graphs with a percentage scale and configurable history.
- Keenetic download and upload graphs with smoothed curves, automatic or fixed scales and adaptive speed units.
- Multiple instances of each widget type, with independent names, settings, and positions.
- Rounded corners, gradient outlines, soft shadows, and adjustable transparency.
- Separate color schemes for Windows light and dark modes, applied automatically when Windows changes its color mode.
- English and Russian interfaces with live language switching.
- System tray controls, optional Windows startup, and a filterable event log.

## Build and run

Download `rust-desktop-widgets.exe` from the [latest release](https://github.com/zenden2k/RustDesktopWidgets/releases/latest), or build it from source using the instructions below.

### Requirements

- Windows 10 or Windows 11
- Rust 1.95 or later with the `x86_64-pc-windows-msvc` target
- Visual Studio Build Tools with the Desktop development with C++ workload

From the repository directory, run the following commands in PowerShell.

```powershell
cargo build --release --locked
.\target\release\rust-desktop-widgets.exe
```

Windows MSVC builds link the Visual C++ runtime statically. Installing the Visual C++ Redistributable is unnecessary to run the application.

For development and automated tests, use the commands below.

```powershell
cargo run --locked
cargo test --locked
```

### Translations

The English source strings and the Russian gettext catalog at
`translations/ru/LC_MESSAGES/rust-desktop-widgets.po` are bundled into the executable at build time.
Use Slint's `@tr("English text")` for UI strings and `Language::text("English text")`
for localized text generated in Rust. Both use the same context-free PO catalog.
Rebuild the application after editing the translations.

## Usage

The Settings window opens on the first launch with a single System status widget enabled. On subsequent launches, the application starts in the system tray. Open Settings from the tray menu at any time.

### General settings

Choose the UI language and whether the application starts with Windows. Select a color scheme separately for the system's light and dark modes. The available schemes are Dark, Light, Ocean, and Lavender. The active scheme applies to every widget and window and changes automatically with Windows.

### Widgets

Open the **Widgets** tab and use **Add widget** to create a widget. Select an entry to edit its properties, toggle its visibility, or remove it. Drag a widget using the left mouse button to reposition it. Its monitor and position are saved when you release the button.

Each instance has its own editable name and transparency setting. A transparency of 0% is fully opaque, while 100% is fully transparent. Changes to ordinary widget settings take effect immediately.

| Widget | Details and configurable parameters |
| --- | --- |
| **System status** | CPU, GPU and disk capacity indicators, refresh interval from 1 to 10 seconds |
| **System load** | CPU, GPU, both CPU and GPU, or disk activity, 15–120 seconds of history, 0–100% scale |
| **Keenetic** | Download and upload rates, router address, credentials and interface, 15–120 seconds of history, automatic or fixed Mbps scale |

### Keenetic configuration

1. Add a Keenetic widget or select an existing one in Settings.
2. Enter the router's web interface URL, such as `http://192.168.1.1`, and its username and password.
3. Set the interface name. The default is `ISP`.
4. Click **Apply connection** to start monitoring the selected interface.

The graph uses separate lines for download and upload rates. Its scale adjusts to the recorded history by default. Each current speed and the graph axis automatically display bps, kbps, Mbps or Gbps according to their respective magnitudes. Enter a maximum speed in Mbps to use a fixed scale. Missing measurements appear as gaps, and connection problems are reported in the widget and the event log.

The implementation follows the RCI interaction used by the [KeeneticRainmeterPlugin](https://github.com/zenden2k/KeeneticRainmeterPlugin) project. It uses challenge-response authentication at `/auth` and retrieves `rxspeed` and `txspeed` via `show/interface/rrd`. Both HTTP and HTTPS are supported. HTTPS uses standard certificate validation.

### Event log

Use **Log** next to a widget to open its filtered event log, or open the general journal from the navigation panel or system tray. Events cover widget lifecycle, settings changes, connection status, and errors.

## Configuration and local data

| File | Purpose |
| --- | --- |
| `%APPDATA%\RustDesktopWidgets\settings.json` | Application settings, color schemes, widget instances and their positions |
| `%APPDATA%\RustDesktopWidgets\events.jsonl` | Diagnostic event log in JSON Lines format |

Keenetic passwords are encrypted with Windows Data Protection API (DPAPI) for the current Windows user. GPU utilization requires a driver exposing the appropriate Windows performance counters. An unavailable metric is displayed as `—`.

## Project architecture

| Module | Responsibility |
| --- | --- |
| `src/app.rs` | Application state, widget lifecycle, settings and log windows |
| `src/config.rs` | Typed configuration, serialization and stable widget identifiers |
| `src/widgets.rs` | Widget presentation, graph paths and instance-specific monitoring |
| `src/telemetry.rs`, `src/performance.rs` | Background system monitoring, PDH counters and bounded sample history |
| `src/keenetic.rs` | RCI client, authentication, retries and router traffic monitoring |
| `src/desktop_window.rs`, `src/layered_surface.rs` | Desktop window positioning, non-activating drag behavior, and per-pixel alpha composition |
| `src/platform.rs` | Windows integration, system theme detection, DPAPI, startup and single-instance handling |
| `src/event_log.rs` | Bounded, persistent event logging |
| `src/localization.rs`, `translations/` | Language selection and shared bundled translations |
| `src/theme.rs`, `ui/app.slint` | Color palettes and reusable Slint UI components |
| `src/tray.rs` | System tray icon and localized menu |

System polling and router requests run on background threads. The Slint interface consumes snapshots of the latest measurements, keeping network operations and telemetry collection separate from UI interaction.


