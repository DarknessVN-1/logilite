use logilite::config::Language;
use logilite::device::HidppDevice;
use logilite::profile::{report_rate_hz, REPORT_RATES_HZ};

fn main() {
    println!("=== LogiLite Hardware Probe (Read-Only) ===");
    match HidppDevice::connect() {
        Ok(mut dev) => match dev.read_full_snapshot() {
            Ok(snap) => {
                println!(
                    "Model: {} (raw='{}', Unit ID={}, FW={})",
                    snap.display_name, snap.raw_name, snap.unit_id, snap.fw_label
                );
                println!(
                    "Transport: {} (PID 0x{:04X}, DevIdx=0x{:02X}, HID++ v{}.{}, {} features)",
                    if snap.is_wired {
                        "USB Wired"
                    } else {
                        "LIGHTSPEED Wireless"
                    },
                    snap.transport_pid,
                    snap.dev_idx,
                    snap.protocol_major,
                    snap.protocol_minor,
                    snap.feature_count
                );
                if let Some(bat) = snap.battery {
                    println!(
                        "Battery: {}% ({})",
                        bat.percent,
                        bat.charging.label(Language::En)
                    );
                } else {
                    println!("Battery: N/A");
                }
                let wl_rates: Vec<String> = REPORT_RATES_HZ
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| (snap.supported_wireless_rate_mask & (1 << i)) != 0)
                    .map(|(_, hz)| format!("{}Hz", hz))
                    .collect();
                let wired_rates: Vec<String> = REPORT_RATES_HZ
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| (snap.supported_wired_rate_mask & (1 << i)) != 0)
                    .map(|(_, hz)| format!("{}Hz", hz))
                    .collect();
                println!(
                    "Supported Wireless Rates: [{}] | Supported Wired Rates: [{}] | Active Live Rate: {}Hz",
                    wl_rates.join(", "),
                    wired_rates.join(", "),
                    report_rate_hz(snap.live_report_rate_idx)
                );
                println!(
                    "DPI Step Ranges parsed: {} tiers (min={}, max={})",
                    snap.dpi_ranges.len(),
                    snap.dpi_ranges.first().map(|r| r.min).unwrap_or(0),
                    snap.dpi_ranges.last().map(|r| r.max).unwrap_or(0)
                );
                if let Some((s0, s1)) = snap.mode_status_raw {
                    let (c0, c1) = snap.mode_config_raw.unwrap_or((0, 0));
                    println!(
                        "Gaming Surface Mode (0x8090): {:?} [raw status=({:02X}, {:02X}) cfg=({:02X}, {:02X})]",
                        snap.surface_mode, s0, s1, c0, c1
                    );
                    println!(
                        "LIGHTFORCE Switch Mode (0x8090): {:?}",
                        snap.lightforce_mode
                    );
                }
                if snap.supports_bhop {
                    println!(
                        "Scroll BHOP Filter (0x80E0): live={:?}",
                        snap.live_bhop_timeout_ms
                    );
                }
                if let Some(desc) = snap.onboard_desc {
                    println!(
                        "Onboard 0x8100: format=0x{:02X}, profiles={}, buttons={}, sector_size={}B, mode={}, active_slot={}, active_dpi_idx={}",
                        desc.profile_format_id,
                        desc.profile_count,
                        desc.button_count,
                        desc.sector_size,
                        if snap.onboard_mode { "ONBOARD" } else { "HOST" },
                        snap.active_profile_slot,
                        snap.active_dpi_idx
                    );
                }
                println!("Sector CRCs:");
                for (sec, crc, ok) in &snap.sector_crcs {
                    println!(
                        "  SEC 0x{:04X}: CRC=0x{:04X} [{}]",
                        sec,
                        crc,
                        if *ok { "VALID" } else { "INVALID" }
                    );
                }
                for p in &snap.profiles {
                    let stages: Vec<String> = p
                        .stages
                        .iter()
                        .filter(|s| s.enabled)
                        .map(|s| format!("{}x{}({})", s.dpi_x, s.dpi_y, s.lod.as_byte()))
                        .collect();
                    println!(
                        "  Profile {}: wireless={}Hz wired={}Hz default_idx={} bhop={:?} stages=[{}]",
                        p.slot,
                        report_rate_hz(p.wireless_rate_idx),
                        report_rate_hz(p.wired_rate_idx),
                        p.default_dpi_idx,
                        p.bhop_timeout_ms,
                        stages.join(", ")
                    );
                }
                if let Some(bp) = &snap.factory_backup_path {
                    println!("Factory Backup: {}", bp.display());
                }
            }
            Err(e) => {
                eprintln!("ERROR reading snapshot: {}", e.message(Language::En));
                std::process::exit(1);
            }
        },
        Err(e) => {
            eprintln!("ERROR connecting: {}", e.message(Language::En));
            std::process::exit(1);
        }
    }
}
