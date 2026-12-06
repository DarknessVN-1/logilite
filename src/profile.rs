use crate::config::Language;
use serde::{Deserialize, Serialize};

pub const REPORT_RATES_HZ: [u16; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
pub const DEFAULT_SECTOR_SIZE: usize = 255;

pub fn report_rate_hz(idx: u8) -> u16 {
    REPORT_RATES_HZ.get(idx as usize).copied().unwrap_or(1000)
}

pub fn report_rate_latency_label(idx: u8) -> &'static str {
    match idx {
        0 => "8 ms",
        1 => "4 ms",
        2 => "2 ms",
        3 => "1 ms",
        4 => "0.5 ms",
        5 => "0.25 ms",
        6 => "0.125 ms",
        _ => "1 ms",
    }
}

/// CRC16-CCITT (polynomial 0x1021, initial value 0xFFFF) used by Logitech 0x8100 sectors.
pub fn crc16_ccitt(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

pub fn verify_sector_crc(sector: &[u8]) -> bool {
    if sector.len() < 4 {
        return false;
    }
    let calc = crc16_ccitt(&sector[..sector.len() - 2]);
    let stored = u16::from_be_bytes([sector[sector.len() - 2], sector[sector.len() - 1]]);
    calc == stored
}

pub fn write_sector_crc(sector: &mut [u8]) {
    let len = sector.len();
    if len >= 4 {
        let crc = crc16_ccitt(&sector[..len - 2]);
        let bytes = crc.to_be_bytes();
        sector[len - 2] = bytes[0];
        sector[len - 1] = bytes[1];
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiRange {
    pub min: u16,
    pub max: u16,
    pub step: u16,
}

/// Verified HERO 2 sensor DPI step ranges read from PRO X 2 (`0x2202 f2`).
pub fn hero2_default_dpi_ranges() -> Vec<DpiRange> {
    vec![
        DpiRange {
            min: 100,
            max: 200,
            step: 1,
        },
        DpiRange {
            min: 200,
            max: 500,
            step: 2,
        },
        DpiRange {
            min: 500,
            max: 1000,
            step: 5,
        },
        DpiRange {
            min: 1000,
            max: 2000,
            step: 10,
        },
        DpiRange {
            min: 2000,
            max: 5000,
            step: 20,
        },
        DpiRange {
            min: 5000,
            max: 10000,
            step: 50,
        },
        DpiRange {
            min: 10000,
            max: 20000,
            step: 100,
        },
        DpiRange {
            min: 20000,
            max: 32000,
            step: 125,
        },
        DpiRange {
            min: 32000,
            max: 44000,
            step: 200,
        },
    ]
}

/// Parses big-endian u16 tokens from concatenated `0x2202 f2` responses:
/// sequence is `[min, 0xE000|step1, bound1, 0xE000|step2, bound2, ..., 0x0000]`.
pub fn parse_dpi_ranges(stream: &[u8]) -> Vec<DpiRange> {
    let mut tokens = Vec::new();
    for &[hi, lo] in stream.as_chunks::<2>().0 {
        let v = u16::from_be_bytes([hi, lo]);
        if v == 0 {
            break;
        }
        tokens.push(v);
    }
    let mut ranges = Vec::new();
    let mut cur_min: Option<u16> = None;
    let mut cur_step: Option<u16> = None;
    for tok in tokens {
        if tok >= 0xE000 {
            cur_step = Some(tok - 0xE000);
        } else if let (Some(mn), Some(st)) = (cur_min, cur_step) {
            if st > 0 && tok > mn {
                ranges.push(DpiRange {
                    min: mn,
                    max: tok,
                    step: st,
                });
            }
            cur_min = Some(tok);
            cur_step = None;
        } else {
            cur_min = Some(tok);
        }
    }
    if ranges.is_empty() {
        hero2_default_dpi_ranges()
    } else {
        ranges
    }
}

/// Returns the hardware DPI step size for the tier containing `dpi`.
pub fn dpi_step_at(dpi: u16, ranges: &[DpiRange]) -> u16 {
    let fallback;
    let list = if ranges.is_empty() {
        fallback = hero2_default_dpi_ranges();
        &fallback[..]
    } else {
        ranges
    };
    let min_all = list.first().map(|r| r.min).unwrap_or(100);
    let max_all = list.last().map(|r| r.max).unwrap_or(44000);
    let clamped = dpi.clamp(min_all, max_all);
    for r in list {
        if clamped >= r.min && clamped <= r.max {
            return r.step.max(1);
        }
    }
    50
}

/// Clamps and rounds `raw` DPI to the exact nearest hardware-supported step.
pub fn snap_dpi(raw: u16, ranges: &[DpiRange]) -> u16 {
    let fallback;
    let list = if ranges.is_empty() {
        fallback = hero2_default_dpi_ranges();
        &fallback[..]
    } else {
        ranges
    };
    let min_all = list.first().map(|r| r.min).unwrap_or(100);
    let max_all = list.last().map(|r| r.max).unwrap_or(44000);
    let clamped = raw.clamp(min_all, max_all);

    for r in list {
        if clamped >= r.min && clamped <= r.max {
            let step = r.step.max(1) as u32;
            let offset = (clamped - r.min) as u32;
            let snapped_off = ((offset + step / 2) / step) * step;
            let candidate = (r.min as u32 + snapped_off).min(r.max as u32) as u16;
            return candidate;
        }
    }
    clamped
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum SurfaceMode {
    Auto = 0x00,
    On = 0x01,
    Off = 0x02,
}

impl SurfaceMode {
    /// Bits `1..=2` in HID++ `0x8090` `status1` encode Gaming Surface Mode (`0=Auto, 1=On, 2=Off`).
    pub const STATUS1_MASK: u8 = 0x06;

    pub fn from_status1(b: u8) -> Option<Self> {
        match (b & Self::STATUS1_MASK) >> 1 {
            0x00 => Some(Self::Auto),
            0x01 => Some(Self::On),
            0x02 => Some(Self::Off),
            _ => None,
        }
    }

    pub fn to_status1_bits(self) -> u8 {
        (self as u8) << 1
    }

    /// Replaces Gaming Surface Mode bits (`1..=2`) while preserving LIGHTFORCE bit 0 and upper bits.
    pub fn apply_to_status1(self, current: u8) -> u8 {
        (current & !Self::STATUS1_MASK) | self.to_status1_bits()
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Auto => lang.pick("Tự động", "Auto"),
            Self::On => lang.pick("Bật", "On"),
            Self::Off => lang.pick("Tắt", "Off"),
        }
    }

    pub fn label_vi(self) -> &'static str {
        self.label(Language::Vi)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum LightforceMode {
    OpticalOnly = 0x00,
    Hybrid = 0x01,
}

impl LightforceMode {
    /// Bit `0` in HID++ `0x8090` `status1` encodes LIGHTFORCE switch mode (`0=Optical Only, 1=Hybrid`).
    pub const STATUS1_MASK: u8 = 0x01;

    pub fn from_status1(b: u8) -> Self {
        if (b & Self::STATUS1_MASK) != 0 {
            Self::Hybrid
        } else {
            Self::OpticalOnly
        }
    }

    pub fn to_status1_bits(self) -> u8 {
        self as u8
    }

    /// Replaces LIGHTFORCE bit (`0`) while preserving Gaming Surface Mode bits (`1..=2`) and upper bits.
    pub fn apply_to_status1(self, current: u8) -> u8 {
        (current & !Self::STATUS1_MASK) | self.to_status1_bits()
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::OpticalOnly => lang.pick("Chỉ quang học", "Optical Only"),
            Self::Hybrid => lang.pick("Chế độ Lai (Tiết kiệm pin)", "Hybrid (Power Save)"),
        }
    }

    pub fn short_label(self, lang: Language) -> &'static str {
        match self {
            Self::OpticalOnly => lang.pick("Chỉ quang học", "Optical Only"),
            Self::Hybrid => lang.pick("Chế độ Lai", "Hybrid"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Lod {
    Low = 1,
    Medium = 2,
    High = 3,
}

impl Lod {
    pub fn from_byte(b: u8) -> Self {
        match b {
            1 => Lod::Low,
            3 => Lod::High,
            _ => Lod::Medium,
        }
    }

    pub fn as_byte(self) -> u8 {
        self as u8
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Lod::Low => lang.pick("Thấp", "Low"),
            Lod::Medium => lang.pick("Trung bình", "Medium"),
            Lod::High => lang.pick("Cao", "High"),
        }
    }

    pub fn label_vi(self) -> &'static str {
        self.label(Language::Vi)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiStage {
    pub enabled: bool,
    pub dpi_x: u16,
    pub dpi_y: u16,
    pub lod: Lod,
}

impl Default for DpiStage {
    fn default() -> Self {
        Self {
            enabled: true,
            dpi_x: 800,
            dpi_y: 800,
            lod: Lod::Medium,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum SpecialAction {
    Disabled = 0x00,
    TiltLeft = 0x01,
    TiltRight = 0x02,
    NextDpi = 0x03,
    PrevDpi = 0x04,
    CycleDpi = 0x05,
    DefaultDpi = 0x06,
    ShiftDpi = 0x07,
    NextProfile = 0x08,
    PrevProfile = 0x09,
    CycleProfile = 0x0A,
    GShift = 0x0B,
    ScrollDown = 0x10,
    ScrollUp = 0x11,
}

impl SpecialAction {
    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            0x00 => Some(Self::Disabled),
            0x01 => Some(Self::TiltLeft),
            0x02 => Some(Self::TiltRight),
            0x03 => Some(Self::NextDpi),
            0x04 => Some(Self::PrevDpi),
            0x05 => Some(Self::CycleDpi),
            0x06 => Some(Self::DefaultDpi),
            0x07 => Some(Self::ShiftDpi),
            0x08 => Some(Self::NextProfile),
            0x09 => Some(Self::PrevProfile),
            0x0A => Some(Self::CycleProfile),
            0x0B => Some(Self::GShift),
            0x10 => Some(Self::ScrollDown),
            0x11 => Some(Self::ScrollUp),
            _ => None,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Disabled => lang.pick("Tắt nút", "Disabled"),
            Self::TiltLeft => lang.pick("Cuộn ngang trái", "Tilt Left"),
            Self::TiltRight => lang.pick("Cuộn ngang phải", "Tilt Right"),
            Self::NextDpi => lang.pick("Tăng DPI (+)", "DPI Up (+)"),
            Self::PrevDpi => lang.pick("Giảm DPI (-)", "DPI Down (-)"),
            Self::CycleDpi => lang.pick("Chuyển vòng DPI", "Cycle DPI"),
            Self::DefaultDpi => lang.pick("Về DPI mặc định", "Default DPI"),
            Self::ShiftDpi => lang.pick("Giữ giảm tâm (DPI Shift)", "DPI Shift"),
            Self::NextProfile => lang.pick("Chế độ kế tiếp", "Next Profile"),
            Self::PrevProfile => lang.pick("Chế độ trước đó", "Previous Profile"),
            Self::CycleProfile => lang.pick("Đổi vòng chế độ", "Cycle Profile"),
            Self::GShift => "G-Shift",
            Self::ScrollDown => lang.pick("Cuộn xuống", "Scroll Down"),
            Self::ScrollUp => lang.pick("Cuộn lên", "Scroll Up"),
        }
    }

    pub fn label_vi(self) -> &'static str {
        self.label(Language::Vi)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ButtonBinding {
    MouseButton(u16),
    Keyboard { mods: u8, key: u8 },
    Consumer(u16),
    Special(SpecialAction),
    Unknown([u8; 4]),
}

impl ButtonBinding {
    pub const LEFT_CLICK: Self = Self::MouseButton(0x0001);
    pub const RIGHT_CLICK: Self = Self::MouseButton(0x0002);
    pub const MIDDLE_CLICK: Self = Self::MouseButton(0x0004);
    pub const BACK: Self = Self::MouseButton(0x0008);
    pub const FORWARD: Self = Self::MouseButton(0x0010);

    pub fn from_bytes(b: [u8; 4]) -> Self {
        match (b[0], b[1]) {
            (0x80, 0x00) | (0xFF, _) => Self::Special(SpecialAction::Disabled),
            (0x80, 0x01) => Self::MouseButton(u16::from_be_bytes([b[2], b[3]])),
            (0x80, 0x02) => Self::Keyboard {
                mods: b[2],
                key: b[3],
            },
            (0x80, 0x03) => Self::Consumer(u16::from_be_bytes([b[2], b[3]])),
            (0x90, code) => {
                if let Some(act) = SpecialAction::from_byte(code) {
                    Self::Special(act)
                } else {
                    Self::Unknown(b)
                }
            }
            _ => Self::Unknown(b),
        }
    }

    pub fn to_bytes(self) -> [u8; 4] {
        match self {
            Self::MouseButton(mask) => {
                let m = mask.to_be_bytes();
                [0x80, 0x01, m[0], m[1]]
            }
            Self::Keyboard { mods, key } => [0x80, 0x02, mods, key],
            Self::Consumer(usage) => {
                let u = usage.to_be_bytes();
                [0x80, 0x03, u[0], u[1]]
            }
            Self::Special(SpecialAction::Disabled) => [0x80, 0x00, 0x00, 0x00],
            Self::Special(act) => [0x90, act as u8, 0x00, 0xFF],
            Self::Unknown(raw) => raw,
        }
    }

    pub fn label(&self, lang: Language) -> String {
        match *self {
            Self::MouseButton(0x0001) => lang
                .pick("Chuột trái (Left Click)", "Left Click (Primary)")
                .into(),
            Self::MouseButton(0x0002) => lang
                .pick("Chuột phải (Right Click)", "Right Click (Secondary)")
                .into(),
            Self::MouseButton(0x0004) => lang
                .pick("Chuột giữa (Middle Click)", "Middle Click (Wheel)")
                .into(),
            Self::MouseButton(0x0008) => lang.pick("Quay lại (Back / M4)", "Back (M4)").into(),
            Self::MouseButton(0x0010) => {
                lang.pick("Tiến tới (Forward / M5)", "Forward (M5)").into()
            }
            Self::MouseButton(m) => match lang {
                Language::Vi => format!("Nút chuột (0x{:04X})", m),
                Language::En => format!("Mouse Button (0x{:04X})", m),
            },
            Self::Special(act) => act.label(lang).into(),
            Self::Consumer(0x00CD) => lang
                .pick("Media: Phát / Tạm dừng", "Media: Play / Pause")
                .into(),
            Self::Consumer(0x00B5) => lang.pick("Media: Bài kế tiếp", "Media: Next Track").into(),
            Self::Consumer(0x00B6) => lang
                .pick("Media: Bài trước", "Media: Previous Track")
                .into(),
            Self::Consumer(0x00E2) => lang.pick("Media: Tắt tiếng (Mute)", "Media: Mute").into(),
            Self::Consumer(0x00E9) => lang.pick("Media: Tăng âm lượng", "Media: Volume Up").into(),
            Self::Consumer(0x00EA) => lang
                .pick("Media: Giảm âm lượng", "Media: Volume Down")
                .into(),
            Self::Consumer(u) => format!("Media (0x{:04X})", u),
            Self::Keyboard { mods, key } => format_hid_shortcut_lang(mods, key, lang),
            Self::Unknown(raw) => match lang {
                Language::Vi => format!(
                    "Tùy chỉnh gốc ({:02X} {:02X} {:02X} {:02X})",
                    raw[0], raw[1], raw[2], raw[3]
                ),
                Language::En => format!(
                    "Raw Action ({:02X} {:02X} {:02X} {:02X})",
                    raw[0], raw[1], raw[2], raw[3]
                ),
            },
        }
    }

    pub fn label_vi(&self) -> String {
        self.label(Language::Vi)
    }
}

pub const HID_KEY_CHOICES: &[(u8, &str)] = &[
    (0x04, "A"),
    (0x05, "B"),
    (0x06, "C"),
    (0x07, "D"),
    (0x08, "E"),
    (0x09, "F"),
    (0x0A, "G"),
    (0x0B, "H"),
    (0x0C, "I"),
    (0x0D, "J"),
    (0x0E, "K"),
    (0x0F, "L"),
    (0x10, "M"),
    (0x11, "N"),
    (0x12, "O"),
    (0x13, "P"),
    (0x14, "Q"),
    (0x15, "R"),
    (0x16, "S"),
    (0x17, "T"),
    (0x18, "U"),
    (0x19, "V"),
    (0x1A, "W"),
    (0x1B, "X"),
    (0x1C, "Y"),
    (0x1D, "Z"),
    (0x1E, "1"),
    (0x1F, "2"),
    (0x20, "3"),
    (0x21, "4"),
    (0x22, "5"),
    (0x23, "6"),
    (0x24, "7"),
    (0x25, "8"),
    (0x26, "9"),
    (0x27, "0"),
    (0x28, "Enter"),
    (0x29, "Esc"),
    (0x2A, "Backspace"),
    (0x2B, "Tab"),
    (0x2C, "Space"),
    (0x3A, "F1"),
    (0x3B, "F2"),
    (0x3C, "F3"),
    (0x3D, "F4"),
    (0x3E, "F5"),
    (0x3F, "F6"),
    (0x40, "F7"),
    (0x41, "F8"),
    (0x42, "F9"),
    (0x43, "F10"),
    (0x44, "F11"),
    (0x45, "F12"),
    (0x49, "Insert"),
    (0x4A, "Home"),
    (0x4B, "Page Up"),
    (0x4C, "Delete"),
    (0x4D, "End"),
    (0x4E, "Page Down"),
    (0x4F, "Right Arrow"),
    (0x50, "Left Arrow"),
    (0x51, "Down Arrow"),
    (0x52, "Up Arrow"),
];

pub fn hid_key_name(key: u8) -> String {
    for &(code, name) in HID_KEY_CHOICES {
        if code == key {
            return name.to_string();
        }
    }
    format!("HID 0x{:02X}", key)
}

pub fn format_hid_shortcut(mods: u8, key: u8) -> String {
    format_hid_shortcut_lang(mods, key, Language::Vi)
}

pub fn format_hid_shortcut_lang(mods: u8, key: u8, lang: Language) -> String {
    let mut parts = Vec::new();
    if (mods & 0x01) != 0 {
        parts.push("Ctrl".to_string());
    }
    if (mods & 0x02) != 0 {
        parts.push("Shift".to_string());
    }
    if (mods & 0x04) != 0 {
        parts.push("Alt".to_string());
    }
    if (mods & 0x08) != 0 {
        parts.push("Win".to_string());
    }
    if (mods & 0x10) != 0 {
        parts.push("RCtrl".to_string());
    }
    if (mods & 0x20) != 0 {
        parts.push("RShift".to_string());
    }
    if (mods & 0x40) != 0 {
        parts.push("RAlt".to_string());
    }
    if (mods & 0x80) != 0 {
        parts.push("RWin".to_string());
    }
    if key != 0 {
        parts.push(hid_key_name(key));
    }
    if parts.is_empty() {
        lang.pick("Phím trống", "Empty Key").into()
    } else {
        match lang {
            Language::Vi => format!("Phím: {}", parts.join(" + ")),
            Language::En => format!("Key: {}", parts.join(" + ")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileDirectory {
    pub raw: Vec<u8>,
    pub enabled: [bool; 5],
}

impl ProfileDirectory {
    pub fn from_bytes(raw: Vec<u8>) -> Self {
        let mut enabled = [false; 5];
        for (slot, en) in enabled.iter_mut().enumerate() {
            let off = slot * 4;
            if off + 3 < raw.len() {
                *en = raw[off + 2] != 0;
            }
        }
        enabled[0] = true; // Slot 1 is always enabled
        Self { raw, enabled }
    }

    pub fn to_sector_bytes(&self) -> Vec<u8> {
        let mut out = if self.raw.len() >= DEFAULT_SECTOR_SIZE {
            self.raw.clone()
        } else {
            vec![0xFF; DEFAULT_SECTOR_SIZE]
        };
        for (slot, &en) in self.enabled.iter().enumerate() {
            let off = slot * 4;
            out[off] = 0x00;
            out[off + 1] = (slot + 1) as u8;
            out[off + 2] = if slot == 0 || en { 1 } else { 0 };
            // Preserve existing byte 3 (0xFF on slots 0..3, 0x00 on slot 4 in factory dump)
        }
        // Keep terminator 0xFFFF at offset 20..22 if uninitialized
        if self.raw.len() < 22 {
            out[20] = 0xFF;
            out[21] = 0xFF;
        }
        write_sector_crc(&mut out);
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnboardProfile {
    pub slot: u8, // 1..=5
    pub raw: Vec<u8>,
    pub wireless_rate_idx: u8,
    pub wired_rate_idx: u8,
    pub sync_wired_rate: bool,
    pub default_dpi_idx: u8,
    pub shift_dpi_idx: u8,
    pub stages: [DpiStage; 5],
    /// Scroll wheel anti-accidental / BHOP filter timeout (100..=1000 ms in 100ms steps), stored in Format 0x07 byte 37.
    #[serde(default)]
    pub bhop_timeout_ms: Option<u16>,
    pub power_save_sec: u16,
    pub power_off_sec: u16,
    pub buttons: [ButtonBinding; 5],
}

impl OnboardProfile {
    pub fn from_bytes(slot: u8, raw: Vec<u8>) -> Result<Self, String> {
        if raw.len() < 68 {
            return Err(format!("Sector too short ({} bytes)", raw.len()));
        }
        let wireless_rate_idx = raw[0].min(6);
        let wired_rate_idx = raw[1].min(3);
        let sync_wired_rate = wired_rate_idx == wireless_rate_idx.min(3);
        let default_dpi_idx = raw[2].min(4);
        let shift_dpi_idx = raw[3].min(4);

        let mut stages = [DpiStage::default(); 5];
        for (i, stage) in stages.iter_mut().enumerate() {
            let off = 4 + i * 5;
            let dpi_x = u16::from_le_bytes([raw[off], raw[off + 1]]);
            let dpi_y = u16::from_le_bytes([raw[off + 2], raw[off + 3]]);
            let lod_byte = raw[off + 4];
            if dpi_x == 0 && dpi_y == 0 {
                *stage = DpiStage {
                    enabled: false,
                    dpi_x: 800,
                    dpi_y: 800,
                    lod: Lod::Medium,
                };
            } else {
                *stage = DpiStage {
                    enabled: true,
                    dpi_x,
                    dpi_y: if dpi_y == 0 { dpi_x } else { dpi_y },
                    lod: Lod::from_byte(lod_byte),
                };
            }
        }
        if !stages.iter().any(|s| s.enabled) {
            stages[0].enabled = true;
        }

        let bhop_timeout_ms = (!matches!(raw[37], 0x00 | 0xFF)).then(|| (raw[37] as u16) * 10);
        let power_save_sec = u16::from_le_bytes([raw[44], raw[45]]).clamp(10, 1800);
        let power_off_sec =
            u16::from_le_bytes([raw[46], raw[47]]).clamp(power_save_sec.max(30), 3600);

        let mut buttons = [
            ButtonBinding::LEFT_CLICK,
            ButtonBinding::RIGHT_CLICK,
            ButtonBinding::MIDDLE_CLICK,
            ButtonBinding::BACK,
            ButtonBinding::FORWARD,
        ];
        for (b, btn) in buttons.iter_mut().enumerate() {
            let off = 48 + b * 4;
            *btn = ButtonBinding::from_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
        }

        Ok(Self {
            slot,
            raw,
            wireless_rate_idx,
            wired_rate_idx,
            sync_wired_rate,
            default_dpi_idx,
            shift_dpi_idx,
            stages,
            bhop_timeout_ms,
            power_save_sec,
            power_off_sec,
            buttons,
        })
    }

    pub fn enabled_stage_count(&self) -> usize {
        self.stages.iter().filter(|s| s.enabled).count().max(1)
    }

    pub fn active_default_dpi(&self) -> u16 {
        let idx = (self.default_dpi_idx as usize).min(4);
        if self.stages[idx].enabled {
            self.stages[idx].dpi_x
        } else {
            self.stages
                .iter()
                .find(|s| s.enabled)
                .map(|s| s.dpi_x)
                .unwrap_or(800)
        }
    }

    pub fn has_left_click(&self) -> bool {
        self.buttons.contains(&ButtonBinding::LEFT_CLICK)
    }

    /// Normalizes imported or edited profile parameters to safe hardware bounds.
    pub fn sanitize(&mut self, ranges: &[DpiRange]) {
        self.slot = self.slot.clamp(1, 5);
        self.wireless_rate_idx = self.wireless_rate_idx.min(6);
        self.wired_rate_idx = if self.sync_wired_rate {
            self.wireless_rate_idx.min(3)
        } else {
            self.wired_rate_idx.min(3)
        };
        self.default_dpi_idx = self.default_dpi_idx.min(4);
        self.shift_dpi_idx = self.shift_dpi_idx.min(4);

        for st in &mut self.stages {
            st.dpi_x = snap_dpi(st.dpi_x, ranges);
            st.dpi_y = snap_dpi(st.dpi_y, ranges);
        }
        if !self.stages.iter().any(|s| s.enabled) {
            self.stages[0].enabled = true;
        }
        let first_enabled = self.stages.iter().position(|s| s.enabled).unwrap_or(0) as u8;
        if !self.stages[self.default_dpi_idx as usize].enabled {
            self.default_dpi_idx = first_enabled;
        }
        if !self.stages[self.shift_dpi_idx as usize].enabled {
            self.shift_dpi_idx = first_enabled;
        }
        if let Some(ms) = self.bhop_timeout_ms {
            let snapped = ((ms.clamp(100, 1000) + 50) / 100) * 100;
            self.bhop_timeout_ms = Some(snapped);
        }
        self.power_save_sec = self.power_save_sec.clamp(10, 1800);
        self.power_off_sec = self.power_off_sec.clamp(self.power_save_sec.max(30), 3600);
    }

    /// Packs modified settings back into the original 255-byte sector buffer (preserving
    /// unknown/factory tail calibration bytes) and recomputes CRC16-CCITT.
    pub fn to_sector_bytes(&self, ranges: &[DpiRange]) -> Result<Vec<u8>, String> {
        self.to_sector_bytes_lang(ranges, Language::Vi)
    }

    /// Localized variant of [`Self::to_sector_bytes`].
    pub fn to_sector_bytes_lang(
        &self,
        ranges: &[DpiRange],
        lang: Language,
    ) -> Result<Vec<u8>, String> {
        if !self.has_left_click() {
            return Err(lang
                .pick(
                    "An toàn: Phải có ít nhất 1 nút được gán 'Chuột trái (Left Click)' trước khi lưu!",
                    "Safety guard: At least one button must remain mapped to 'Left Click' before saving!",
                )
                .into());
        }

        let mut out = if self.raw.len() >= DEFAULT_SECTOR_SIZE {
            self.raw.clone()
        } else {
            return Err(lang
                .pick(
                    "Thiếu bộ đệm sector gốc (cần đọc từ chuột hoặc ROM 0x0101 trước)",
                    "Missing original sector buffer (read from mouse or ROM 0x0101 first)",
                )
                .into());
        };

        let wireless = self.wireless_rate_idx.min(6);
        let wired = if self.sync_wired_rate {
            wireless.min(3)
        } else {
            self.wired_rate_idx.min(3)
        };

        // Pack enabled stages contiguously at indices 0..num_enabled so firmware DPI cycle
        // never lands on an empty/zero slot.
        let mut active_stages: Vec<(usize, DpiStage)> = Vec::new();
        for (orig_idx, st) in self.stages.iter().enumerate() {
            if st.enabled {
                active_stages.push((orig_idx, *st));
            }
        }
        if active_stages.is_empty() {
            return Err(lang
                .pick(
                    "Phải bật ít nhất 1 mức DPI!",
                    "At least 1 DPI stage must be enabled!",
                )
                .into());
        }

        let map_idx = |orig: u8| -> u8 {
            active_stages
                .iter()
                .position(|(i, _)| *i == orig as usize)
                .unwrap_or(0) as u8
        };

        out[0] = wireless;
        out[1] = wired;
        out[2] = map_idx(self.default_dpi_idx);
        out[3] = map_idx(self.shift_dpi_idx);

        for slot_i in 0..5 {
            let off = 4 + slot_i * 5;
            if let Some((_, st)) = active_stages.get(slot_i) {
                let dx = snap_dpi(st.dpi_x, ranges).to_le_bytes();
                let dy = snap_dpi(st.dpi_y, ranges).to_le_bytes();
                out[off] = dx[0];
                out[off + 1] = dx[1];
                out[off + 2] = dy[0];
                out[off + 3] = dy[1];
                out[off + 4] = st.lod.as_byte();
            } else {
                out[off..off + 5].copy_from_slice(&[0, 0, 0, 0, 0]);
            }
        }

        // Format 0x07 byte 37: BHOP scroll filter timeout in 10ms units (10..=100 = 100..=1000 ms)
        match self.bhop_timeout_ms {
            Some(ms) => {
                let snapped = ((ms.clamp(100, 1000) + 50) / 100) * 100;
                out[37] = (snapped / 10) as u8;
            }
            None => {
                // Preserve factory 0xFF if already unset/off so unchanged sectors keep exact CRC
                if !matches!(out[37], 0x00 | 0xFF) {
                    out[37] = 0x00;
                }
            }
        }

        let ps_val = self.power_save_sec.clamp(10, 1800);
        let po_val = self.power_off_sec.clamp(ps_val.max(30), 3600);
        let ps = ps_val.to_le_bytes();
        let po = po_val.to_le_bytes();
        out[44] = ps[0];
        out[45] = ps[1];
        out[46] = po[0];
        out[47] = po[1];

        for (b, btn) in self.buttons.iter().enumerate() {
            let off = 48 + b * 4;
            let bytes = btn.to_bytes();
            out[off..off + 4].copy_from_slice(&bytes);
        }

        write_sector_crc(&mut out);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_hex(s: &str) -> Vec<u8> {
        let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        (0..clean.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).unwrap())
            .collect()
    }

    fn captured_sec_0000() -> Vec<u8> {
        let mut v = vec![0xFFu8; 255];
        let head = decode_hex("000101ff000200ff000300ff000400ff00050000ffff0000");
        v[0..head.len()].copy_from_slice(&head);
        v[253] = 0xA3;
        v[254] = 0x44;
        v
    }

    fn captured_sec_0001() -> Vec<u8> {
        let mut v = vec![0xFFu8; 255];
        let head = decode_hex(
            "030300002003200302b004b0040240064006026009600902800c800c02000000\
             00ff00ffffffffffffffffff3c002c0180010001800100028001000480010008\
             80010010",
        );
        v[0..head.len()].copy_from_slice(&head);
        let tail = decode_hex(
            "0300000000001f400000000300000000001f400000000300000000001f403200\
             000300000000001f403200000384db",
        );
        let start = 255 - tail.len();
        v[start..255].copy_from_slice(&tail);
        v
    }

    #[test]
    fn test_crc16_matches_real_hardware_sectors() {
        let sec0 = captured_sec_0000();
        assert_eq!(crc16_ccitt(&sec0[..253]), 0xA344);
        assert!(verify_sector_crc(&sec0));

        let sec1 = captured_sec_0001();
        assert_eq!(crc16_ccitt(&sec1[..253]), 0x84DB);
        assert!(verify_sector_crc(&sec1));
    }

    #[test]
    fn test_profile_format_07_exact_roundtrip() {
        let raw = captured_sec_0001();
        let prof = OnboardProfile::from_bytes(1, raw.clone()).unwrap();
        assert_eq!(prof.wireless_rate_idx, 3); // 1000Hz
        assert_eq!(prof.wired_rate_idx, 3);
        assert_eq!(prof.default_dpi_idx, 0);
        assert_eq!(prof.stages[0].dpi_x, 800);
        assert_eq!(prof.stages[1].dpi_x, 1200);
        assert_eq!(prof.stages[2].dpi_x, 1600);
        assert_eq!(prof.stages[3].dpi_x, 2400);
        assert_eq!(prof.stages[4].dpi_x, 3200);
        assert_eq!(prof.stages[0].lod, Lod::Medium);
        assert_eq!(prof.power_save_sec, 60);
        assert_eq!(prof.power_off_sec, 300);
        assert_eq!(prof.buttons[0], ButtonBinding::LEFT_CLICK);
        assert_eq!(prof.buttons[4], ButtonBinding::FORWARD);

        let rebuilt = prof.to_sector_bytes(&hero2_default_dpi_ranges()).unwrap();
        assert_eq!(
            rebuilt, raw,
            "Round-trip must preserve every single byte + CRC 0x84DB"
        );
    }

    #[test]
    fn test_directory_exact_roundtrip() {
        let raw = captured_sec_0000();
        let dir = ProfileDirectory::from_bytes(raw.clone());
        assert_eq!(dir.enabled, [true, false, false, false, false]);
        assert_eq!(dir.to_sector_bytes(), raw);
    }

    #[test]
    fn test_profile_mutations_and_left_click_guard() {
        let raw = captured_sec_0001();
        let mut prof = OnboardProfile::from_bytes(1, raw).unwrap();
        prof.wireless_rate_idx = 6; // 8000 Hz
        prof.sync_wired_rate = true; // auto-caps wired to 1000 Hz (3)
        prof.stages[0].dpi_x = 1600;
        prof.stages[0].dpi_y = 1400;
        prof.stages[0].lod = Lod::Low;
        prof.stages[3].enabled = false;
        prof.stages[4].enabled = false;
        prof.buttons[3] = ButtonBinding::Special(SpecialAction::CycleDpi);
        prof.buttons[4] = ButtonBinding::Keyboard {
            mods: 0x01,
            key: 0x06,
        }; // Ctrl+C

        let bytes = prof.to_sector_bytes(&hero2_default_dpi_ranges()).unwrap();
        assert!(verify_sector_crc(&bytes));
        let parsed = OnboardProfile::from_bytes(1, bytes).unwrap();
        assert_eq!(parsed.wireless_rate_idx, 6);
        assert_eq!(parsed.wired_rate_idx, 3);
        assert_eq!(parsed.stages[0].dpi_x, 1600);
        assert_eq!(parsed.stages[0].dpi_y, 1400);
        assert_eq!(parsed.stages[0].lod, Lod::Low);
        assert!(!parsed.stages[3].enabled);
        assert_eq!(
            parsed.buttons[3],
            ButtonBinding::Special(SpecialAction::CycleDpi)
        );
        assert_eq!(
            parsed.buttons[4],
            ButtonBinding::Keyboard {
                mods: 0x01,
                key: 0x06
            }
        );

        // Removing left click must be rejected
        prof.buttons[0] = ButtonBinding::Special(SpecialAction::Disabled);
        assert!(prof.to_sector_bytes(&hero2_default_dpi_ranges()).is_err());
    }

    #[test]
    fn test_snap_dpi_all_9_hero2_tiers() {
        let stream = decode_hex(
            "0064e00100c8e00201f4e00503e8e00a07d0e0141388e0322710e0644e20e07d7d00e0c8abe00000",
        );
        let ranges = parse_dpi_ranges(&stream);
        assert_eq!(ranges.len(), 9);
        assert_eq!(snap_dpi(50, &ranges), 100);
        assert_eq!(snap_dpi(153, &ranges), 153); // step 1
        assert_eq!(snap_dpi(203, &ranges), 204); // step 2
        assert_eq!(snap_dpi(753, &ranges), 755); // step 5
        assert_eq!(snap_dpi(1604, &ranges), 1600); // step 10
        assert_eq!(snap_dpi(1606, &ranges), 1610); // step 10
        assert_eq!(snap_dpi(3211, &ranges), 3220); // step 20
        assert_eq!(snap_dpi(6024, &ranges), 6000); // step 50
        assert_eq!(snap_dpi(12049, &ranges), 12000); // step 100
        assert_eq!(snap_dpi(20060, &ranges), 20000); // step 125
        assert_eq!(snap_dpi(20063, &ranges), 20125); // step 125
        assert_eq!(snap_dpi(43950, &ranges), 44000); // step 200
        assert_eq!(snap_dpi(50000, &ranges), 44000);
    }

    #[test]
    fn test_surface_mode_and_bhop_format_07_encoding() {
        assert_eq!(SurfaceMode::from_status1(0x00), Some(SurfaceMode::Auto));
        assert_eq!(SurfaceMode::from_status1(0x02), Some(SurfaceMode::On));
        assert_eq!(SurfaceMode::from_status1(0x04), Some(SurfaceMode::Off));
        assert_eq!(SurfaceMode::from_status1(0x06), None);

        let raw = captured_sec_0001();
        let mut prof = OnboardProfile::from_bytes(1, raw.clone()).unwrap();
        assert_eq!(prof.bhop_timeout_ms, None);

        // Unchanged None preserves factory 0xFF and exact CRC
        let unchanged = prof.to_sector_bytes(&hero2_default_dpi_ranges()).unwrap();
        assert_eq!(unchanged[37], 0xFF);
        assert_eq!(unchanged, raw);

        // Setting BHOP to 200ms writes byte 37 = 20 (0x14)
        prof.bhop_timeout_ms = Some(200);
        let b200 = prof.to_sector_bytes(&hero2_default_dpi_ranges()).unwrap();
        assert_eq!(b200[37], 20);
        assert!(verify_sector_crc(&b200));
        let p200 = OnboardProfile::from_bytes(1, b200).unwrap();
        assert_eq!(p200.bhop_timeout_ms, Some(200));

        // Turning BHOP back off writes byte 37 = 0x00
        let mut p_off = p200;
        p_off.bhop_timeout_ms = None;
        let boff = p_off.to_sector_bytes(&hero2_default_dpi_ranges()).unwrap();
        assert_eq!(boff[37], 0x00);
        assert!(verify_sector_crc(&boff));
        assert_eq!(
            OnboardProfile::from_bytes(1, boff).unwrap().bhop_timeout_ms,
            None
        );
    }

    #[test]
    fn test_dpi_step_at_and_sleep_order_clamp() {
        let ranges = hero2_default_dpi_ranges();
        assert_eq!(dpi_step_at(150, &ranges), 1);
        assert_eq!(dpi_step_at(800, &ranges), 5);
        assert_eq!(dpi_step_at(1600, &ranges), 10);
        assert_eq!(dpi_step_at(12000, &ranges), 100);
        assert_eq!(dpi_step_at(24000, &ranges), 125);
        assert_eq!(dpi_step_at(40000, &ranges), 200);

        let raw = captured_sec_0001();
        let mut prof = OnboardProfile::from_bytes(1, raw).unwrap();
        prof.power_save_sec = 400;
        prof.power_off_sec = 120; // Invalid: deep sleep < light sleep
        let bytes = prof.to_sector_bytes(&ranges).unwrap();
        let parsed = OnboardProfile::from_bytes(1, bytes).unwrap();
        assert_eq!(parsed.power_save_sec, 400);
        assert_eq!(parsed.power_off_sec, 400);
    }

    #[test]
    fn test_bilingual_domain_labels() {
        assert_eq!(SurfaceMode::Auto.label(Language::Vi), "Tự động");
        assert_eq!(SurfaceMode::Auto.label(Language::En), "Auto");
        assert_eq!(
            LightforceMode::OpticalOnly.label(Language::Vi),
            "Chỉ quang học"
        );
        assert_eq!(
            LightforceMode::OpticalOnly.label(Language::En),
            "Optical Only"
        );
        assert_eq!(
            LightforceMode::Hybrid.short_label(Language::Vi),
            "Chế độ Lai"
        );
        assert_eq!(LightforceMode::Hybrid.short_label(Language::En), "Hybrid");
        assert_eq!(Lod::Low.label(Language::En), "Low");
        assert_eq!(Lod::High.label(Language::En), "High");
        assert_eq!(SpecialAction::CycleDpi.label(Language::En), "Cycle DPI");
        assert_eq!(
            ButtonBinding::LEFT_CLICK.label(Language::En),
            "Left Click (Primary)"
        );
        assert_eq!(
            ButtonBinding::Keyboard {
                mods: 0x01,
                key: 0x06
            }
            .label(Language::En),
            "Key: Ctrl + C"
        );
        assert_eq!(
            ButtonBinding::Consumer(0x00CD).label(Language::En),
            "Media: Play / Pause"
        );
    }

    #[test]
    fn test_mode_status_surface_and_lightforce_bit_isolation() {
        // Verify all 6 hardware combinations 0x00..=0x05 decode accurately
        let cases = [
            (0x00u8, SurfaceMode::Auto, LightforceMode::OpticalOnly),
            (0x01u8, SurfaceMode::Auto, LightforceMode::Hybrid),
            (0x02u8, SurfaceMode::On, LightforceMode::OpticalOnly),
            (0x03u8, SurfaceMode::On, LightforceMode::Hybrid),
            (0x04u8, SurfaceMode::Off, LightforceMode::OpticalOnly),
            (0x05u8, SurfaceMode::Off, LightforceMode::Hybrid),
        ];
        for (raw, expected_surf, expected_lf) in cases {
            assert_eq!(SurfaceMode::from_status1(raw), Some(expected_surf));
            assert_eq!(LightforceMode::from_status1(raw), expected_lf);
        }
        assert_eq!(SurfaceMode::from_status1(0x06), None);
        assert_eq!(SurfaceMode::from_status1(0x07), None);

        // Switching SurfaceMode preserves LIGHTFORCE bit 0 and upper bits 0xF8
        let with_hybrid_and_upper = 0b1111_1001; // Auto + Hybrid + upper bits
        let s_off = SurfaceMode::Off.apply_to_status1(with_hybrid_and_upper);
        assert_eq!(s_off, 0b1111_1101);
        assert_eq!(SurfaceMode::from_status1(s_off), Some(SurfaceMode::Off));
        assert_eq!(LightforceMode::from_status1(s_off), LightforceMode::Hybrid);

        // Switching LIGHTFORCE preserves SurfaceMode bits 1..=2 and upper bits 0xF8
        let lf_opt = LightforceMode::OpticalOnly.apply_to_status1(s_off);
        assert_eq!(lf_opt, 0b1111_1100);
        assert_eq!(SurfaceMode::from_status1(lf_opt), Some(SurfaceMode::Off));
        assert_eq!(
            LightforceMode::from_status1(lf_opt),
            LightforceMode::OpticalOnly
        );
        assert_eq!(SurfaceMode::STATUS1_MASK & LightforceMode::STATUS1_MASK, 0);
    }

    #[test]
    fn test_disabled_button_encoding_right_modifiers_and_sanitize() {
        // Disabled serializes as HID++ 2.0 NOOP [0x80, 0x00, 0x00, 0x00] and parses 0xFF too
        let dis = ButtonBinding::Special(SpecialAction::Disabled);
        assert_eq!(dis.to_bytes(), [0x80, 0x00, 0x00, 0x00]);
        assert_eq!(ButtonBinding::from_bytes([0x80, 0x00, 0x00, 0x00]), dis);
        assert_eq!(ButtonBinding::from_bytes([0xFF, 0xFF, 0xFF, 0xFF]), dis);

        // Right-hand modifier bits 0x10..=0x80 render cleanly
        let rmod = format_hid_shortcut_lang(0xF0, 0x04, Language::En);
        assert_eq!(rmod, "Key: RCtrl + RShift + RAlt + RWin + A");

        let ranges = hero2_default_dpi_ranges();
        let mut prof = OnboardProfile::from_bytes(1, captured_sec_0001()).unwrap();
        prof.slot = 99;
        prof.wireless_rate_idx = 20;
        prof.sync_wired_rate = false;
        prof.wired_rate_idx = 9;
        for st in &mut prof.stages {
            st.enabled = false;
        }
        prof.stages[0].dpi_x = 1604;
        prof.stages[0].dpi_y = 50000;
        prof.default_dpi_idx = 3;
        prof.shift_dpi_idx = 4;
        prof.bhop_timeout_ms = Some(249);
        prof.power_save_sec = 500;
        prof.power_off_sec = 60;

        prof.sanitize(&ranges);
        assert_eq!(prof.slot, 5);
        assert_eq!(prof.wireless_rate_idx, 6);
        assert_eq!(prof.wired_rate_idx, 3);
        assert!(prof.stages[0].enabled);
        assert_eq!(prof.stages[0].dpi_x, 1600);
        assert_eq!(prof.stages[0].dpi_y, 44000);
        assert_eq!(prof.default_dpi_idx, 0);
        assert_eq!(prof.shift_dpi_idx, 0);
        assert_eq!(prof.bhop_timeout_ms, Some(200));
        assert_eq!(prof.power_save_sec, 500);
        assert_eq!(prof.power_off_sec, 500);

        prof.buttons[0] = ButtonBinding::Special(SpecialAction::Disabled);
        let en_err = prof
            .to_sector_bytes_lang(&ranges, Language::En)
            .unwrap_err();
        assert!(en_err.contains("Left Click"));
    }
}
