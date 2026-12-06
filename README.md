<div align="center">

# LogiLite

**Ultra-lightweight native Windows controller for Logitech G HID++ 2.0 mice — built in Rust as a zero-bloat replacement for Logitech G HUB.**

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6?style=flat-square&logo=windows)](https://github.com/DarknessVN-1/logilite)
[![Language](https://img.shields.io/badge/Built%20with-Rust-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Portable EXE](https://img.shields.io/badge/Portable%20EXE-~4.00%20MB-22C55E?style=flat-square)](#why-logilite)
[![Tray RAM](https://img.shields.io/badge/Background%20RAM-~4%20MB%20%7C%200%25%20CPU-3B82F6?style=flat-square)](#why-logilite)
[![License: MIT](https://img.shields.io/badge/License-MIT-A1A1AA?style=flat-square)](LICENSE)

**English** · [Tiếng Việt](README.vi.md)

</div>

---

## Why LogiLite?

LogiLite talks directly to your Logitech mouse over **native Win32 HID++ 2.0 overlapped I/O**, stores your settings directly in **Onboard Memory**, and releases **100% of its DirectX 12 GPU/Window resources** the instant you minimize it to the system tray.

| Metric | LogiLite (Measured) | Logitech G HUB |
|---|---:|---:|
| **Executable / Install Size** | **`4.00 MB`** (single portable `.exe`) | `> 1,000 MB` |
| **Background RAM (Tray `--minimized`)** | **`~4.0 MB`** Working Set (`2.25 MB` Private) | `400 – 600 MB` |
| **Background RAM (After Hide from UI)** | **`~5.1 MB`** Working Set (`0 MB` VRAM) | `400 – 600 MB` |
| **Background CPU Usage** | **`0.0%`** (`WaitForMultipleObjects` event-driven) | `1 – 5%` periodic spikes |
| **Background Threads** | **`6`** | `100+` across multiple services |
| **Windows Services / Telemetry / Login** | **None** (100% offline, no admin required) | Always-on Updater & Agent services |

---

## Interface Demo

> **Bilingual UI (Vietnamese / English):** LogiLite natively supports instantaneous switching between **Tiếng Việt** and **English** across all tabs, notifications, and the Windows System Tray menu via the top-left `VI | EN` toggle, **Device & System → Interface Language**, the tray **Language** submenu, or `--lang=vi|en` (Obsidian Precision Hardware Studio theme using native `Segoe UI` + `Consolas` fonts).

### 1. Sensor, Polling Rate (up to 8000 Hz) & 5-Stage DPI
Precision logarithmic HERO 2 DPI slider (`100–44,000 DPI` snapped to all 9 native hardware step tiers), independent X/Y DPI split, 3-level Lift-Off Distance (LOD), wireless/wired report rate control, and live onboard profile & stage switching.

![Sensor & DPI](docs/screenshots/en/tab1_dpi.png)

### 2. Visual Button Remapping (with Left-Click Safety Guard)
Interactive 5-button mouse diagram + categorized action picker (Mouse & Scroll, DPI & Profile controls, Media keys, Keyboard shortcuts with modifiers). Refuses to save if no button is bound to Left Click.

![Button Remapping](docs/screenshots/en/tab2_buttons.png)

### 3. Scroll Wheel, Anti-Accidental BHOP Filter & Windows Scroll Speed
Hardware BHOP scroll filter (`0x80E0` + Onboard Profile Format `0x07` byte `37`) to ignore accidental single scroll ticks in FPS games (CS2 / Valorant), live Windows scroll speed (`SystemParametersInfoW`), and quick Middle-Click presets.

![Scroll & BHOP](docs/screenshots/en/tab3_scroll.png)

### 4. Device Hardware, Gaming Surface Mode, System Tray & Factory Backup
Live Gaming Surface Mode (`0x8090` — Auto / On / Off), live **LIGHTFORCE Switch Mode (`0x8090` — Optical Only / Hybrid)**, Onboard Memory toggle, per-profile sleep timers, Windows autostart (`--minimized`), JSON profile import/export, immutable automatic factory backup, and a collapsible technical diagnostics drawer.

![Device & System](docs/screenshots/en/tab4_system.png)

### Dynamic Taskbar Battery Indicator
While running in the system tray (`~4 MB RAM`, `0% CPU`), LogiLite renders a crisp **32×32 live battery percentage badge** directly on your Windows taskbar (color-coded green / amber / red / blue when charging), with right-click quick switching for **Profiles**, **Polling Rate**, **Gaming Surface Mode**, **LIGHTFORCE Switches**, and instant **Battery Sync**.

---

## Supported Mice & Compatibility Matrix

LogiLite discovers devices dynamically via **Logitech HID++ 2.0 (`VID 0x046D`)** over both **LIGHTSPEED / Unifying / Bolt receivers** and **direct USB-C wired connections**.

To protect your mouse's flash memory, **onboard profile writing is strictly gated to verified Profile Format `0x07` devices**. Other Logitech HID++ 2.0 mice automatically stay in safe read-only telemetry & live-control mode.

### Tier 1 — Fully Verified on Real Hardware (Full Read + Write)

| Mouse Model | Wired / Wireless PID | Receiver PID | Onboard Write (`0x8100`) | DPI / LOD / Rate (`0x2202` / `0x8061`) | Surface & LIGHTFORCE (`0x8090`) | BHOP Filter (`0x80E0`) | Real-Time Battery (`0x1004`) |
|---|---|---|---|---|---|---|---|
| **Logitech G PRO X SUPERLIGHT 2** | `0xC09B` / `0x40A9` | `0xC54D` (8K/4K) | **Full** (Format `0x07`, 5 slots) | **Full** (`100–44K`, X/Y, LOD, `125–8000 Hz`) | **Full** (Auto/On/Off + Optical/Hybrid) | **Full** (`100–1000 ms`) | **Full** (Push + USB-C auto-switch) |

### Tier 2 — Expected Full Support (Same HERO 2 / Format `0x07` Architecture)

| Mouse Model | Known PIDs | Notes |
|---|---|---|
| **Logitech G PRO X SUPERLIGHT 2 DEX** | `0xC09D` / `0xC09F` (`0xC54D` receiver) | Shares HERO 2 sensor, Format `0x07` onboard memory, `0x8061`, `0x8090`, and `0x80E0`. Community confirmation via `logilite-probe` is welcome! |
| **Other Logitech G HERO 2 mice using Format `0x07`** | Auto-detected via HID++ 2.0 | Automatically unlocked if the mouse reports `profile_format_id == 0x07` on feature `0x8100`. |

### Tier 3 — Safe Read-Only Telemetry & Live Controls (Other Logitech G HID++ 2.0 Mice)

Recognized models and receivers (such as **G PRO X SUPERLIGHT Gen 1** `0xC094`/`0xC547`, **G PRO Wireless** `0xC088`/`0xC539`, **G502 X LIGHTSPEED / PLUS** `0xC095`/`0xC096`/`0xC547`, **G304 / G305** `0xC53F`, **G903** `0xC539`, **POWERPLAY** `0xC53A`, **Logi Bolt** `0xC548`, **Unifying** `0xC52B`):

- **Supported safely**: Real-time battery % & charging status in tray (`0x1004` / `0x1000`), instant wake/sleep sync (`0x1D4B`), wireless ↔ USB-C switching, switching between existing onboard profiles (`0x8100`), Gaming Surface Mode & LIGHTFORCE Switch Mode (`0x8090` when reported in `getDeviceConfig`, safely skipping HITS `0x1B0C` analog-switch mice), Windows scroll speed, automatic raw sector backup, and `logilite-probe` hardware inspection.
- **Protected by Format Guard**: Writing modified profiles to older formats (`0x03`, `0x04`, `0x05`, `0x06`) is intentionally blocked until that format's exact byte layout is implemented and tested. Want your mouse added? Open a [Mouse Support Request](.github/ISSUE_TEMPLATE/mouse_support.yml) with your sanitized `logilite-probe` output!

### Known Hardware Limitations (Transparency)
- **LIGHTFORCE Switch Mode hardware scope**: Live `Optical Only` / `Hybrid` switching via HID++ `0x8090` (`status1` bit `0`, capability `cfg1 & 0x04`) is supported on LIGHTFORCE-equipped mice (e.g. PRO X SUPERLIGHT 2). Mice using HITS analog switches (`0x1B0C`) or legacy mechanical switches automatically hide this toggle.
- **RGB Lighting**: Not implemented (the primary target, PRO X SUPERLIGHT 2, has no RGB LEDs).

---

## Key Features & Engineering Highlights

- **Bulletproof Real-Time Battery Sync**:
  - Listens for unsolicited HID++ 2.0 broadcasts (`0x1004` battery/charging, `0x1D4B` wireless reconnection, `0x8100` hardware profile/DPI button changes) with **0% idle CPU**.
  - Hooks Windows `WM_DEVICECHANGE` (USB-C cable / Lightspeed dongle plug & unplug) and `WM_POWERBROADCAST` (Windows Sleep/Hibernate resume) to switch seamlessly between Wireless and USB-C charging without waiting for a poll timeout.
  - Drains stale kernel HID packets before requests and retries transient wake-up `0%` glitches.
  - Recovers the tray icon automatically via `TaskbarCreated` if `explorer.exe` restarts.
- **Aggressive Resource Optimization**:
  - **Lazy Window + Lazy DX12 GPU**: Launching with `--minimized` never initializes DirectX 12 or allocates VRAM. Closing or hiding to tray flushes the DX12 queue, destroys the swapchain/window, and trims the Windows working set (`~4–5 MB` RAM).
  - **DX12 WARP Software Fallback**: Runs cleanly even in VMs or systems without hardware DX12 acceleration.
  - **Zero-Allocation Hot Paths**: Reuses `OVERLAPPED` Win32 event handles, caches tray `HICON`/tooltip keys to avoid redundant GDI calls, caches system fonts in `OnceLock`, and compiles with `opt-level = "s"`, `lto = "fat"`, `strip = true`, and `panic = "abort"`.
- **Hardware Safety First**:
  - Automatic **immutable factory backup** saved once per mouse to `%APPDATA%\LogiLite\backups\` before you ever edit a setting.
  - **CRC16-CCITT read-back verification** on every written flash sector, skipping unchanged sectors to preserve flash longevity.
  - **Left-Click Guard** and **Format `0x07` Guard** prevent locking yourself out or corrupting incompatible mice.

---

## Quick Start

### Option 1: Portable Release
1. Download `LogiLite-vX.Y.Z-windows-x64.zip` from the **Releases** page.
2. Extract anywhere and run `logilite.exe` (no installation, no admin rights).
3. *(Optional)* Enable **"Launch at Windows startup"** inside **Device & System** to auto-start silently in the tray (`--minimized`).

> **Tip**: Close Logitech G HUB while saving onboard profiles so both tools do not contend for the same HID++ channel.

### Option 2: Build from Source

**Requirements**: Windows 10/11 (x64), [Rust](https://rustup.rs/) `1.88+`.

```powershell
git clone https://github.com/DarknessVN-1/logilite.git
cd logilite

# Build optimized standalone binaries (~4.00 MB)
cargo build --release

# Run GUI
.\target\release\logilite.exe

# Or run silently in the system tray (~4 MB RAM)
.\target\release\logilite.exe --minimized
```

### CLI Options

| Flag | Description |
|---|---|
| `--minimized` | Start directly in the Windows System Tray without creating a Window or DirectX 12 GPU context |
| `--tab=dpi\|buttons\|scroll\|system` | Open directly on a specific tab |
| `--lang=vi\|en` | Launch with Vietnamese or English UI for this session (without overwriting saved config) |

---

## Read-Only Hardware Diagnostics (`logilite-probe`)

Included alongside the GUI is a tiny (`~311 KB`) read-only CLI diagnostic utility to inspect your mouse's HID++ 2.0 capabilities, battery, live report rate, Gaming Surface Mode, LIGHTFORCE Switch Mode, BHOP state, and onboard sector CRCs without writing a single byte:

```powershell
.\target\release\logilite-probe.exe
```

Example output (with `Unit ID` anonymized):
```text
=== LogiLite Hardware Probe (Read-Only) ===
Model: Logitech G PRO X SUPERLIGHT 2 (raw='PRO X 2', Unit ID=xxxxxxxx, FW=MPM 32.05.0029)
Transport: LIGHTSPEED Wireless (PID 0xC54D, DevIdx=0x01, HID++ v4.2, 33 features)
Battery: 82% (On Battery)
Supported Wireless Rates: [125Hz, 250Hz, 500Hz, 1000Hz, 2000Hz, 4000Hz, 8000Hz] | Supported Wired Rates: [125Hz, 250Hz, 500Hz, 1000Hz] | Active Live Rate: 4000Hz
DPI Step Ranges parsed: 9 tiers (min=100, max=44000)
Gaming Surface Mode (0x8090): Some(Auto) [raw status=(00, 00) cfg=(00, 0C)]
LIGHTFORCE Switch Mode (0x8090): Some(OpticalOnly)
Scroll BHOP Filter (0x80E0): live=None
Onboard 0x8100: format=0x07, profiles=5, buttons=5, sector_size=255B, mode=ONBOARD, active_slot=1, active_dpi_idx=0
Sector CRCs:
  SEC 0x0000: CRC=0xA344 [VALID]
  SEC 0x0001: CRC=0x7722 [VALID]
  ...
```

---

## Project Structure

```text
src/
├── main.rs               # Lazy Win32/winit + DX12/wgpu + egui lifecycle & single-instance wake
├── hid_transport.rs      # Native Win32 SetupDi + overlapped CreateFileW/WaitForMultipleObjects HID++ I/O
├── device.rs             # HID++ 2.0 feature discovery, push-event parser, adaptive battery sync worker
├── profile.rs            # Onboard Profile Format 0x07 codec, HERO 2 DPI snapping, CRC16-CCITT
├── tray.rs               # Native Win32 taskbar battery icon, context menu, WM_DEVICECHANGE/POWER hooks
├── ui.rs                 # Obsidian Precision Hardware Studio 4-tab UI + cached system fonts
├── config.rs             # Local JSON config, immutable factory backups, profile export/import
├── win32.rs              # Zero-bloat raw Win32 FFI bindings (HID, SetupAPI, User32, Shell32, Registry)
└── bin/logilite_probe.rs # Standalone read-only HID++ hardware inspection CLI
```

---

## Contributing & License

Contributions, bug reports, additional translations, and PRs adding support for additional Logitech profile formats are very welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).

Licensed under the [MIT License](LICENSE).

> **Disclaimer**: LogiLite is an independent, community open-source project and is not affiliated with, endorsed by, or sponsored by Logitech International S.A. All product names and trademarks (Logitech, G HUB, LIGHTSPEED, HERO, LIGHTFORCE) belong to their respective owners.
