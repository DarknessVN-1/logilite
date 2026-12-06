# Contributing to LogiLite

Thank you for helping make LogiLite a fast, safe, and open-source replacement for Logitech G HUB!

## Development Setup

### Prerequisites
- Windows 10 or Windows 11 (x64)
- [Rust toolchain](https://rustup.rs/) (stable, Rust `1.88+`)

### Local Commands

```powershell
# Lint strictly (must pass with 0 warnings)
cargo clippy --all-targets -- -D warnings

# Run unit tests (no mouse required)
cargo test

# Run read-only hardware diagnostics on a connected Logitech mouse
cargo run --bin logilite-probe

# Run live hardware integration test (requires a connected GPX Superlight 2)
cargo test test_live_surface_mode_and_bhop -- --ignored --nocapture

# Build optimized release binaries (~4 MB standalone executable)
cargo build --release
```

## Adding Support for Another Logitech G Mouse

LogiLite currently writes onboard profiles strictly to **HID++ 2.0 Profile Format `0x07`** devices (such as Logitech G PRO X SUPERLIGHT 2) to guarantee flash safety.

If you want to request or contribute support for another Logitech G mouse:

1. Run the read-only probe tool while your mouse is awake:
   ```powershell
   cargo run --bin logilite-probe
   ```
2. **Privacy check before sharing output**:
   - Replace your `Unit ID` (e.g. `Unit ID=xxxxxxxx`)
   - Replace any Windows username in file paths (e.g. `C:\Users\<user>\...`)
3. Open a **Mouse Support Request** issue with the sanitized probe output (especially `raw`, `PID`, `HID++ version`, `profile_format_id`, `sector_size`, and `features`).

## Pull Request Guidelines

- Keep `cargo clippy --all-targets -- -D warnings` completely clean.
- Add unit tests for any new HID++ parsers, profile format encoders, or UI state logic.
- Never hardcode personal paths, serial numbers, or credentials.
- Never bypass CRC16 verification, Left-Click safety guards, or profile format checks when writing to onboard flash.
- Keep user-facing UI copy plain, clear, and free of raw hex/protocol jargon (place low-level hex diagnostics inside the collapsed technical drawer).
