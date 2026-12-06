# Security & Hardware Safety Policy

## Privacy & Zero Telemetry

LogiLite is designed to operate 100% locally:

- **Zero network requests**: LogiLite makes no outbound HTTP/HTTPS/DNS connections and includes no analytics, crash-upload, or auto-updater telemetry.
- **No administrator privileges required**: Communicates directly with Logitech HID++ 2.0 endpoints (`VID 0x046D`, vendor usage page `>= 0xFF00`) via standard Win32 `CreateFileW` overlapped I/O.
- **No background Windows Services**: Runs strictly as a user-space process. Closing the app completely exits with 0 MB resident footprint.

## Onboard Flash Safety Guarantees

Writing to a mouse's onboard flash memory carries inherent risk if byte layouts do not match firmware expectations. LogiLite enforces multiple safeguards:

1. **Profile Format Guard**: Onboard profile writes (`0x8100`) are strictly gated to verified Profile Format `0x07` devices. Incompatible legacy formats stay read-only to prevent memory corruption.
2. **Automatic Immutable Factory Backup**: On first connection, raw directory (`0x0000`), profile sectors (`0x0001..0x0005`), and factory ROM (`0x0101`) are backed up once to `%APPDATA%\LogiLite\backups\` and never overwritten.
3. **Byte-Preserving Encoding & CRC16-CCITT Read-Back Verification**: Unknown calibration tail bytes in each 255-byte sector are preserved verbatim, identical sectors are skipped to save flash cycles, and every written sector is read back and CRC16-verified.
4. **Left-Click Safety Guard**: Refuses to save any profile that leaves no physical button bound to Primary Left Click.

## Reporting a Vulnerability or Hardware Safety Issue

If you discover a security issue or a protocol bug that could cause unsafe flash writes on a Logitech device:

- **Do not** post personal serial numbers, full Windows paths containing your username, or raw exploit details publicly.
- Open a private security advisory via GitHub's **Security -> Advisories -> Report a vulnerability** tab (if enabled on the repository) or open an issue with sanitized `logilite-probe` output (with `Unit ID` redacted).
