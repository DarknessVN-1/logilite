<div align="center">

# LogiLite

**Ultra-lightweight native Windows controller for Logitech G HID++ 2.0 mice and the MCHOSE Mix 87-III keyboard, built in Rust as a zero-bloat replacement for Logitech G HUB.**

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
| **Executable / Install Size** | **`4.73 MB`** (single portable `.exe`) | `> 1,000 MB` |
| **Background RAM (Tray `--minimized`)** | **`~4.0 MB`** Working Set (`2.25 MB` Private) | `400 – 600 MB` |
| **Background RAM (After Hide from UI)** | **`~5.1 MB`** Working Set (`0 MB` VRAM) | `400 – 600 MB` |
| **Background CPU Usage** | **`0.0%`** (`WaitForMultipleObjects` event-driven) | `1 – 5%` periodic spikes |
| **Background Threads** | **`6`** | `100+` across multiple services |
| **Windows Services / Telemetry / Login** | **None** (100% offline, no admin required) | Always-on Updater & Agent services |

---

## Interface Demo

> The app's interface is in Vietnamese. The screenshots below are from v0.2 and show the older design.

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
Live Gaming Surface Mode (`0x8090` — Auto / On / Off), live **LIGHTFORCE Switch Mode (`0x8090` — Optical Only / Hybrid)**, Onboard Memory toggle, per-profile sleep timers, Windows autostart (`--minimized`), JSON profile import/export, immutable automatic factory backup, and a collapsible technical details drawer.

![Device & System](docs/screenshots/en/tab4_system.png)

### Dynamic Taskbar Battery Indicator
While running in the system tray (`~4 MB RAM`, `0% CPU`), LogiLite draws the **live battery percentage** at your taskbar's exact icon size, so it stays sharp at any display scale (color-coded green / amber / red / blue when charging), with right-click quick switching for **Profiles**, **Polling Rate**, **Gaming Surface Mode**, **LIGHTFORCE Switches**, and instant **Battery Sync**.

### MCHOSE Mix 87-III Keyboard
Connect over USB (`3837:300D`) to edit per-key actuation and Rapid Trigger, SOCD / DKS / Mod-Tap / Toggle keys, all four key layers, macros, per-key RGB, polling rate (1000 to 8000 Hz), and profiles. A factory backup is saved before the first write. Changing the polling rate makes the keyboard drop off USB for about a second; LogiLite waits for it to come back.

### ASUS TUF Gaming VG259Q5A monitor
Controlled over DDC/CI through the HDMI/DisplayPort cable, without ASUS DisplayWidget Center: GameVisual mode, brightness, contrast, saturation, color temperature, OverDrive, Shadow Boost, ASCR, blue light filter, crosshair, FPS counter and speakers. Three profiles are included: **Thường ngày** (daily, captured from your settings on first connection), **Valorant** and **Xem phim** (movies), also available from the tray menu. LogiLite stores the original values of each mode before writing to it and can restore them all. Only the VG259Q5A has been verified; with several ASUS monitors attached, the first one that answers is used. ELMB, VRR and VividPixel stay in the monitor's own menu. LogiLite adds two features of its own: a **color curve** on the graphics card (lifts shadows while keeping pure black, deepens colors, dims below the monitor's minimum; removed on exit) and **automatic profile switching** when Valorant or a video player starts (off by default; it only reads process names and never opens the game process).

### TRN Black Pearl USB DAC
Edits the ten-band parametric EQ stored inside the DAC (`3302:43E8`), without the WalkPlay app: filter type, frequency, Q (0.1 to 10) and gain (-12 to +10 dB) for each band, by dragging points on the response curve, with sliders, or by typing. Boosts stop where the DAC can no longer store the filter, which mostly affects high shelves. The preamp follows the bands automatically so boosts cannot clip, or can be set by hand from -30 to 0 dB. A second page holds the DAC settings: output gain, amplifier class, digital filter and channel balance. Up to eight profiles can be kept; two are included: **Gốc** (whatever was in the DAC on first connection) and **Valorant**, tuned for the Kefine Quatio with silver nozzles from three published measurements: less bass boom, softer gunshots at 4 to 7 kHz, clearer footsteps around 2 kHz. Every write is read back and compared; dragging a slider changes the sound immediately and only **Lưu vào DAC** stores it permanently. The DAC appears on USB only while headphones are plugged in. The EQ can switch on when Valorant starts (off by default).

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
| **Logitech G PRO X SUPERLIGHT 2 DEX** | `0xC09D` / `0xC09F` (`0xC54D` receiver) | Shares HERO 2 sensor, Format `0x07` onboard memory, `0x8061`, `0x8090`, and `0x80E0`. Community confirmation is welcome! |
| **Other Logitech G HERO 2 mice using Format `0x07`** | Auto-detected via HID++ 2.0 | Automatically unlocked if the mouse reports `profile_format_id == 0x07` on feature `0x8100`. |

### Tier 3 — Safe Read-Only Telemetry & Live Controls (Other Logitech G HID++ 2.0 Mice)

Recognized models and receivers (such as **G PRO X SUPERLIGHT Gen 1** `0xC094`/`0xC547`, **G PRO Wireless** `0xC088`/`0xC539`, **G502 X LIGHTSPEED / PLUS** `0xC095`/`0xC096`/`0xC547`, **G304 / G305** `0xC53F`, **G903** `0xC539`, **POWERPLAY** `0xC53A`, **Logi Bolt** `0xC548`, **Unifying** `0xC52B`):

- **Supported safely**: Real-time battery % & charging status in tray (`0x1004` / `0x1000`), instant wake/sleep sync (`0x1D4B`), wireless ↔ USB-C switching, switching between existing onboard profiles (`0x8100`), Gaming Surface Mode & LIGHTFORCE Switch Mode (`0x8090` when reported in `getDeviceConfig`, safely skipping HITS `0x1B0C` analog-switch mice), Windows scroll speed, and automatic raw sector backup.
- **Protected by Format Guard**: Writing modified profiles to older formats (`0x03`, `0x04`, `0x05`, `0x06`) is intentionally blocked until that format's exact byte layout is implemented and tested. Want your mouse added? Open a [Mouse Support Request](.github/ISSUE_TEMPLATE/mouse_support.yml) with the technical details shown in the app.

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

# Build the optimized standalone binary (~4.73 MB)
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
| `--device=mouse\|keyboard` | Open directly on a specific device |

---

## Technical Details for Bug Reports

Open the mouse **Hệ thống** (System) page and expand **Thông tin kỹ thuật chuột (Nâng cao)**. Hide your `Unit ID` and Windows username before sharing it.

---

## Project Structure

```text
src/
├── main.rs        # Tray daemon, on-demand UI process, and window lifecycle
├── ipc.rs         # Local named pipe between the daemon and the UI process
├── tray.rs        # Taskbar battery icon, context menu, device and power hooks
├── icon.rs        # Vector icon renderer (also used by build.rs for the .exe icon)
├── config.rs      # JSON config, factory backups, profile export/import
├── win32.rs       # Raw Win32 bindings
├── mouse/         # HID++ 2.0 transport, device worker, Format 0x07 profile codec
├── monitor/       # ASUS VG259Q5A DDC/CI control, profiles, and worker
├── dac/           # TRN Black Pearl EQ model, HID protocol, profiles, and worker
├── keyboard/      # MCHOSE Mix 87-III transport, protocol, layout, and worker
└── ui/            # Theme, widgets, mouse pages, keyboard pages
```

---

## Contributing & License

Contributions, bug reports, translations, and PRs adding support for additional Logitech profile formats are very welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).

Licensed under the [MIT License](LICENSE).

> **Disclaimer**: LogiLite is an independent, community open-source project and is not affiliated with, endorsed by, or sponsored by Logitech International S.A. All product names and trademarks (Logitech, G HUB, LIGHTSPEED, HERO, LIGHTFORCE) belong to their respective owners.
