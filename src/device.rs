use crate::config::{self, Language};
use crate::hid_transport::{HidTransport, HidppError, WaitOutcome};
use crate::profile::{
    hero2_default_dpi_ranges, parse_dpi_ranges, verify_sector_crc, DpiRange, LightforceMode,
    OnboardProfile, ProfileDirectory, SurfaceMode, DEFAULT_SECTOR_SIZE,
};
use crate::win32::{
    self, CloseHandle, CreateEventW, SetEvent, WaitForSingleObject, HANDLE, INVALID_HANDLE_VALUE,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub const FEAT_ROOT: u16 = 0x0000;
pub const FEAT_FEATURE_SET: u16 = 0x0001;
pub const FEAT_DEVICE_FW_VERSION: u16 = 0x0003;
pub const FEAT_DEVICE_NAME: u16 = 0x0005;
pub const FEAT_BATTERY_LEGACY: u16 = 0x1000;
pub const FEAT_UNIFIED_BATTERY: u16 = 0x1004;
pub const FEAT_WIRELESS_DEVICE_STATUS: u16 = 0x1D4B;
pub const FEAT_ANALOG_BUTTONS: u16 = 0x1B0C;
pub const FEAT_ADJUSTABLE_DPI: u16 = 0x2201;
pub const FEAT_EXTENDED_ADJUSTABLE_DPI: u16 = 0x2202;
pub const FEAT_REPORT_RATE_LEGACY: u16 = 0x8060;
pub const FEAT_EXTENDED_REPORT_RATE: u16 = 0x8061;
pub const FEAT_MODE_STATUS: u16 = 0x8090;
pub const FEAT_BUNNY_HOPPING: u16 = 0x80E0;
pub const FEAT_ONBOARD_PROFILES: u16 = 0x8100;
pub const SUPPORTED_WRITE_PROFILE_FORMAT: u8 = 0x07;

#[derive(Debug, Clone, Copy)]
pub struct FeatureEntry {
    pub index: u8,
    pub flags: u8,
    pub version: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargingState {
    Discharging,
    Recharging,
    AlmostFull,
    Full,
    SlowRecharge,
    InvalidBattery,
    ThermalError,
    Unknown(u8),
}

impl ChargingState {
    pub fn from_unified_byte(b: u8) -> Self {
        match b {
            0 => Self::Discharging,
            1 => Self::Recharging,
            2 => Self::AlmostFull,
            3 => Self::Full,
            4 => Self::SlowRecharge,
            5 => Self::InvalidBattery,
            6 => Self::ThermalError,
            other => Self::Unknown(other),
        }
    }

    pub fn is_charging(self) -> bool {
        matches!(
            self,
            Self::Recharging | Self::AlmostFull | Self::SlowRecharge
        )
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Discharging => lang.pick("Đang dùng pin", "On Battery"),
            Self::Recharging => lang.pick("Đang sạc", "Charging"),
            Self::AlmostFull => lang.pick("Sắp đầy", "Almost Full"),
            Self::Full => lang.pick("Pin đầy", "Full"),
            Self::SlowRecharge => lang.pick("Sạc chậm", "Slow Charging"),
            Self::InvalidBattery => lang.pick("Lỗi pin", "Battery Error"),
            Self::ThermalError => lang.pick("Quá nhiệt", "Thermal Error"),
            Self::Unknown(_) => lang.pick("Không rõ", "Unknown"),
        }
    }

    pub fn label_vi(self) -> &'static str {
        self.label(Language::Vi)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryInfo {
    pub percent: u8,
    pub level_flags: u8,
    pub charging: ChargingState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HidppNotification {
    Battery(BatteryInfo),
    LinkConnected,
    LinkDisconnected,
    ActiveProfileChanged(u8),
    ActiveDpiStageChanged(u8),
}

/// Maps HID++ `0x1004` UnifiedBattery payload (`raw_pct`, `level_flags`) to a `0..=100` percentage.
pub fn unified_battery_percent(raw_pct: u8, level_flags: u8) -> u8 {
    if raw_pct > 0 {
        raw_pct.min(100)
    } else {
        match level_flags {
            8 => 90,
            4 => 50,
            2 => 20,
            1 => 5,
            _ => 0,
        }
    }
}

/// Pure parser for unsolicited HID++ 1.0/2.0 device broadcasts.
pub fn parse_hidpp_notification(
    frame: &[u8; 20],
    dev_idx: u8,
    unified_battery_idx: Option<u8>,
    legacy_battery_idx: Option<u8>,
    wireless_status_idx: Option<u8>,
    onboard_profiles_idx: Option<u8>,
) -> Option<HidppNotification> {
    if !matches!(frame[0], 0x10 | 0x11) || (frame[1] != dev_idx && frame[1] != (dev_idx ^ 0xFF)) {
        return None;
    }

    // HID++ 1.0 receiver link notifications
    if frame[2] == 0x40 && frame[3] == 0x02 {
        return Some(HidppNotification::LinkDisconnected);
    }
    if frame[2] == 0x41 {
        return if (frame[4] & 0x40) == 0 {
            Some(HidppNotification::LinkConnected)
        } else {
            Some(HidppNotification::LinkDisconnected)
        };
    }

    // HID++ 2.0 unsolicited events always carry software ID 0 in the low nibble of byte 3.
    if (frame[3] & 0x0F) != 0 {
        return None;
    }

    let feat_idx = frame[2];
    let event_id = frame[3] >> 4;

    if Some(feat_idx) == unified_battery_idx && event_id == 0 {
        let raw_pct = frame[4];
        let level_flags = frame[5];
        let charging = ChargingState::from_unified_byte(frame[6]);
        if raw_pct == 0 && level_flags == 0 && charging == ChargingState::Discharging {
            return None;
        }
        return Some(HidppNotification::Battery(BatteryInfo {
            percent: unified_battery_percent(raw_pct, level_flags),
            level_flags,
            charging,
        }));
    }

    if Some(feat_idx) == legacy_battery_idx && event_id == 0 {
        let percent = frame[4].min(100);
        let level_flags = frame[5];
        let charging = ChargingState::from_unified_byte(frame[6]);
        if percent == 0 && level_flags == 0 && charging == ChargingState::Discharging {
            return None;
        }
        return Some(HidppNotification::Battery(BatteryInfo {
            percent,
            level_flags,
            charging,
        }));
    }

    if Some(feat_idx) == wireless_status_idx && event_id == 0 {
        return if (frame[4] & 0x40) == 0 {
            Some(HidppNotification::LinkConnected)
        } else {
            Some(HidppNotification::LinkDisconnected)
        };
    }

    if Some(feat_idx) == onboard_profiles_idx {
        if event_id == 0 {
            let page = u16::from_be_bytes([frame[4], frame[5]]);
            if (1..=5).contains(&page) {
                return Some(HidppNotification::ActiveProfileChanged(page as u8));
            }
        } else if event_id == 1 && frame[4] <= 4 {
            return Some(HidppNotification::ActiveDpiStageChanged(frame[4]));
        }
    }

    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnboardDesc {
    pub memory_model_id: u8,
    pub profile_format_id: u8,
    pub macro_format_id: u8,
    pub profile_count: u8,
    pub profile_count_oob: u8,
    pub button_count: u8,
    pub sector_count: u8,
    pub sector_size: usize,
}

#[derive(Debug, Clone)]
pub struct DeviceSnapshot {
    pub connected: bool,
    pub is_sleeping: bool,
    pub is_wired: bool,
    pub transport_pid: u16,
    pub dev_idx: u8,
    pub protocol_major: u8,
    pub protocol_minor: u8,
    pub raw_name: String,
    pub display_name: String,
    pub unit_id: String,
    pub wireless_pid: u16,
    pub wired_pid: u16,
    pub fw_label: String,
    pub battery: Option<BatteryInfo>,
    pub supported_wireless_rate_mask: u16,
    pub supported_wired_rate_mask: u16,
    pub live_report_rate_idx: u8,
    pub dpi_ranges: Vec<DpiRange>,
    pub onboard_desc: Option<OnboardDesc>,
    pub onboard_mode: bool, // true = Onboard Memory (1), false = Host Mode (2)
    pub active_profile_slot: u8, // 1..=5
    pub active_dpi_idx: u8, // 0..=4
    pub directory: Option<ProfileDirectory>,
    pub profiles: Vec<OnboardProfile>,
    pub rom_profile_raw: Option<Vec<u8>>,
    pub surface_mode: Option<SurfaceMode>,
    pub lightforce_mode: Option<LightforceMode>,
    pub mode_status_raw: Option<(u8, u8)>,
    pub mode_config_raw: Option<(u8, u8)>,
    pub supports_bhop: bool,
    pub live_bhop_timeout_ms: Option<u16>,
    pub sector_crcs: Vec<(u16, u16, bool)>,
    pub factory_backup_path: Option<PathBuf>,
    pub feature_count: usize,
}

impl DeviceSnapshot {
    pub fn default_for_lang(lang: Language) -> Self {
        Self {
            connected: false,
            is_sleeping: false,
            is_wired: false,
            transport_pid: 0,
            dev_idx: 1,
            protocol_major: 0,
            protocol_minor: 0,
            raw_name: String::new(),
            display_name: lang
                .pick("Chưa kết nối chuột Logitech", "No Logitech mouse connected")
                .into(),
            unit_id: String::new(),
            wireless_pid: 0,
            wired_pid: 0,
            fw_label: String::new(),
            battery: None,
            supported_wireless_rate_mask: 0x007F,
            supported_wired_rate_mask: 0x000F,
            live_report_rate_idx: 3,
            dpi_ranges: hero2_default_dpi_ranges(),
            onboard_desc: None,
            onboard_mode: true,
            active_profile_slot: 1,
            active_dpi_idx: 0,
            directory: None,
            profiles: Vec::new(),
            rom_profile_raw: None,
            surface_mode: None,
            lightforce_mode: None,
            mode_status_raw: None,
            mode_config_raw: None,
            supports_bhop: false,
            live_bhop_timeout_ms: None,
            sector_crcs: Vec::new(),
            factory_backup_path: None,
            feature_count: 0,
        }
    }
}

impl Default for DeviceSnapshot {
    fn default() -> Self {
        Self::default_for_lang(Language::Vi)
    }
}

pub fn friendly_model_name(raw_name: &str, wired_pid: u16, wireless_pid: u16) -> String {
    match wired_pid {
        0xC09B => "Logitech G PRO X SUPERLIGHT 2".into(),
        0xC09D | 0xC09F => "Logitech G PRO X SUPERLIGHT 2 DEX".into(),
        0xC094 => "Logitech G PRO X SUPERLIGHT".into(),
        0xC095 | 0xC096 => "Logitech G502 X LIGHTSPEED".into(),
        0xC088 => "Logitech G PRO Wireless".into(),
        _ => match wireless_pid {
            0x40A9 => "Logitech G PRO X SUPERLIGHT 2".into(),
            0x4093 => "Logitech G PRO X SUPERLIGHT".into(),
            _ => {
                if raw_name.trim().is_empty() {
                    "Logitech G Mouse".into()
                } else {
                    format!("Logitech {}", raw_name.trim())
                }
            }
        },
    }
}

pub struct HidppDevice {
    transport: HidTransport,
    dev_idx: u8,
    protocol_major: u8,
    protocol_minor: u8,
    features: HashMap<u16, FeatureEntry>,
    pending_notifications: Vec<HidppNotification>,
    cached_rom_raw: Option<Vec<u8>>,
}

impl HidppDevice {
    pub fn connect() -> Result<Self, HidppError> {
        let candidates = HidTransport::enumerate_logitech_long_channels();
        if candidates.is_empty() {
            return Err(HidppError::NoDeviceFound);
        }

        let mut saw_sleeping = false;

        for cand in candidates {
            let mut transport = match HidTransport::open(&cand) {
                Ok(t) => t,
                Err(_) => continue,
            };

            let indices: &[u8] = if cand.is_receiver {
                &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06]
            } else {
                &[0xFF, 0x00, 0x01]
            };

            for &dev_idx in indices {
                let ping_ms = if dev_idx == 0x01 || dev_idx == 0xFF {
                    300
                } else {
                    150
                };
                match transport.request(dev_idx, 0x00, 1, &[0x00, 0x00, 0x55], ping_ms) {
                    Ok(resp) if resp[4] >= 2 => {
                        let major = resp[4];
                        let minor = resp[5];
                        let mut dev = Self {
                            transport,
                            dev_idx,
                            protocol_major: major,
                            protocol_minor: minor,
                            features: HashMap::new(),
                            pending_notifications: Vec::new(),
                            cached_rom_raw: None,
                        };
                        dev.discover_features()?;
                        return Ok(dev);
                    }
                    Err(HidppError::DeviceSleeping | HidppError::Timeout) => {
                        saw_sleeping = true;
                    }
                    _ => {}
                }
            }
        }

        if saw_sleeping {
            Err(HidppError::DeviceSleeping)
        } else {
            Err(HidppError::NoDeviceFound)
        }
    }

    pub fn is_receiver(&self) -> bool {
        self.transport.is_receiver
    }

    pub fn transport_pid(&self) -> u16 {
        self.transport.pid
    }

    pub fn wait_event_or_report(&self, cmd_event: HANDLE, timeout_ms: u32) -> WaitOutcome {
        self.transport.wait_event_or_report(cmd_event, timeout_ms)
    }

    pub fn parse_notification(&self, frame: &[u8; 20]) -> Option<HidppNotification> {
        parse_hidpp_notification(
            frame,
            self.dev_idx,
            self.feature_index(FEAT_UNIFIED_BATTERY),
            self.feature_index(FEAT_BATTERY_LEGACY),
            self.feature_index(FEAT_WIRELESS_DEVICE_STATUS),
            self.feature_index(FEAT_ONBOARD_PROFILES),
        )
    }

    pub fn take_pending_notifications(&mut self) -> Vec<HidppNotification> {
        std::mem::take(&mut self.pending_notifications)
    }

    fn discover_features(&mut self) -> Result<(), HidppError> {
        self.features.clear();
        self.features.insert(
            FEAT_ROOT,
            FeatureEntry {
                index: 0,
                flags: 0,
                version: 0,
            },
        );
        let fs_resp = self
            .transport
            .request(self.dev_idx, 0x00, 0, &[0x00, 0x01], 600)?;
        let fs_idx = fs_resp[4];
        if fs_idx == 0 {
            return Ok(());
        }
        let cnt_resp = self.transport.request(self.dev_idx, fs_idx, 0, &[], 600)?;
        let count = cnt_resp[4] as usize;
        for i in 0..=count {
            if let Ok(fr) = self
                .transport
                .request(self.dev_idx, fs_idx, 1, &[i as u8], 600)
            {
                let fid = u16::from_be_bytes([fr[4], fr[5]]);
                self.features.insert(
                    fid,
                    FeatureEntry {
                        index: i as u8,
                        flags: fr[6],
                        version: fr[7],
                    },
                );
            }
        }
        if count > 0 && self.features.len() <= 1 {
            return Err(HidppError::DeviceSleeping);
        }
        Ok(())
    }

    pub fn feature_index(&self, fid: u16) -> Option<u8> {
        self.features.get(&fid).map(|e| e.index)
    }

    fn req_feat(
        &mut self,
        fid: u16,
        func_id: u8,
        params: &[u8],
        timeout_ms: u64,
    ) -> Result<[u8; 20], HidppError> {
        let idx = self
            .feature_index(fid)
            .ok_or(HidppError::ProtocolError(0x06))?;
        let mut raw_unsolicited = Vec::new();
        let res = self.transport.request_collecting(
            self.dev_idx,
            idx,
            func_id,
            params,
            timeout_ms,
            &mut raw_unsolicited,
        );
        for pkt in raw_unsolicited {
            if let Some(notif) = self.parse_notification(&pkt) {
                self.pending_notifications.push(notif);
            }
        }
        res
    }

    pub fn read_device_name(&mut self) -> String {
        let Ok(len_resp) = self.req_feat(FEAT_DEVICE_NAME, 0, &[], 600) else {
            return String::new();
        };
        let total = len_resp[4] as usize;
        let mut bytes = Vec::with_capacity(total);
        while bytes.len() < total {
            let off = bytes.len() as u8;
            let Ok(chunk) = self.req_feat(FEAT_DEVICE_NAME, 1, &[off], 600) else {
                break;
            };
            let take = (total - bytes.len()).min(16);
            bytes.extend_from_slice(&chunk[4..4 + take]);
        }
        String::from_utf8_lossy(&bytes)
            .trim_end_matches('\0')
            .to_string()
    }

    pub fn read_fw_info(&mut self) -> (String, u16, u16, String) {
        let mut unit_id = String::new();
        let mut wireless_pid = 0u16;
        let mut wired_pid = 0u16;
        let mut fw_label = String::new();

        if let Ok(r0) = self.req_feat(FEAT_DEVICE_FW_VERSION, 0, &[], 600) {
            let entity_count = r0[4];
            unit_id = format!("{:02x}{:02x}{:02x}{:02x}", r0[5], r0[6], r0[7], r0[8]);
            wireless_pid = u16::from_be_bytes([r0[11], r0[12]]);
            wired_pid = u16::from_be_bytes([r0[13], r0[14]]);
            for ent in 0..entity_count.min(4) {
                if let Ok(r1) = self.req_feat(FEAT_DEVICE_FW_VERSION, 1, &[ent], 600) {
                    let etype = r1[4] & 0x0F;
                    let prefix = String::from_utf8_lossy(&r1[5..8])
                        .trim_matches('\0')
                        .to_string();
                    let major = r1[8];
                    let minor = r1[9];
                    let build = u16::from_be_bytes([r1[10], r1[11]]);
                    if etype == 0 || fw_label.is_empty() {
                        fw_label = format!("{} {:02x}.{:02x}.{:04x}", prefix, major, minor, build);
                        if etype == 0 {
                            break;
                        }
                    }
                }
            }
        }
        (unit_id, wireless_pid, wired_pid, fw_label)
    }

    pub fn read_battery(&mut self) -> Result<BatteryInfo, HidppError> {
        for attempt in 0..2 {
            let bat = self.read_battery_once()?;
            let wake_glitch = bat.percent == 0
                && bat.level_flags == 0
                && bat.charging == ChargingState::Discharging;
            if !wake_glitch || attempt == 1 {
                return Ok(bat);
            }
            thread::sleep(Duration::from_millis(120));
        }
        self.read_battery_once()
    }

    fn read_battery_once(&mut self) -> Result<BatteryInfo, HidppError> {
        if self.feature_index(FEAT_UNIFIED_BATTERY).is_some() {
            let r = self.req_feat(FEAT_UNIFIED_BATTERY, 1, &[], 600)?;
            return Ok(BatteryInfo {
                percent: unified_battery_percent(r[4], r[5]),
                level_flags: r[5],
                charging: ChargingState::from_unified_byte(r[6]),
            });
        }
        if self.feature_index(FEAT_BATTERY_LEGACY).is_some() {
            let r = self.req_feat(FEAT_BATTERY_LEGACY, 0, &[], 600)?;
            return Ok(BatteryInfo {
                percent: r[4].min(100),
                level_flags: r[5],
                charging: ChargingState::from_unified_byte(r[6]),
            });
        }
        Err(HidppError::ProtocolError(0x06))
    }

    pub fn read_dpi_ranges(&mut self) -> Vec<DpiRange> {
        if self.feature_index(FEAT_EXTENDED_ADJUSTABLE_DPI).is_some() {
            let mut stream = Vec::new();
            for chunk_idx in 0..8u8 {
                let Ok(r) = self.req_feat(
                    FEAT_EXTENDED_ADJUSTABLE_DPI,
                    2,
                    &[0x00, 0x00, chunk_idx],
                    600,
                ) else {
                    break;
                };
                // Bytes [7..20] are the 13 payload bytes of the stream after [sensor, axis, chunk_idx]
                stream.extend_from_slice(&r[7..20]);
                // Check if stream already hit a 0x0000 terminator aligned on 2-byte boundary
                if stream.len() >= 4
                    && stream
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .any(|&[a, b]| a == 0 && b == 0)
                {
                    break;
                }
            }
            return parse_dpi_ranges(&stream);
        }
        if self.feature_index(FEAT_ADJUSTABLE_DPI).is_some() {
            if let Ok(r) = self.req_feat(FEAT_ADJUSTABLE_DPI, 1, &[0x00], 600) {
                return parse_dpi_ranges(&r[5..19]);
            }
        }
        hero2_default_dpi_ranges()
    }

    pub fn read_report_rate_info(&mut self) -> (u16, u16, u8) {
        if self.feature_index(FEAT_EXTENDED_REPORT_RATE).is_some() {
            // ConnectionType: 0x00 = Wired, 0x01 = GamingWireless
            let wired_mask = self
                .req_feat(FEAT_EXTENDED_REPORT_RATE, 0, &[0x00], 600)
                .map(|r| u16::from_be_bytes([r[4], r[5]]))
                .ok()
                .filter(|&m| m != 0)
                .unwrap_or(0x000F);
            let wireless_mask = self
                .req_feat(FEAT_EXTENDED_REPORT_RATE, 0, &[0x01], 600)
                .or_else(|_| self.req_feat(FEAT_EXTENDED_REPORT_RATE, 1, &[], 600))
                .map(|r| u16::from_be_bytes([r[4], r[5]]))
                .ok()
                .filter(|&m| m != 0)
                .unwrap_or(0x007F);
            let conn_type = if self.transport.is_receiver {
                0x01
            } else {
                0x00
            };
            let current = self
                .req_feat(FEAT_EXTENDED_REPORT_RATE, 2, &[conn_type], 600)
                .map(|r| r[4].min(6))
                .unwrap_or(3);
            return (wireless_mask, wired_mask, current);
        }
        if self.feature_index(FEAT_REPORT_RATE_LEGACY).is_some() {
            let current_ms = self
                .req_feat(FEAT_REPORT_RATE_LEGACY, 1, &[], 600)
                .map(|r| r[4])
                .unwrap_or(1);
            let idx = match current_ms {
                8 => 0,
                4 => 1,
                2 => 2,
                _ => 3,
            };
            return (0x000F, 0x000F, idx);
        }
        (0x007F, 0x000F, 3)
    }

    pub fn read_mode_status(&mut self) -> Option<(u8, u8)> {
        self.feature_index(FEAT_MODE_STATUS)?;
        self.req_feat(FEAT_MODE_STATUS, 0, &[], 600)
            .ok()
            .map(|r| (r[4], r[5]))
    }

    pub fn read_mode_config(&mut self) -> Option<(u8, u8)> {
        self.feature_index(FEAT_MODE_STATUS)?;
        self.req_feat(FEAT_MODE_STATUS, 2, &[], 600)
            .ok()
            .map(|r| (r[4], r[5]))
    }

    /// Updates Gaming Surface Mode via `0x8090` (`status1` bits `1..=2`, mask `0x06`: `0x00=Auto, 0x02=On, 0x04=Off`)
    /// while preserving LIGHTFORCE bit `0` and upper bits, then verifies read-back from hardware.
    pub fn set_surface_mode(
        &mut self,
        mode: SurfaceMode,
    ) -> Result<(SurfaceMode, (u8, u8)), HidppError> {
        self.set_surface_mode_lang(mode, Language::Vi)
    }

    /// Localized variant of [`Self::set_surface_mode`].
    pub fn set_surface_mode_lang(
        &mut self,
        mode: SurfaceMode,
        lang: Language,
    ) -> Result<(SurfaceMode, (u8, u8)), HidppError> {
        let cfg = self.read_mode_config().unwrap_or((0x00, 0x00));
        if (cfg.1 & 0x08) == 0 {
            return Err(HidppError::IoError(
                lang.pick(
                    "Chuột này không hỗ trợ chế độ bề mặt di chuột (Gaming Surface Mode)",
                    "This mouse does not support Gaming Surface Mode",
                )
                .into(),
            ));
        }
        let cur_s1 = self.read_mode_status().map(|(_, s1)| s1).unwrap_or(0x00);
        let new_s1 = mode.apply_to_status1(cur_s1);
        let params = [0x00, new_s1, 0x00, SurfaceMode::STATUS1_MASK];
        self.req_feat(FEAT_MODE_STATUS, 1, &params, 800)?;
        let r = self.req_feat(FEAT_MODE_STATUS, 0, &[], 600)?;
        let status = (r[4], r[5]);
        let actual = SurfaceMode::from_status1(status.1);
        if actual != Some(mode) {
            return Err(HidppError::IoError(match lang {
                Language::Vi => format!(
                    "Phần cứng chưa xác nhận chế độ '{}' (phản hồi: {:02X} {:02X})",
                    mode.label(lang),
                    status.0,
                    status.1
                ),
                Language::En => format!(
                    "Hardware did not confirm surface mode '{}' (reply: {:02X} {:02X})",
                    mode.label(lang),
                    status.0,
                    status.1
                ),
            }));
        }
        Ok((mode, status))
    }

    /// Updates LIGHTFORCE Switch Mode via `0x8090` (`status1` bit `0`, mask `0x01`: `0=Optical Only, 1=Hybrid`)
    /// while preserving Gaming Surface Mode bits (`1..=2`) and upper bits, then verifies read-back.
    pub fn set_lightforce_mode(
        &mut self,
        mode: LightforceMode,
    ) -> Result<(LightforceMode, (u8, u8)), HidppError> {
        self.set_lightforce_mode_lang(mode, Language::Vi)
    }

    /// Localized variant of [`Self::set_lightforce_mode`].
    pub fn set_lightforce_mode_lang(
        &mut self,
        mode: LightforceMode,
        lang: Language,
    ) -> Result<(LightforceMode, (u8, u8)), HidppError> {
        if self.feature_index(FEAT_ANALOG_BUTTONS).is_some() {
            return Err(HidppError::IoError(
                lang.pick(
                    "Chuột này dùng nút cảm ứng từ HITS, không có công tắc quang-cơ LIGHTFORCE",
                    "This mouse uses HITS analog switches rather than LIGHTFORCE optical-mechanical switches",
                )
                .into(),
            ));
        }
        let cfg = self.read_mode_config().unwrap_or((0x00, 0x00));
        if (cfg.1 & 0x04) == 0 {
            return Err(HidppError::IoError(
                lang.pick(
                    "Chuột này không hỗ trợ chuyển chế độ công tắc LIGHTFORCE",
                    "This mouse does not support LIGHTFORCE switch mode switching",
                )
                .into(),
            ));
        }
        let cur_s1 = self.read_mode_status().map(|(_, s1)| s1).unwrap_or(0x00);
        let new_s1 = mode.apply_to_status1(cur_s1);
        let params = [0x00, new_s1, 0x00, LightforceMode::STATUS1_MASK];
        self.req_feat(FEAT_MODE_STATUS, 1, &params, 800)?;
        let r = self.req_feat(FEAT_MODE_STATUS, 0, &[], 600)?;
        let status = (r[4], r[5]);
        let actual = LightforceMode::from_status1(status.1);
        if actual != mode {
            return Err(HidppError::IoError(match lang {
                Language::Vi => format!(
                    "Phần cứng chưa xác nhận chế độ công tắc '{}' (phản hồi: {:02X} {:02X})",
                    mode.label(lang),
                    status.0,
                    status.1
                ),
                Language::En => format!(
                    "Hardware did not confirm switch mode '{}' (reply: {:02X} {:02X})",
                    mode.label(lang),
                    status.0,
                    status.1
                ),
            }));
        }
        Ok((mode, status))
    }

    /// Reads live BHOP scroll-wheel filter state via `0x80E0 fn 1`.
    /// Returns `None` if feature `0x80E0` is unsupported, `Some(None)` if off/unset,
    /// or `Some(Some(ms))` for active timeout in milliseconds.
    pub fn read_bunny_hopping(&mut self) -> Option<Option<u16>> {
        self.feature_index(FEAT_BUNNY_HOPPING)?;
        let r = self.req_feat(FEAT_BUNNY_HOPPING, 1, &[], 600).ok()?;
        let units = r[4];
        if matches!(units, 0x00 | 0xFF) {
            Some(None)
        } else {
            Some(Some((units as u16) * 10))
        }
    }

    /// Sets live BHOP scroll-wheel filter timeout via `0x80E0 fn 2` (active in Host mode;
    /// for Onboard mode the value is persisted in Profile Format `0x07` byte 37).
    pub fn set_bunny_hopping_live(
        &mut self,
        timeout_ms: Option<u16>,
    ) -> Result<Option<u16>, HidppError> {
        let units: u8 = match timeout_ms {
            None => 0,
            Some(ms) => {
                let snapped = ((ms.clamp(100, 1000) + 50) / 100) * 100;
                (snapped / 10) as u8
            }
        };
        self.req_feat(FEAT_BUNNY_HOPPING, 2, &[units], 800)?;
        let readback = self.read_bunny_hopping().unwrap_or(None);
        Ok(readback)
    }

    pub fn read_onboard_desc(&mut self) -> Result<OnboardDesc, HidppError> {
        let r = self.req_feat(FEAT_ONBOARD_PROFILES, 0, &[], 800)?;
        let sector_size = u16::from_be_bytes([r[11], r[12]]) as usize;
        Ok(OnboardDesc {
            memory_model_id: r[4],
            profile_format_id: r[5],
            macro_format_id: r[6],
            profile_count: r[7],
            profile_count_oob: r[8],
            button_count: r[9],
            sector_count: r[10],
            sector_size: if sector_size >= 64 {
                sector_size
            } else {
                DEFAULT_SECTOR_SIZE
            },
        })
    }

    pub fn get_onboard_mode(&mut self) -> Result<bool, HidppError> {
        let r = self.req_feat(FEAT_ONBOARD_PROFILES, 2, &[], 600)?;
        Ok(r[4] == 1)
    }

    pub fn set_onboard_mode(&mut self, onboard: bool) -> Result<(), HidppError> {
        let mode = if onboard { 1u8 } else { 2u8 };
        self.req_feat(FEAT_ONBOARD_PROFILES, 1, &[mode], 1000)?;
        Ok(())
    }

    pub fn get_current_profile(&mut self) -> Result<u8, HidppError> {
        let r = self.req_feat(FEAT_ONBOARD_PROFILES, 4, &[], 600)?;
        let page = u16::from_be_bytes([r[4], r[5]]);
        Ok((page & 0xFF).clamp(1, 5) as u8)
    }

    pub fn set_current_profile(&mut self, slot: u8) -> Result<(), HidppError> {
        let s = slot.clamp(1, 5);
        self.req_feat(FEAT_ONBOARD_PROFILES, 3, &[0x00, s], 1000)?;
        Ok(())
    }

    pub fn get_current_dpi_index(&mut self) -> Result<u8, HidppError> {
        let r = self.req_feat(FEAT_ONBOARD_PROFILES, 11, &[], 600)?;
        Ok(r[4].min(4))
    }

    pub fn set_current_dpi_index(&mut self, idx: u8) -> Result<(), HidppError> {
        self.req_feat(FEAT_ONBOARD_PROFILES, 12, &[idx.min(4)], 800)?;
        Ok(())
    }

    pub fn read_sector(&mut self, sector: u16, sector_size: usize) -> Result<Vec<u8>, HidppError> {
        let mut buf = vec![0u8; sector_size];
        let mut off = 0usize;
        while off < sector_size {
            let read_off = if off + 16 > sector_size {
                sector_size - 16
            } else {
                off
            };
            let params = [
                (sector >> 8) as u8,
                (sector & 0xFF) as u8,
                (read_off >> 8) as u8,
                (read_off & 0xFF) as u8,
            ];
            let r = self.req_feat(FEAT_ONBOARD_PROFILES, 5, &params, 1000)?;
            buf[read_off..read_off + 16].copy_from_slice(&r[4..20]);
            if read_off + 16 >= sector_size {
                break;
            }
            off += 16;
        }
        Ok(buf)
    }

    /// Writes a full sector via `0x8100` (`f6` startWrite, `f7` writeData chunks, `f8` endWrite)
    /// and verifies read-back + CRC16. Skips flash write if contents are already identical.
    pub fn write_sector_verified(&mut self, sector: u16, data: &[u8]) -> Result<bool, HidppError> {
        self.write_sector_verified_lang(sector, data, Language::Vi)
    }

    /// Localized variant of [`Self::write_sector_verified`].
    pub fn write_sector_verified_lang(
        &mut self,
        sector: u16,
        data: &[u8],
        lang: Language,
    ) -> Result<bool, HidppError> {
        let size = data.len();
        if let Ok(existing) = self.read_sector(sector, size) {
            if existing == data {
                return Ok(false);
            }
        }

        let start_params = [
            (sector >> 8) as u8,
            (sector & 0xFF) as u8,
            0x00,
            0x00,
            (size >> 8) as u8,
            (size & 0xFF) as u8,
        ];
        self.req_feat(FEAT_ONBOARD_PROFILES, 6, &start_params, 2000)?;

        for chunk in data.chunks(16) {
            let mut p = [0u8; 16];
            p[..chunk.len()].copy_from_slice(chunk);
            self.req_feat(FEAT_ONBOARD_PROFILES, 7, &p, 1200)?;
        }

        self.req_feat(FEAT_ONBOARD_PROFILES, 8, &[], 2000)?;

        // Read-back verification
        let readback = self.read_sector(sector, size)?;
        if readback != data || !verify_sector_crc(&readback) {
            return Err(HidppError::IoError(match lang {
                Language::Vi => format!(
                    "Xác minh dữ liệu lưu trên chuột thất bại (vùng nhớ 0x{:04X})",
                    sector
                ),
                Language::En => format!(
                    "Onboard memory write verification failed (sector 0x{:04X})",
                    sector
                ),
            }));
        }
        Ok(true)
    }

    pub fn read_full_snapshot(&mut self) -> Result<DeviceSnapshot, HidppError> {
        let raw_name = self.read_device_name();
        let (unit_id, wireless_pid, wired_pid, fw_label) = self.read_fw_info();
        let display_name = friendly_model_name(&raw_name, wired_pid, wireless_pid);
        let battery = self.read_battery().ok();
        let dpi_ranges = self.read_dpi_ranges();
        let (supported_wireless_rate_mask, supported_wired_rate_mask, live_report_rate_idx) =
            self.read_report_rate_info();
        let mode_status_raw = self.read_mode_status();
        let mode_config_raw = self.read_mode_config();
        let has_analog_buttons = self.feature_index(FEAT_ANALOG_BUTTONS).is_some();
        let surface_mode = match (mode_status_raw, mode_config_raw) {
            (Some((_s0, s1)), Some((_c0, c1))) if (c1 & 0x08) != 0 => {
                Some(SurfaceMode::from_status1(s1).unwrap_or(SurfaceMode::Auto))
            }
            _ => None,
        };
        let lightforce_mode = match (mode_status_raw, mode_config_raw) {
            (Some((_s0, s1)), Some((_c0, c1))) if (c1 & 0x04) != 0 && !has_analog_buttons => {
                Some(LightforceMode::from_status1(s1))
            }
            _ => None,
        };
        let bhop_read = self.read_bunny_hopping();
        let supports_bhop = self.feature_index(FEAT_BUNNY_HOPPING).is_some();
        let live_bhop_timeout_ms = bhop_read.flatten();

        let mut snap = DeviceSnapshot {
            connected: true,
            is_sleeping: false,
            is_wired: !self.transport.is_receiver,
            transport_pid: self.transport.pid,
            dev_idx: self.dev_idx,
            protocol_major: self.protocol_major,
            protocol_minor: self.protocol_minor,
            raw_name,
            display_name,
            unit_id,
            wireless_pid,
            wired_pid,
            fw_label,
            battery,
            supported_wireless_rate_mask,
            supported_wired_rate_mask,
            live_report_rate_idx,
            dpi_ranges,
            onboard_desc: None,
            onboard_mode: true,
            active_profile_slot: 1,
            active_dpi_idx: 0,
            directory: None,
            profiles: Vec::new(),
            rom_profile_raw: None,
            surface_mode,
            lightforce_mode,
            mode_status_raw,
            mode_config_raw,
            supports_bhop,
            live_bhop_timeout_ms,
            sector_crcs: Vec::new(),
            factory_backup_path: None,
            feature_count: self.features.len(),
        };

        if self.feature_index(FEAT_ONBOARD_PROFILES).is_some() {
            if let Ok(desc) = self.read_onboard_desc() {
                let sector_size = desc.sector_size;
                snap.onboard_desc = Some(desc);
                snap.onboard_mode = self.get_onboard_mode().unwrap_or(true);
                snap.active_profile_slot = self.get_current_profile().unwrap_or(1);
                snap.active_dpi_idx = self.get_current_dpi_index().unwrap_or(0);

                // Read ROM factory template 0x0101 once and cache per device handle
                let rom_raw = if let Some(cached) = &self.cached_rom_raw {
                    Some(cached.clone())
                } else {
                    let loaded = self.read_sector(0x0101, sector_size).ok();
                    if let Some(ref bytes) = loaded {
                        self.cached_rom_raw = Some(bytes.clone());
                    }
                    loaded
                };
                snap.rom_profile_raw = rom_raw.clone();

                // Read Directory sector 0x0000
                let mut raw_profiles_for_backup: Vec<(u16, Vec<u8>)> = Vec::new();
                if let Ok(dir_bytes) = self.read_sector(0x0000, sector_size) {
                    let crc_ok = verify_sector_crc(&dir_bytes);
                    let stored_crc = u16::from_be_bytes([
                        dir_bytes[sector_size - 2],
                        dir_bytes[sector_size - 1],
                    ]);
                    snap.sector_crcs.push((0x0000, stored_crc, crc_ok));
                    let dir = ProfileDirectory::from_bytes(dir_bytes.clone());

                    let count = desc.profile_count.clamp(1, 5);
                    for slot in 1..=count {
                        let sec_id = slot as u16;
                        if let Ok(sec_bytes) = self.read_sector(sec_id, sector_size) {
                            let ok = verify_sector_crc(&sec_bytes);
                            let scrc = u16::from_be_bytes([
                                sec_bytes[sector_size - 2],
                                sec_bytes[sector_size - 1],
                            ]);
                            snap.sector_crcs.push((sec_id, scrc, ok));
                            raw_profiles_for_backup.push((sec_id, sec_bytes.clone()));

                            let parse_src = if ok {
                                sec_bytes
                            } else if let Some(rom) = &rom_raw {
                                rom.clone()
                            } else {
                                sec_bytes
                            };
                            if desc.profile_format_id == SUPPORTED_WRITE_PROFILE_FORMAT {
                                if let Ok(prof) = OnboardProfile::from_bytes(slot, parse_src) {
                                    snap.profiles.push(prof);
                                }
                            }
                        }
                    }

                    // Auto-save immutable factory backup once per unit_id ONLY when all sectors passed CRC16
                    let all_crc_ok = crc_ok
                        && !raw_profiles_for_backup.is_empty()
                        && snap.sector_crcs.iter().all(|(_, _, ok)| *ok);
                    if !snap.unit_id.is_empty() && all_crc_ok {
                        if let Ok(bpath) = config::save_factory_backup_once(
                            &snap.unit_id,
                            &snap.display_name,
                            sector_size,
                            &dir_bytes,
                            &raw_profiles_for_backup,
                            rom_raw.as_deref(),
                        ) {
                            snap.factory_backup_path = Some(bpath);
                        }
                    } else if !snap.unit_id.is_empty() {
                        let existing = config::factory_backup_path(&snap.unit_id);
                        if existing.exists() {
                            snap.factory_backup_path = Some(existing);
                        }
                    }

                    snap.directory = Some(dir);
                }
            }
        }

        Ok(snap)
    }
}

#[derive(Debug, Clone)]
pub enum HwCommand {
    RefreshAll,
    PollBattery,
    ReconcileConnection,
    SetLanguage(Language),
    SwitchProfile(u8),
    SetActiveDpiStage(u8),
    QuickSetPollingRate(u8),
    SetOnboardMode(bool),
    SetSurfaceMode(SurfaceMode),
    SetLightforceMode(LightforceMode),
    SetLiveBhop(Option<u16>),
    SaveProfiles {
        directory: ProfileDirectory,
        profiles: Vec<OnboardProfile>,
        active_slot: u8,
        active_dpi_idx: u8,
    },
    RestoreFactoryAll,
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum HwEvent {
    Snapshot(Box<DeviceSnapshot>),
    BatteryUpdated {
        battery: Option<BatteryInfo>,
        is_sleeping: bool,
        is_wired: bool,
        connected: bool,
    },
    Toast {
        is_error: bool,
        message: String,
    },
    Busy(bool),
}

struct WinEvent(HANDLE);

unsafe impl Send for WinEvent {}
unsafe impl Sync for WinEvent {}

impl WinEvent {
    fn new() -> Self {
        let h = unsafe { CreateEventW(std::ptr::null_mut(), 0, 0, std::ptr::null()) };
        assert!(
            !h.is_null() && h != INVALID_HANDLE_VALUE,
            "CreateEventW failed for hardware worker"
        );
        Self(h)
    }

    fn signal(&self) {
        unsafe {
            SetEvent(self.0);
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for WinEvent {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub struct HardwareWorker {
    tx: Sender<HwCommand>,
    wake_event: Arc<WinEvent>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl HardwareWorker {
    pub fn spawn<F>(initial_lang: Language, on_event: F) -> Self
    where
        F: Fn(HwEvent) + Send + 'static,
    {
        let (tx, rx): (Sender<HwCommand>, Receiver<HwCommand>) = mpsc::channel();
        let wake_event = Arc::new(WinEvent::new());
        let worker_wake = Arc::clone(&wake_event);
        let join_handle = thread::Builder::new()
            .name("logilite-hw-worker".into())
            .spawn(move || worker_loop(rx, worker_wake, initial_lang, on_event))
            .expect("spawn hardware worker");
        Self {
            tx,
            wake_event,
            join_handle: Some(join_handle),
        }
    }

    pub fn send(&self, cmd: HwCommand) {
        let _ = self.tx.send(cmd);
        self.wake_event.signal();
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(HwCommand::Shutdown);
        self.wake_event.signal();
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

fn next_poll_interval(has_device: bool, snap: &DeviceSnapshot, offline_streak: u32) -> Duration {
    if !has_device {
        return if offline_streak < 3 {
            Duration::from_secs(4)
        } else {
            Duration::from_secs(10)
        };
    }
    if snap.is_sleeping {
        return match offline_streak {
            0..=2 => Duration::from_secs(5),
            3..=5 => Duration::from_secs(10),
            _ => Duration::from_secs(15),
        };
    }
    if snap.battery.is_some_and(|b| b.charging.is_charging()) {
        Duration::from_secs(15)
    } else {
        Duration::from_secs(30)
    }
}

fn worker_loop<F>(
    rx: Receiver<HwCommand>,
    wake_event: Arc<WinEvent>,
    initial_lang: Language,
    on_event: F,
) where
    F: Fn(HwEvent) + Send + 'static,
{
    let mut lang = initial_lang;
    let mut device: Option<HidppDevice> = None;
    // Standby receiver handle used while mouse is asleep on boot so we catch 0x1D4B/0x41 wakeups
    // in < 1 ms at 0% CPU instead of waiting for the next poll interval.
    let mut standby_receiver: Option<HidTransport> = None;
    let mut last_snap = DeviceSnapshot::default_for_lang(initial_lang);
    let mut last_poll = Instant::now();
    let mut offline_streak = 0u32;

    // Initial connection attempt on startup
    do_refresh(&mut device, &mut last_snap, lang, &on_event, false);
    if device.is_none() || last_snap.is_sleeping {
        offline_streak = 1;
    }

    'main: loop {
        // 1. Drain all queued UI/tray commands before waiting so we never miss a wakeup.
        loop {
            match rx.try_recv() {
                Ok(HwCommand::Shutdown) => break 'main,
                Ok(HwCommand::SetLanguage(new_lang)) => {
                    lang = new_lang;
                    if !last_snap.connected && last_snap.raw_name.is_empty() {
                        last_snap.display_name = if last_snap.is_sleeping {
                            lang.pick("Chuột Logitech đang ngủ", "Logitech Mouse (Sleeping)")
                                .into()
                        } else {
                            lang.pick("Chưa kết nối chuột Logitech", "No Logitech mouse connected")
                                .into()
                        };
                    }
                }
                Ok(cmd) => {
                    standby_receiver = None;
                    handle_command(
                        cmd,
                        lang,
                        &mut device,
                        &mut last_snap,
                        &mut last_poll,
                        &mut offline_streak,
                        &on_event,
                    );
                    if let Some(dev) = device.as_mut() {
                        let queued = dev.take_pending_notifications();
                        for notif in queued {
                            apply_notification(
                                notif,
                                lang,
                                &mut device,
                                &mut last_snap,
                                &mut offline_streak,
                                &on_event,
                            );
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break 'main,
            }
        }

        // 2. Compute time remaining until next adaptive battery/connection check.
        let poll_interval = next_poll_interval(device.is_some(), &last_snap, offline_streak);
        let elapsed = last_poll.elapsed();
        if elapsed >= poll_interval {
            standby_receiver = None;
            do_poll_battery(
                lang,
                &mut device,
                &mut last_snap,
                &mut offline_streak,
                &on_event,
            );
            last_poll = Instant::now();
            continue;
        }
        let wait_ms = (poll_interval - elapsed).as_millis().clamp(50, 30_000) as u32;

        // 3. Sleep at 0% CPU listening simultaneously for commands AND live HID++ push reports.
        if let Some(dev) = device.as_ref() {
            standby_receiver = None;
            match dev.wait_event_or_report(wake_event.raw(), wait_ms) {
                WaitOutcome::CommandReady => continue,
                WaitOutcome::CommandAndReport(frame) => {
                    if let Some(notif) = dev.parse_notification(&frame) {
                        let battery_synced = matches!(
                            notif,
                            HidppNotification::Battery(_) | HidppNotification::LinkConnected
                        );
                        apply_notification(
                            notif,
                            lang,
                            &mut device,
                            &mut last_snap,
                            &mut offline_streak,
                            &on_event,
                        );
                        if battery_synced {
                            last_poll = Instant::now();
                        }
                    }
                    continue;
                }
                WaitOutcome::Report(frame) => {
                    if let Some(notif) = dev.parse_notification(&frame) {
                        let battery_synced = matches!(
                            notif,
                            HidppNotification::Battery(_) | HidppNotification::LinkConnected
                        );
                        apply_notification(
                            notif,
                            lang,
                            &mut device,
                            &mut last_snap,
                            &mut offline_streak,
                            &on_event,
                        );
                        if battery_synced {
                            last_poll = Instant::now();
                        }
                    }
                }
                WaitOutcome::Timeout => {
                    do_poll_battery(
                        lang,
                        &mut device,
                        &mut last_snap,
                        &mut offline_streak,
                        &on_event,
                    );
                    last_poll = Instant::now();
                }
                WaitOutcome::IoError(_) => {
                    // Transport disappeared (e.g. USB-C cable unplugged or dongle removed).
                    device = None;
                    thread::sleep(Duration::from_millis(250));
                    do_reconcile_connection(
                        lang,
                        &mut device,
                        &mut last_snap,
                        &mut offline_streak,
                        &on_event,
                    );
                    last_poll = Instant::now();
                }
            }
        } else {
            // If a wireless receiver is plugged in while the mouse is asleep, hold a standby
            // overlapped read handle so moving the mouse wakes LogiLite in < 1 ms.
            if standby_receiver.is_none() {
                if let Some(cand) = HidTransport::enumerate_logitech_long_channels()
                    .into_iter()
                    .find(|c| c.is_receiver)
                {
                    standby_receiver = HidTransport::open(&cand).ok();
                }
            }
            if let Some(rx_dev) = standby_receiver.as_ref() {
                match rx_dev.wait_event_or_report(wake_event.raw(), wait_ms) {
                    WaitOutcome::CommandReady => continue,
                    WaitOutcome::CommandAndReport(_) | WaitOutcome::Report(_) => {
                        standby_receiver = None;
                        // Give wireless RF handshake a brief moment to settle, then sync.
                        thread::sleep(Duration::from_millis(80));
                        do_reconcile_connection(
                            lang,
                            &mut device,
                            &mut last_snap,
                            &mut offline_streak,
                            &on_event,
                        );
                        last_poll = Instant::now();
                    }
                    WaitOutcome::Timeout => {
                        standby_receiver = None;
                        do_poll_battery(
                            lang,
                            &mut device,
                            &mut last_snap,
                            &mut offline_streak,
                            &on_event,
                        );
                        last_poll = Instant::now();
                    }
                    WaitOutcome::IoError(_) => {
                        standby_receiver = None;
                        do_reconcile_connection(
                            lang,
                            &mut device,
                            &mut last_snap,
                            &mut offline_streak,
                            &on_event,
                        );
                        last_poll = Instant::now();
                    }
                }
            } else {
                let wait = unsafe { WaitForSingleObject(wake_event.raw(), wait_ms) };
                if wait == win32::WAIT_TIMEOUT {
                    do_reconcile_connection(
                        lang,
                        &mut device,
                        &mut last_snap,
                        &mut offline_streak,
                        &on_event,
                    );
                    last_poll = Instant::now();
                }
            }
        }
    }
}

fn apply_quick_polling_rate(prof: &mut OnboardProfile, rate_idx: u8, is_wired: bool) -> u8 {
    if is_wired {
        let applied = rate_idx.min(3);
        prof.wired_rate_idx = applied;
        prof.sync_wired_rate = prof.wired_rate_idx == prof.wireless_rate_idx.min(3);
        applied
    } else {
        let applied = rate_idx.min(6);
        prof.wireless_rate_idx = applied;
        if prof.sync_wired_rate {
            prof.wired_rate_idx = applied.min(3);
        }
        applied
    }
}

fn sleeping_msg(lang: Language) -> String {
    lang.pick(
        "Chuột chưa kết nối hoặc đang ngủ — di chuyển chuột để đánh thức",
        "Mouse is disconnected or asleep — move the mouse to wake it up",
    )
    .into()
}

fn handle_command<F>(
    cmd: HwCommand,
    lang: Language,
    device: &mut Option<HidppDevice>,
    last_snap: &mut DeviceSnapshot,
    last_poll: &mut Instant,
    offline_streak: &mut u32,
    on_event: &F,
) where
    F: Fn(HwEvent),
{
    match cmd {
        HwCommand::Shutdown | HwCommand::SetLanguage(_) => {}
        HwCommand::RefreshAll => {
            do_refresh(device, last_snap, lang, on_event, true);
            *offline_streak = if device.is_some() && !last_snap.is_sleeping {
                0
            } else {
                offline_streak.saturating_add(1)
            };
            *last_poll = Instant::now();
        }
        HwCommand::PollBattery => {
            do_poll_battery(lang, device, last_snap, offline_streak, on_event);
            *last_poll = Instant::now();
        }
        HwCommand::ReconcileConnection => {
            do_reconcile_connection(lang, device, last_snap, offline_streak, on_event);
            *last_poll = Instant::now();
        }
        HwCommand::SwitchProfile(slot) => {
            on_event(HwEvent::Busy(true));
            ensure_connected(device);
            if let Some(dev) = device.as_mut() {
                let res = dev
                    .set_onboard_mode(true)
                    .and_then(|_| dev.set_current_profile(slot));
                match res {
                    Ok(()) => {
                        last_snap.onboard_mode = true;
                        last_snap.active_profile_slot = slot;
                        last_snap.is_sleeping = false;
                        last_snap.connected = true;
                        if let Ok(dpi_i) = dev.get_current_dpi_index() {
                            last_snap.active_dpi_idx = dpi_i;
                        }
                        let (_, _, live_rr) = dev.read_report_rate_info();
                        last_snap.live_report_rate_idx = live_rr;
                        on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
                        on_event(HwEvent::Toast {
                            is_error: false,
                            message: match lang {
                                Language::Vi => {
                                    format!("Đã chuyển sang Cấu hình {} trên chuột", slot)
                                }
                                Language::En => format!("Switched mouse to Profile {}", slot),
                            },
                        });
                    }
                    Err(e) => {
                        if matches!(e, HidppError::DeviceSleeping | HidppError::Timeout) {
                            last_snap.is_sleeping = true;
                        } else if matches!(e, HidppError::IoError(_)) {
                            *device = None;
                        }
                        on_event(HwEvent::Toast {
                            is_error: true,
                            message: match lang {
                                Language::Vi => {
                                    format!("Không đổi được Cấu hình {}: {}", slot, e.message(lang))
                                }
                                Language::En => {
                                    format!(
                                        "Failed to switch to Profile {}: {}",
                                        slot,
                                        e.message(lang)
                                    )
                                }
                            },
                        });
                    }
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
            on_event(HwEvent::Busy(false));
        }
        HwCommand::SetActiveDpiStage(idx) => {
            ensure_connected(device);
            if let Some(dev) = device.as_mut() {
                match dev.set_current_dpi_index(idx) {
                    Ok(()) => {
                        last_snap.active_dpi_idx = idx;
                        last_snap.is_sleeping = false;
                        last_snap.connected = true;
                        on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
                        on_event(HwEvent::Toast {
                            is_error: false,
                            message: match lang {
                                Language::Vi => format!("Đã kích hoạt Mức DPI {}", idx + 1),
                                Language::En => format!("Activated DPI Stage {}", idx + 1),
                            },
                        });
                    }
                    Err(e) => {
                        if matches!(e, HidppError::DeviceSleeping | HidppError::Timeout) {
                            last_snap.is_sleeping = true;
                        } else if matches!(e, HidppError::IoError(_)) {
                            *device = None;
                        }
                        on_event(HwEvent::Toast {
                            is_error: true,
                            message: match lang {
                                Language::Vi => {
                                    format!("Không đổi được mức DPI: {}", e.message(lang))
                                }
                                Language::En => {
                                    format!("Failed to change DPI stage: {}", e.message(lang))
                                }
                            },
                        });
                    }
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
        }
        HwCommand::QuickSetPollingRate(rate_idx) => {
            on_event(HwEvent::Busy(true));
            if let Err(msg) = check_writable_profile_format_lang(last_snap, lang) {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: msg,
                });
                on_event(HwEvent::Busy(false));
                return;
            }
            ensure_connected(device);
            if let Some(dev) = device.as_mut() {
                let slot = last_snap.active_profile_slot.clamp(1, 5);
                if let Some(prof) = last_snap.profiles.iter().find(|p| p.slot == slot).cloned() {
                    let mut updated = prof;
                    let applied_idx =
                        apply_quick_polling_rate(&mut updated, rate_idx, !dev.is_receiver());
                    match updated.to_sector_bytes_lang(&last_snap.dpi_ranges, lang) {
                        Ok(bytes) => {
                            let res = dev
                                .set_onboard_mode(true)
                                .and_then(|_| {
                                    dev.write_sector_verified_lang(slot as u16, &bytes, lang)
                                })
                                .and_then(|_| dev.set_current_profile(slot));
                            match res {
                                Ok(_) => {
                                    do_refresh_in_place(device, last_snap, lang, on_event);
                                    let hz = crate::profile::report_rate_hz(applied_idx);
                                    on_event(HwEvent::Toast {
                                        is_error: false,
                                        message: match lang {
                                            Language::Vi => format!(
                                                "Đã áp dụng Tần số gửi tín hiệu {} Hz cho Cấu hình {}",
                                                hz, slot
                                            ),
                                            Language::En => format!(
                                                "Applied {} Hz Polling Rate to Profile {}",
                                                hz, slot
                                            ),
                                        },
                                    });
                                }
                                Err(e) => {
                                    if matches!(e, HidppError::IoError(_)) {
                                        *device = None;
                                    }
                                    on_event(HwEvent::Toast {
                                        is_error: true,
                                        message: match lang {
                                            Language::Vi => format!(
                                                "Không lưu được tần số gửi tín hiệu: {}",
                                                e.message(lang)
                                            ),
                                            Language::En => format!(
                                                "Failed to save polling rate: {}",
                                                e.message(lang)
                                            ),
                                        },
                                    });
                                }
                            }
                        }
                        Err(msg) => on_event(HwEvent::Toast {
                            is_error: true,
                            message: msg,
                        }),
                    }
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
            on_event(HwEvent::Busy(false));
        }
        HwCommand::SetOnboardMode(onboard) => {
            on_event(HwEvent::Busy(true));
            ensure_connected(device);
            if let Some(dev) = device.as_mut() {
                match dev.set_onboard_mode(onboard) {
                    Ok(()) => {
                        last_snap.onboard_mode = onboard;
                        on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
                        on_event(HwEvent::Toast {
                            is_error: false,
                            message: if onboard {
                                lang.pick(
                                    "Đã bật bộ nhớ tích hợp — chuột tự nhớ cài đặt không cần mở ứng dụng",
                                    "Onboard Memory enabled — mouse retains settings without running the app",
                                )
                                .into()
                            } else {
                                lang.pick(
                                    "Đã chuyển sang chế độ điều khiển từ phần mềm",
                                    "Switched to Software Control mode",
                                )
                                .into()
                            },
                        });
                    }
                    Err(e) => {
                        if matches!(e, HidppError::IoError(_)) {
                            *device = None;
                        }
                        on_event(HwEvent::Toast {
                            is_error: true,
                            message: match lang {
                                Language::Vi => {
                                    format!("Không đổi được chế độ bộ nhớ: {}", e.message(lang))
                                }
                                Language::En => {
                                    format!("Failed to change memory mode: {}", e.message(lang))
                                }
                            },
                        });
                    }
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
            on_event(HwEvent::Busy(false));
        }
        HwCommand::SetSurfaceMode(mode) => {
            on_event(HwEvent::Busy(true));
            ensure_connected(device);
            if let Some(dev) = device.as_mut() {
                match dev.set_surface_mode_lang(mode, lang) {
                    Ok((verified, raw_status)) => {
                        last_snap.surface_mode = Some(verified);
                        if last_snap.lightforce_mode.is_some() {
                            last_snap.lightforce_mode =
                                Some(LightforceMode::from_status1(raw_status.1));
                        }
                        last_snap.mode_status_raw = Some(raw_status);
                        on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
                        on_event(HwEvent::Toast {
                            is_error: false,
                            message: match lang {
                                Language::Vi => format!(
                                    "Đã đổi Chế độ bề mặt di chuột sang: {}",
                                    verified.label(lang)
                                ),
                                Language::En => {
                                    format!("Gaming Surface Mode set to: {}", verified.label(lang))
                                }
                            },
                        });
                    }
                    Err(e) => {
                        if matches!(e, HidppError::IoError(_)) {
                            *device = None;
                        }
                        on_event(HwEvent::Toast {
                            is_error: true,
                            message: match lang {
                                Language::Vi => {
                                    format!("Không đổi được chế độ bề mặt: {}", e.message(lang))
                                }
                                Language::En => {
                                    format!("Failed to set surface mode: {}", e.message(lang))
                                }
                            },
                        });
                    }
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
            on_event(HwEvent::Busy(false));
        }
        HwCommand::SetLightforceMode(mode) => {
            on_event(HwEvent::Busy(true));
            ensure_connected(device);
            if let Some(dev) = device.as_mut() {
                match dev.set_lightforce_mode_lang(mode, lang) {
                    Ok((verified, raw_status)) => {
                        last_snap.lightforce_mode = Some(verified);
                        if last_snap.surface_mode.is_some() {
                            last_snap.surface_mode = SurfaceMode::from_status1(raw_status.1);
                        }
                        last_snap.mode_status_raw = Some(raw_status);
                        on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
                        on_event(HwEvent::Toast {
                            is_error: false,
                            message: match lang {
                                Language::Vi => format!(
                                    "Đã chuyển công tắc LIGHTFORCE sang: {}",
                                    verified.label(lang)
                                ),
                                Language::En => format!(
                                    "LIGHTFORCE Switch Mode set to: {}",
                                    verified.label(lang)
                                ),
                            },
                        });
                    }
                    Err(e) => {
                        if matches!(e, HidppError::IoError(_)) {
                            *device = None;
                        }
                        on_event(HwEvent::Toast {
                            is_error: true,
                            message: match lang {
                                Language::Vi => {
                                    format!("Không đổi được chế độ LIGHTFORCE: {}", e.message(lang))
                                }
                                Language::En => {
                                    format!("Failed to set LIGHTFORCE mode: {}", e.message(lang))
                                }
                            },
                        });
                    }
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
            on_event(HwEvent::Busy(false));
        }
        HwCommand::SetLiveBhop(timeout_ms) => {
            on_event(HwEvent::Busy(true));
            ensure_connected(device);
            if let Some(dev) = device.as_mut() {
                match dev.set_bunny_hopping_live(timeout_ms) {
                    Ok(readback) => {
                        last_snap.live_bhop_timeout_ms = readback;
                        on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
                        let msg = match (readback, lang) {
                            (Some(ms), Language::Vi) => {
                                format!("Đã bật Chống cuộn nhầm ({} ms)", ms)
                            }
                            (Some(ms), Language::En) => {
                                format!("Enabled BHOP Scroll Filter ({} ms)", ms)
                            }
                            (None, Language::Vi) => "Đã tắt Chống cuộn nhầm con lăn".into(),
                            (None, Language::En) => "Disabled BHOP Scroll Filter".into(),
                        };
                        on_event(HwEvent::Toast {
                            is_error: false,
                            message: msg,
                        });
                    }
                    Err(e) => {
                        if matches!(e, HidppError::IoError(_)) {
                            *device = None;
                        }
                        on_event(HwEvent::Toast {
                            is_error: true,
                            message: match lang {
                                Language::Vi => {
                                    format!("Không cập nhật được bộ lọc cuộn: {}", e.message(lang))
                                }
                                Language::En => {
                                    format!("Failed to update scroll filter: {}", e.message(lang))
                                }
                            },
                        });
                    }
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
            on_event(HwEvent::Busy(false));
        }
        HwCommand::SaveProfiles {
            directory,
            profiles,
            active_slot,
            active_dpi_idx,
        } => {
            on_event(HwEvent::Busy(true));
            if let Err(msg) = check_writable_profile_format_lang(last_snap, lang) {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: msg,
                });
                on_event(HwEvent::Busy(false));
                return;
            }
            ensure_connected(device);
            let mut clear_device = false;
            if let Some(dev) = device.as_mut() {
                // Validate all profiles before touching device memory.
                let mut encoded: Vec<(u16, Vec<u8>)> = Vec::new();
                let mut err_msg = None;
                for p in &profiles {
                    match p.to_sector_bytes_lang(&last_snap.dpi_ranges, lang) {
                        Ok(bytes) => encoded.push((p.slot as u16, bytes)),
                        Err(e) => {
                            err_msg = Some(match lang {
                                Language::Vi => format!("Cấu hình {}: {}", p.slot, e),
                                Language::En => format!("Profile {}: {}", p.slot, e),
                            });
                            break;
                        }
                    }
                }

                if let Some(msg) = err_msg {
                    on_event(HwEvent::Toast {
                        is_error: true,
                        message: msg,
                    });
                } else {
                    let mut written_count = 0usize;
                    let mut write_err: Option<String> = None;

                    if let Err(e) = dev.set_onboard_mode(true) {
                        if matches!(e, HidppError::IoError(_)) {
                            clear_device = true;
                        }
                        write_err = Some(match lang {
                            Language::Vi => format!(
                                "Không bật được bộ nhớ tích hợp trên chuột: {}",
                                e.message(lang)
                            ),
                            Language::En => {
                                format!("Failed to enable onboard memory mode: {}", e.message(lang))
                            }
                        });
                    }

                    if write_err.is_none() {
                        for (sec_id, bytes) in &encoded {
                            match dev.write_sector_verified_lang(*sec_id, bytes, lang) {
                                Ok(did_write) => {
                                    if did_write {
                                        written_count += 1;
                                    }
                                }
                                Err(e) => {
                                    if matches!(e, HidppError::IoError(_)) {
                                        clear_device = true;
                                    }
                                    write_err = Some(match lang {
                                        Language::Vi => format!(
                                            "Không lưu được Cấu hình {}: {}",
                                            sec_id,
                                            e.message(lang)
                                        ),
                                        Language::En => format!(
                                            "Failed to save Profile {}: {}",
                                            sec_id,
                                            e.message(lang)
                                        ),
                                    });
                                    break;
                                }
                            }
                        }
                    }

                    if write_err.is_none() {
                        let dir_bytes = directory.to_sector_bytes();
                        match dev.write_sector_verified_lang(0x0000, &dir_bytes, lang) {
                            Ok(did_write) => {
                                if did_write {
                                    written_count += 1;
                                }
                            }
                            Err(e) => {
                                if matches!(e, HidppError::IoError(_)) {
                                    clear_device = true;
                                }
                                write_err = Some(match lang {
                                    Language::Vi => format!(
                                        "Không lưu được danh sách Cấu hình: {}",
                                        e.message(lang)
                                    ),
                                    Language::En => format!(
                                        "Failed to save Profile directory: {}",
                                        e.message(lang)
                                    ),
                                });
                            }
                        }
                    }

                    if write_err.is_none() {
                        let (target_slot, mapped_dpi_idx) = resolve_save_target_slot_and_dpi(
                            &directory,
                            &encoded,
                            active_slot,
                            last_snap.active_profile_slot,
                            active_dpi_idx,
                        );
                        let _ = dev.set_current_profile(target_slot);
                        let _ = dev.set_current_dpi_index(mapped_dpi_idx);
                        do_refresh_in_place(device, last_snap, lang, on_event);
                        on_event(HwEvent::Toast {
                            is_error: false,
                            message: if written_count > 0 {
                                lang.pick(
                                    "Đã lưu cấu hình vào bộ nhớ chuột thành công!",
                                    "Profiles saved and verified in mouse onboard memory!",
                                )
                                .into()
                            } else {
                                lang.pick(
                                    "Cấu hình trên chuột đã được đồng bộ sẵn — không có thay đổi mới.",
                                    "Mouse memory is already up to date — no changes written.",
                                )
                                .into()
                            },
                        });
                    } else if let Some(msg) = write_err {
                        on_event(HwEvent::Toast {
                            is_error: true,
                            message: msg,
                        });
                    }
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
            if clear_device {
                *device = None;
            }
            on_event(HwEvent::Busy(false));
        }
        HwCommand::RestoreFactoryAll => {
            on_event(HwEvent::Busy(true));
            if let Err(msg) = check_writable_profile_format_lang(last_snap, lang) {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: msg,
                });
                on_event(HwEvent::Busy(false));
                return;
            }
            ensure_connected(device);
            let mut clear_device = false;
            if let Some(dev) = device.as_mut() {
                match config::load_factory_backup_lang(&last_snap.unit_id, lang) {
                    Ok(backup) => match validate_factory_backup_lang(&backup, lang) {
                        Ok(valid) => {
                            let mut err = None;
                            // Write profile sectors BEFORE directory 0x0000 so directory never enables an incomplete sector.
                            for (sec_id, b) in &valid.profiles {
                                if let Err(e) = dev.write_sector_verified_lang(*sec_id, b, lang) {
                                    if matches!(e, HidppError::IoError(_)) {
                                        clear_device = true;
                                    }
                                    err = Some(match lang {
                                        Language::Vi => format!(
                                            "Không khôi phục được Cấu hình {}: {}",
                                            sec_id,
                                            e.message(lang)
                                        ),
                                        Language::En => format!(
                                            "Failed to restore Profile {}: {}",
                                            sec_id,
                                            e.message(lang)
                                        ),
                                    });
                                    break;
                                }
                            }
                            if err.is_none() {
                                if let Err(e) =
                                    dev.write_sector_verified_lang(0x0000, &valid.dir_bytes, lang)
                                {
                                    if matches!(e, HidppError::IoError(_)) {
                                        clear_device = true;
                                    }
                                    err = Some(match lang {
                                        Language::Vi => format!(
                                            "Không khôi phục được danh sách Cấu hình: {}",
                                            e.message(lang)
                                        ),
                                        Language::En => format!(
                                            "Failed to restore profile directory: {}",
                                            e.message(lang)
                                        ),
                                    });
                                }
                            }
                            if let Some(msg) = err {
                                on_event(HwEvent::Toast {
                                    is_error: true,
                                    message: msg,
                                });
                            } else {
                                let p1_dpi_idx = valid
                                    .profiles
                                    .iter()
                                    .find(|(sec, _)| *sec == 1)
                                    .and_then(|(_, b)| b.get(2).copied())
                                    .map(|i| i.min(4))
                                    .unwrap_or(0);
                                let _ = dev.set_onboard_mode(true);
                                let _ = dev.set_current_profile(1);
                                let _ = dev.set_current_dpi_index(p1_dpi_idx);
                                do_refresh_in_place(device, last_snap, lang, on_event);
                                on_event(HwEvent::Toast {
                                    is_error: false,
                                    message: lang
                                        .pick(
                                            "Đã khôi phục toàn bộ cài đặt mặc định từ bản sao lưu ban đầu!",
                                            "Restored all factory settings from the initial backup!",
                                        )
                                        .into(),
                                });
                            }
                        }
                        Err(msg) => on_event(HwEvent::Toast {
                            is_error: true,
                            message: msg,
                        }),
                    },
                    Err(e) => on_event(HwEvent::Toast {
                        is_error: true,
                        message: e,
                    }),
                }
            } else {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: sleeping_msg(lang),
                });
            }
            if clear_device {
                *device = None;
            }
            on_event(HwEvent::Busy(false));
        }
    }
}

fn apply_notification<F>(
    notif: HidppNotification,
    lang: Language,
    device: &mut Option<HidppDevice>,
    last_snap: &mut DeviceSnapshot,
    offline_streak: &mut u32,
    on_event: &F,
) where
    F: Fn(HwEvent),
{
    match notif {
        HidppNotification::Battery(bat) => {
            let was_sleeping = last_snap.is_sleeping;
            last_snap.battery = Some(bat);
            last_snap.is_sleeping = false;
            last_snap.connected = true;
            *offline_streak = 0;
            if was_sleeping {
                sync_light_after_wake(device, last_snap, on_event);
            } else {
                on_event(HwEvent::BatteryUpdated {
                    battery: Some(bat),
                    is_sleeping: false,
                    is_wired: last_snap.is_wired,
                    connected: true,
                });
            }
        }
        HidppNotification::LinkConnected => {
            last_snap.is_sleeping = false;
            last_snap.connected = true;
            *offline_streak = 0;
            sync_light_after_wake(device, last_snap, on_event);
        }
        HidppNotification::LinkDisconnected => {
            // Check immediately whether the mouse switched onto a wired USB-C cable!
            let candidates = HidTransport::enumerate_logitech_long_channels();
            if candidates.iter().any(|c| !c.is_receiver) {
                do_refresh(device, last_snap, lang, on_event, false);
                *offline_streak = 0;
                return;
            }
            last_snap.is_sleeping = true;
            *offline_streak = offline_streak.saturating_add(1);
            on_event(HwEvent::BatteryUpdated {
                battery: last_snap.battery,
                is_sleeping: true,
                is_wired: last_snap.is_wired,
                connected: last_snap.connected,
            });
        }
        HidppNotification::ActiveProfileChanged(slot) => {
            last_snap.active_profile_slot = slot;
            last_snap.is_sleeping = false;
            last_snap.connected = true;
            *offline_streak = 0;
            if let Some(dev) = device.as_mut() {
                if let Ok(dpi_idx) = dev.get_current_dpi_index() {
                    last_snap.active_dpi_idx = dpi_idx;
                }
                let (_, _, live_rr) = dev.read_report_rate_info();
                last_snap.live_report_rate_idx = live_rr;
            }
            on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
        }
        HidppNotification::ActiveDpiStageChanged(idx) => {
            last_snap.active_dpi_idx = idx;
            last_snap.is_sleeping = false;
            last_snap.connected = true;
            *offline_streak = 0;
            on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
        }
    }
}

fn sync_light_after_wake<F>(
    device: &mut Option<HidppDevice>,
    last_snap: &mut DeviceSnapshot,
    on_event: &F,
) where
    F: Fn(HwEvent),
{
    if let Some(dev) = device.as_mut() {
        // If initial startup happened while mouse was asleep, load the full snapshot on first wake.
        if last_snap.onboard_desc.is_none() && dev.feature_index(FEAT_ONBOARD_PROFILES).is_some() {
            if let Ok(snap) = dev.read_full_snapshot() {
                *last_snap = snap.clone();
                on_event(HwEvent::Snapshot(Box::new(snap)));
                return;
            }
        }
        if let Ok(bat) = dev.read_battery() {
            last_snap.battery = Some(bat);
        }
        if let Ok(slot) = dev.get_current_profile() {
            last_snap.active_profile_slot = slot;
        }
        if let Ok(dpi_idx) = dev.get_current_dpi_index() {
            last_snap.active_dpi_idx = dpi_idx;
        }
        let (_, _, live_rr) = dev.read_report_rate_info();
        last_snap.live_report_rate_idx = live_rr;
        on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
    }
}

/// Resolves a safe enabled profile slot and compacted DPI stage index after writing profiles.
fn resolve_save_target_slot_and_dpi(
    directory: &ProfileDirectory,
    encoded_sectors: &[(u16, Vec<u8>)],
    requested_slot: u8,
    current_hw_slot: u8,
    fallback_dpi_idx: u8,
) -> (u8, u8) {
    let is_enabled = |s: u8| -> bool {
        let idx = (s.clamp(1, 5) - 1) as usize;
        idx == 0 || directory.enabled[idx]
    };
    let target_slot = if is_enabled(requested_slot) {
        requested_slot.clamp(1, 5)
    } else if is_enabled(current_hw_slot) {
        current_hw_slot.clamp(1, 5)
    } else {
        1
    };
    let mapped_dpi = encoded_sectors
        .iter()
        .find(|(sec, _)| *sec == target_slot as u16)
        .and_then(|(_, bytes)| bytes.get(2).copied())
        .map(|b| b.min(4))
        .unwrap_or_else(|| fallback_dpi_idx.min(4));
    (target_slot, mapped_dpi)
}

/// Fast snapshot refresh reusing the existing open `HidppDevice` handle (avoids 35+ SetupDi/feature
/// discovery roundtrips after writes), falling back to a full reconnect only on I/O failure.
fn do_refresh_in_place<F>(
    device: &mut Option<HidppDevice>,
    last_snap: &mut DeviceSnapshot,
    lang: Language,
    on_event: &F,
) where
    F: Fn(HwEvent),
{
    if let Some(dev) = device.as_mut() {
        if let Ok(snap) = dev.read_full_snapshot() {
            *last_snap = snap.clone();
            on_event(HwEvent::Snapshot(Box::new(snap)));
            return;
        }
    }
    do_refresh(device, last_snap, lang, on_event, false);
}

struct ValidatedBackup {
    dir_bytes: Vec<u8>,
    profiles: Vec<(u16, Vec<u8>)>,
}

/// Decodes and CRC16-verifies every sector in a factory backup BEFORE touching device flash.
fn validate_factory_backup_lang(
    backup: &config::FactoryBackup,
    lang: Language,
) -> Result<ValidatedBackup, String> {
    let dir_bytes = config::decode_hex(&backup.directory_hex).map_err(|e| match lang {
        Language::Vi => format!("Bản sao lưu gốc bị lỗi danh mục: {}", e),
        Language::En => format!("Factory backup directory is corrupt: {}", e),
    })?;
    if !verify_sector_crc(&dir_bytes) {
        return Err(lang
            .pick(
                "Bản sao lưu gốc không vượt qua kiểm tra CRC16 danh mục!",
                "Factory backup failed directory CRC16 check!",
            )
            .into());
    }
    let mut profiles = Vec::with_capacity(backup.profiles_hex.len());
    for (sec_id, hex) in &backup.profiles_hex {
        let b = config::decode_hex(hex).map_err(|e| match lang {
            Language::Vi => format!("Bản sao lưu Cấu hình {} bị lỗi: {}", sec_id, e),
            Language::En => format!("Factory backup Profile {} is corrupt: {}", sec_id, e),
        })?;
        if !verify_sector_crc(&b) {
            return Err(match lang {
                Language::Vi => format!("Bản sao lưu Cấu hình {} bị sai CRC16!", sec_id),
                Language::En => format!("Factory backup Profile {} failed CRC16 check!", sec_id),
            });
        }
        profiles.push((*sec_id, b));
    }
    Ok(ValidatedBackup {
        dir_bytes,
        profiles,
    })
}

fn check_writable_profile_format_lang(snap: &DeviceSnapshot, lang: Language) -> Result<(), String> {
    match snap.onboard_desc {
        Some(desc) if desc.profile_format_id == SUPPORTED_WRITE_PROFILE_FORMAT => Ok(()),
        Some(desc) => Err(match lang {
            Language::Vi => format!(
                "An toàn: Chuột dùng định dạng bộ nhớ 0x{:02X} chưa được hỗ trợ ghi trực tiếp (hiện hỗ trợ 0x{:02X}). Các chức năng xem pin và chẩn đoán vẫn hoạt động bình thường.",
                desc.profile_format_id, SUPPORTED_WRITE_PROFILE_FORMAT
            ),
            Language::En => format!(
                "Safety guard: Mouse uses memory format 0x{:02X}, while direct onboard writes currently support 0x{:02X} only. Battery sync and diagnostics remain active.",
                desc.profile_format_id, SUPPORTED_WRITE_PROFILE_FORMAT
            ),
        }),
        None => Err(lang
            .pick(
                "Chuột này không báo hỗ trợ ghi cấu hình bộ nhớ tích hợp.",
                "This mouse does not report onboard profile write support.",
            )
            .into()),
    }
}

#[cfg(test)]
fn validate_factory_backup(backup: &config::FactoryBackup) -> Result<ValidatedBackup, String> {
    validate_factory_backup_lang(backup, Language::Vi)
}

#[cfg(test)]
fn check_writable_profile_format(snap: &DeviceSnapshot) -> Result<(), String> {
    check_writable_profile_format_lang(snap, Language::Vi)
}

fn ensure_connected(device: &mut Option<HidppDevice>) {
    if device.is_none() {
        if let Ok(d) = HidppDevice::connect() {
            *device = Some(d);
        }
    }
}

/// Reconciles connection after USB plug/unplug (`WM_DEVICECHANGE`), OS resume from sleep
/// (`WM_POWERBROADCAST`), or an I/O error on the current handle.
fn do_reconcile_connection<F>(
    lang: Language,
    device: &mut Option<HidppDevice>,
    last_snap: &mut DeviceSnapshot,
    offline_streak: &mut u32,
    on_event: &F,
) where
    F: Fn(HwEvent),
{
    let candidates = HidTransport::enumerate_logitech_long_channels();
    let has_wired = candidates.iter().any(|c| !c.is_receiver);

    if let Some(dev) = device.as_ref() {
        let switched_to_wired = dev.is_receiver() && has_wired;
        let current_still_present = candidates
            .iter()
            .any(|c| c.pid == dev.transport_pid() && c.is_receiver == dev.is_receiver());

        if switched_to_wired || !current_still_present {
            do_refresh(device, last_snap, lang, on_event, false);
            *offline_streak = if device.is_some() && !last_snap.is_sleeping {
                0
            } else {
                offline_streak.saturating_add(1)
            };
            return;
        }

        // Same transport is still present: probe battery to catch wakeups / charging transitions.
        do_poll_battery(lang, device, last_snap, offline_streak, on_event);
        return;
    }

    if candidates.is_empty() {
        if last_snap.connected {
            last_snap.connected = false;
            last_snap.is_sleeping = false;
            on_event(HwEvent::BatteryUpdated {
                battery: last_snap.battery,
                is_sleeping: false,
                is_wired: false,
                connected: false,
            });
        }
        *offline_streak = offline_streak.saturating_add(1);
        return;
    }

    do_refresh(device, last_snap, lang, on_event, false);
    *offline_streak = if device.is_some() && !last_snap.is_sleeping {
        0
    } else {
        offline_streak.saturating_add(1)
    };
}

fn do_refresh<F>(
    device: &mut Option<HidppDevice>,
    last_snap: &mut DeviceSnapshot,
    lang: Language,
    on_event: &F,
    notify_toast: bool,
) where
    F: Fn(HwEvent),
{
    on_event(HwEvent::Busy(true));
    // Re-open fresh handle to catch cable plug/unplug or wakeups
    *device = None;
    match HidppDevice::connect() {
        Ok(mut dev) => match dev.read_full_snapshot() {
            Ok(snap) => {
                *last_snap = snap.clone();
                *device = Some(dev);
                on_event(HwEvent::Snapshot(Box::new(snap)));
                if notify_toast {
                    on_event(HwEvent::Toast {
                        is_error: false,
                        message: match lang {
                            Language::Vi => {
                                format!("Đã đồng bộ dữ liệu từ {}", last_snap.display_name)
                            }
                            Language::En => format!("Synced data from {}", last_snap.display_name),
                        },
                    });
                }
            }
            Err(e) => {
                last_snap.is_sleeping =
                    matches!(e, HidppError::DeviceSleeping | HidppError::Timeout);
                on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
                if notify_toast {
                    on_event(HwEvent::Toast {
                        is_error: true,
                        message: match lang {
                            Language::Vi => format!("Lỗi đọc thông số chuột: {}", e.message(lang)),
                            Language::En => {
                                format!("Failed to read mouse settings: {}", e.message(lang))
                            }
                        },
                    });
                }
            }
        },
        Err(HidppError::DeviceSleeping) => {
            last_snap.is_sleeping = true;
            if last_snap.raw_name.is_empty() {
                last_snap.display_name = lang
                    .pick("Chuột Logitech đang ngủ", "Logitech Mouse (Sleeping)")
                    .into();
            }
            on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
            if notify_toast {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: lang
                        .pick(
                            "Chuột đang ngủ — hãy di chuyển hoặc click chuột để đánh thức",
                            "Mouse is sleeping — move or click the mouse to wake it up",
                        )
                        .into(),
                });
            }
        }
        Err(e) => {
            last_snap.connected = false;
            last_snap.is_sleeping = false;
            on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
            if notify_toast {
                on_event(HwEvent::Toast {
                    is_error: true,
                    message: e.message(lang),
                });
            }
        }
    }
    on_event(HwEvent::Busy(false));
}

fn do_poll_battery<F>(
    lang: Language,
    device: &mut Option<HidppDevice>,
    last_snap: &mut DeviceSnapshot,
    offline_streak: &mut u32,
    on_event: &F,
) where
    F: Fn(HwEvent),
{
    if device.is_none() {
        if let Ok(mut d) = HidppDevice::connect() {
            if let Ok(snap) = d.read_full_snapshot() {
                *last_snap = snap.clone();
                *device = Some(d);
                *offline_streak = 0;
                on_event(HwEvent::Snapshot(Box::new(snap)));
                return;
            }
        }
        *offline_streak = offline_streak.saturating_add(1);
        return;
    }

    let mut need_wired_switch = false;
    let mut need_drop_and_reconcile = false;

    if let Some(dev) = device.as_mut() {
        match dev.read_battery() {
            Ok(bat) => {
                let was_sleeping = last_snap.is_sleeping;
                last_snap.battery = Some(bat);
                last_snap.is_sleeping = false;
                last_snap.connected = true;
                *offline_streak = 0;
                if was_sleeping {
                    // Mouse just woke up: sync active profile, DPI stage, and live rate too.
                    if let Ok(slot) = dev.get_current_profile() {
                        last_snap.active_profile_slot = slot;
                    }
                    if let Ok(dpi_idx) = dev.get_current_dpi_index() {
                        last_snap.active_dpi_idx = dpi_idx;
                    }
                    let (_, _, live_rr) = dev.read_report_rate_info();
                    last_snap.live_report_rate_idx = live_rr;
                    on_event(HwEvent::Snapshot(Box::new(last_snap.clone())));
                } else {
                    on_event(HwEvent::BatteryUpdated {
                        battery: Some(bat),
                        is_sleeping: false,
                        is_wired: last_snap.is_wired,
                        connected: true,
                    });
                }
            }
            Err(HidppError::DeviceSleeping | HidppError::Timeout) => {
                // If currently on wireless receiver, check whether USB-C cable was just plugged in!
                if dev.is_receiver()
                    && HidTransport::enumerate_logitech_long_channels()
                        .iter()
                        .any(|c| !c.is_receiver)
                {
                    need_wired_switch = true;
                } else {
                    // Keep last known battery %, flag sleeping, keep receiver handle open for instant wake.
                    last_snap.is_sleeping = true;
                    *offline_streak = offline_streak.saturating_add(1);
                    on_event(HwEvent::BatteryUpdated {
                        battery: last_snap.battery,
                        is_sleeping: true,
                        is_wired: last_snap.is_wired,
                        connected: last_snap.connected,
                    });
                }
            }
            Err(_) => {
                need_drop_and_reconcile = true;
            }
        }
    }

    if need_wired_switch {
        do_refresh(device, last_snap, lang, on_event, false);
        if device.is_some() && !last_snap.is_sleeping {
            *offline_streak = 0;
        }
    } else if need_drop_and_reconcile {
        *device = None;
        do_reconcile_connection(lang, device, last_snap, offline_streak, on_event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_charging_state_variants_and_labels() {
        assert_eq!(
            ChargingState::from_unified_byte(0),
            ChargingState::Discharging
        );
        assert!(!ChargingState::Discharging.is_charging());
        assert_eq!(
            ChargingState::from_unified_byte(1),
            ChargingState::Recharging
        );
        assert!(ChargingState::Recharging.is_charging());
        assert_eq!(
            ChargingState::from_unified_byte(2),
            ChargingState::AlmostFull
        );
        assert!(ChargingState::AlmostFull.is_charging());
        assert_eq!(ChargingState::from_unified_byte(3), ChargingState::Full);
        assert!(!ChargingState::Full.is_charging());
        assert_eq!(
            ChargingState::from_unified_byte(4),
            ChargingState::SlowRecharge
        );
        assert!(ChargingState::SlowRecharge.is_charging());
        assert_eq!(
            ChargingState::from_unified_byte(5),
            ChargingState::InvalidBattery
        );
        assert_eq!(
            ChargingState::from_unified_byte(6),
            ChargingState::ThermalError
        );
        assert_eq!(
            ChargingState::from_unified_byte(99),
            ChargingState::Unknown(99)
        );
        // Ensure plain VI + EN labels contain no emoji glyphs
        for code in 0..=7u8 {
            for lang in [Language::Vi, Language::En] {
                let lbl = ChargingState::from_unified_byte(code).label(lang);
                assert!(!lbl.is_empty());
                assert!(!lbl.contains('⚡'));
                assert!(!lbl.contains('✓'));
            }
        }
        assert_eq!(ChargingState::Recharging.label(Language::En), "Charging");
        assert_eq!(ChargingState::Full.label(Language::En), "Full");
    }

    #[test]
    fn test_parse_hidpp_notifications() {
        let dev = 0x01;
        let bat_idx = Some(0x06);
        let leg_idx = None;
        let wl_idx = Some(0x04);
        let obp_idx = Some(0x0F);

        // 1. Unified battery broadcast (0x1004, event 0, sw_id 0) -> 78%, Recharging
        let mut f = [0u8; 20];
        f[0] = 0x11;
        f[1] = dev;
        f[2] = 0x06;
        f[3] = 0x00;
        f[4] = 78;
        f[5] = 0x04;
        f[6] = 1;
        assert_eq!(
            parse_hidpp_notification(&f, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            Some(HidppNotification::Battery(BatteryInfo {
                percent: 78,
                level_flags: 0x04,
                charging: ChargingState::Recharging,
            }))
        );

        // 2. Normal request reply (sw_id != 0) MUST be ignored as unsolicited notification
        f[3] = 0x18;
        assert_eq!(
            parse_hidpp_notification(&f, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            None
        );

        // 3. Zero-glitch battery packet (0%, flags=0, discharging) MUST be filtered
        f[3] = 0x00;
        f[4] = 0;
        f[5] = 0;
        f[6] = 0;
        assert_eq!(
            parse_hidpp_notification(&f, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            None
        );

        // 4. WirelessDeviceStatus (0x1D4B) wake reconnection (0x01) -> LinkConnected
        let mut wl = [0u8; 20];
        wl[0] = 0x11;
        wl[1] = dev;
        wl[2] = 0x04;
        wl[3] = 0x00;
        wl[4] = 0x01;
        assert_eq!(
            parse_hidpp_notification(&wl, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            Some(HidppNotification::LinkConnected)
        );
        // Bit 0x40 set -> LinkDisconnected
        wl[4] = 0x40;
        assert_eq!(
            parse_hidpp_notification(&wl, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            Some(HidppNotification::LinkDisconnected)
        );

        // 5. HID++ 1.0 receiver link notifications (0x40 disconnect / 0x41 connect)
        let mut r10 = [0u8; 20];
        r10[0] = 0x10;
        r10[1] = dev;
        r10[2] = 0x40;
        r10[3] = 0x02;
        assert_eq!(
            parse_hidpp_notification(&r10, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            Some(HidppNotification::LinkDisconnected)
        );
        r10[2] = 0x41;
        r10[3] = 0x04;
        r10[4] = 0x00;
        assert_eq!(
            parse_hidpp_notification(&r10, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            Some(HidppNotification::LinkConnected)
        );

        // 6. Onboard profile changed (event 0) & DPI stage changed (event 1)
        let mut prof = [0u8; 20];
        prof[0] = 0x11;
        prof[1] = dev;
        prof[2] = 0x0F;
        prof[3] = 0x00;
        prof[4] = 0x00;
        prof[5] = 0x03;
        assert_eq!(
            parse_hidpp_notification(&prof, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            Some(HidppNotification::ActiveProfileChanged(3))
        );
        prof[3] = 0x10;
        prof[4] = 0x02;
        assert_eq!(
            parse_hidpp_notification(&prof, dev, bat_idx, leg_idx, wl_idx, obp_idx),
            Some(HidppNotification::ActiveDpiStageChanged(2))
        );
    }

    #[test]
    fn test_writable_profile_format_guard() {
        let mut snap = DeviceSnapshot::default();
        assert!(check_writable_profile_format(&snap).is_err());

        snap.onboard_desc = Some(OnboardDesc {
            memory_model_id: 1,
            profile_format_id: 0x04,
            macro_format_id: 1,
            profile_count: 5,
            profile_count_oob: 1,
            button_count: 5,
            sector_count: 8,
            sector_size: 255,
        });
        assert!(check_writable_profile_format(&snap).is_err());

        snap.onboard_desc.as_mut().unwrap().profile_format_id = 0x07;
        assert!(check_writable_profile_format(&snap).is_ok());
    }

    #[test]
    fn test_resolve_save_target_slot_and_compacted_dpi() {
        let dir = ProfileDirectory {
            raw: vec![0xFF; DEFAULT_SECTOR_SIZE],
            enabled: [true, false, true, false, false],
        };
        let mut sec1 = vec![0u8; DEFAULT_SECTOR_SIZE];
        sec1[2] = 0; // Compacted default DPI index 0
        let mut sec3 = vec![0u8; DEFAULT_SECTOR_SIZE];
        sec3[2] = 1; // Compacted default DPI index 1
        let encoded = vec![(1u16, sec1), (3u16, sec3)];

        // Disabled requested slot 2 falls back to current enabled slot 3 + its compacted DPI idx 1
        assert_eq!(
            resolve_save_target_slot_and_dpi(&dir, &encoded, 2, 3, 4),
            (3, 1)
        );
        // Enabled requested slot 1 uses compacted DPI idx 0 even if raw fallback was 3
        assert_eq!(
            resolve_save_target_slot_and_dpi(&dir, &encoded, 1, 3, 3),
            (1, 0)
        );
        // Disabled requested slot 2 + disabled current slot 4 falls back to slot 1
        assert_eq!(
            resolve_save_target_slot_and_dpi(&dir, &encoded, 2, 4, 2),
            (1, 0)
        );
    }

    #[test]
    fn test_validate_factory_backup_rejects_bad_crc() {
        let mut dir = vec![0xFFu8; DEFAULT_SECTOR_SIZE];
        crate::profile::write_sector_crc(&mut dir);
        let mut prof = vec![0x00u8; DEFAULT_SECTOR_SIZE];
        crate::profile::write_sector_crc(&mut prof);

        let good = config::FactoryBackup {
            unit_id: "test".into(),
            model_name: "test".into(),
            created_unix: 0,
            sector_size: DEFAULT_SECTOR_SIZE,
            directory_hex: config::encode_hex(&dir),
            profiles_hex: vec![(1, config::encode_hex(&prof))],
            rom_profile_hex: None,
        };
        assert!(validate_factory_backup(&good).is_ok());

        // Flip 1 bit in profile -> must reject before touching flash
        prof[10] ^= 0x01;
        let bad = config::FactoryBackup {
            profiles_hex: vec![(1, config::encode_hex(&prof))],
            ..good
        };
        assert!(validate_factory_backup(&bad).is_err());
    }

    #[test]
    fn test_quick_polling_rate_wired_and_wireless() {
        let mut raw = vec![0xFFu8; DEFAULT_SECTOR_SIZE];
        raw[0] = 5; // 4000 Hz wireless
        raw[1] = 3; // 1000 Hz wired
        raw[4..6].copy_from_slice(&800u16.to_le_bytes());
        raw[6..8].copy_from_slice(&800u16.to_le_bytes());
        raw[48..52].copy_from_slice(&crate::profile::ButtonBinding::LEFT_CLICK.to_bytes());
        crate::profile::write_sector_crc(&mut raw);
        let mut prof = OnboardProfile::from_bytes(1, raw).unwrap();

        // Wired quick-change caps to 1000 Hz (idx 3) and preserves wireless 4000 Hz (idx 5)
        let applied_wired = apply_quick_polling_rate(&mut prof, 6, true);
        assert_eq!(applied_wired, 3);
        assert_eq!(prof.wired_rate_idx, 3);
        assert_eq!(prof.wireless_rate_idx, 5);
        assert!(prof.sync_wired_rate);

        // Changing wired to 500 Hz (idx 2) preserves wireless 4000 Hz and clears sync flag
        let applied_wired2 = apply_quick_polling_rate(&mut prof, 2, true);
        assert_eq!(applied_wired2, 2);
        assert_eq!(prof.wired_rate_idx, 2);
        assert_eq!(prof.wireless_rate_idx, 5);
        assert!(!prof.sync_wired_rate);

        // Wireless quick-change updates wireless without clobbering independent wired rate
        let applied_wl = apply_quick_polling_rate(&mut prof, 6, false);
        assert_eq!(applied_wl, 6);
        assert_eq!(prof.wireless_rate_idx, 6);
        assert_eq!(prof.wired_rate_idx, 2);

        // With sync enabled, wireless caps wired to 1000 Hz
        prof.sync_wired_rate = true;
        apply_quick_polling_rate(&mut prof, 6, false);
        assert_eq!(prof.wireless_rate_idx, 6);
        assert_eq!(prof.wired_rate_idx, 3);
    }

    #[test]
    fn test_unified_battery_percent_and_localized_errors() {
        assert_eq!(unified_battery_percent(82, 0x04), 82);
        assert_eq!(unified_battery_percent(150, 0x08), 100);
        assert_eq!(unified_battery_percent(0, 8), 90);
        assert_eq!(unified_battery_percent(0, 4), 50);
        assert_eq!(unified_battery_percent(0, 2), 20);
        assert_eq!(unified_battery_percent(0, 1), 5);
        assert_eq!(unified_battery_percent(0, 0), 0);

        let snap = DeviceSnapshot::default_for_lang(Language::En);
        assert_eq!(snap.display_name, "No Logitech mouse connected");
        let err = check_writable_profile_format_lang(&snap, Language::En).unwrap_err();
        assert!(err.contains("onboard profile write"));
    }

    #[test]
    #[ignore]
    fn test_live_surface_mode_and_bhop() {
        let mut dev = HidppDevice::connect().expect("Failed to connect to live Logitech device");
        let orig_status = dev
            .read_mode_status()
            .expect("Failed to read 0x8090 mode status");
        let cfg = dev
            .read_mode_config()
            .expect("Failed to read 0x8090 mode config");
        let orig_surface = SurfaceMode::from_status1(orig_status.1).unwrap_or(SurfaceMode::Auto);
        let orig_lf = LightforceMode::from_status1(orig_status.1);
        println!(
            "Original 0x8090 status=({:02X}, {:02X}) cfg=({:02X}, {:02X}) -> SurfaceMode={:?}, LightforceMode={:?}",
            orig_status.0, orig_status.1, cfg.0, cfg.1, orig_surface, orig_lf
        );

        let matrix_res: Result<(), String> = (|| {
            for lf in [LightforceMode::Hybrid, LightforceMode::OpticalOnly] {
                let (verified_lf, raw_lf) = dev
                    .set_lightforce_mode(lf)
                    .map_err(|e| format!("set_lightforce_mode({:?}) failed: {:?}", lf, e))?;
                if verified_lf != lf {
                    return Err(format!("Expected {:?}, got {:?}", lf, verified_lf));
                }
                for surf in [SurfaceMode::Auto, SurfaceMode::On, SurfaceMode::Off] {
                    let (verified_s, raw_s) = dev
                        .set_surface_mode(surf)
                        .map_err(|e| format!("set_surface_mode({:?}) failed: {:?}", surf, e))?;
                    let expected_s1 = lf.to_status1_bits() | surf.to_status1_bits();
                    println!(
                        "Set Surface={:?}, LF={:?} -> readback status=({:02X}, {:02X}) [expected s1={:02X}]",
                        verified_s,
                        LightforceMode::from_status1(raw_s.1),
                        raw_s.0,
                        raw_s.1,
                        expected_s1
                    );
                    if raw_s.1 != expected_s1 {
                        return Err(format!(
                            "Field isolation failed for ({:?}, {:?}): expected s1=0x{:02X}, got 0x{:02X} (after lf raw={:02X})",
                            surf, lf, expected_s1, raw_s.1, raw_lf.1
                        ));
                    }
                }
            }
            Ok(())
        })();

        // Always restore original hardware states regardless of matrix outcome
        let _ = dev.set_surface_mode(orig_surface);
        let _ = dev.set_lightforce_mode(orig_lf);

        if let Err(err) = matrix_res {
            panic!("{}", err);
        }
        let restored = dev.read_mode_status().expect("readback after restore");
        assert_eq!(restored.1, orig_status.1);

        let bhop = dev.read_bunny_hopping();
        println!("Live BHOP (0x80E0 fn1) readback: {:?}", bhop);
        assert!(bhop.is_some(), "PRO X 2 should expose 0x80E0 BunnyHopping");

        // Verify 0x8061 live report rate matches connection type
        let (wl_mask, wired_mask, live_idx) = dev.read_report_rate_info();
        println!(
            "0x8061 masks: wireless=0x{:04X}, wired=0x{:04X}, live_idx={} ({}Hz), is_receiver={}",
            wl_mask,
            wired_mask,
            live_idx,
            crate::profile::report_rate_hz(live_idx),
            dev.is_receiver()
        );
        assert!(wl_mask >= 0x000F);
        assert!(wired_mask >= 0x000F);

        // Verify overlapped wait_event_or_report wakes immediately on WinEvent (< 150ms)
        let evt = Arc::new(WinEvent::new());
        let evt2 = Arc::clone(&evt);
        let t0 = Instant::now();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            evt2.signal();
        });
        let outcome = dev.wait_event_or_report(evt.raw(), 2000);
        let elapsed = t0.elapsed();
        handle.join().unwrap();
        println!(
            "wait_event_or_report returned {:?} in {:?}",
            outcome, elapsed
        );
        assert!(
            matches!(
                outcome,
                WaitOutcome::CommandReady
                    | WaitOutcome::CommandAndReport(_)
                    | WaitOutcome::Report(_)
            ),
            "Expected fast wakeup, got {:?}",
            outcome
        );
        assert!(
            elapsed < Duration::from_millis(250),
            "Wakeup took too long: {:?}",
            elapsed
        );
    }
}
