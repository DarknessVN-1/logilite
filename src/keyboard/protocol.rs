use serde::{Deserialize, Serialize};

pub const MC_VID: u16 = 0x3837;
pub const MC_PID: u16 = 0x300D;
pub const MC_USAGE_PAGE: u16 = 0x0001;
pub const MC_USAGE: u16 = 0x0000;
pub const MC_REPORT_LEN: usize = 64;
pub const MC_PACKET_LEN: usize = 65; // Report ID 0x00 + 64 bytes
pub const MC_CHUNK: usize = 56;
pub const MC_REQ: u8 = 0x55;
pub const MC_REP: u8 = 0xAA;

pub const MAX_KEYS: usize = 128;
pub const MAX_LAYERS: usize = 4;
pub const MAX_PROFILES: usize = 4;
pub const MAX_MACROS: usize = 16;
pub const MACRO_AREA_SIZE: usize = 8192;
pub const KEY_LAYER_STRIDE: usize = 512;
pub const LIGHT_AREA_STRIDE: usize = 512;
pub const TRIGGER_AREA_STRIDE: usize = 1024;
pub const DKS_SLOTS: usize = 32;
pub const MT_SLOTS: usize = 32;
pub const TGL_SLOTS: usize = 32;

pub const CMD_INFO: u8 = 3;
pub const CMD_BASE_GET: u8 = 4;
pub const CMD_FUNC_GET: u8 = 5;
pub const CMD_FUNC_SET: u8 = 6;
pub const CMD_KEYS_DEFAULT: u8 = 7;
pub const CMD_KEYS_GET: u8 = 8;
pub const CMD_KEYS_SET: u8 = 9;
pub const CMD_COLORS_GET: u8 = 10;
pub const CMD_COLORS_SET: u8 = 11;
pub const CMD_MACROS_GET: u8 = 12;
pub const CMD_MACROS_SET: u8 = 13;
pub const CMD_BASE_SET: u8 = 14;
pub const CMD_TRIGGER_GET: u8 = 160;
pub const CMD_TRIGGER_SET: u8 = 161;
pub const CMD_DKS_GET: u8 = 162;
pub const CMD_DKS_SET: u8 = 163;
pub const CMD_MT_GET: u8 = 164;
pub const CMD_MT_SET: u8 = 165;
pub const CMD_TGL_GET: u8 = 166;
pub const CMD_TGL_SET: u8 = 167;
pub const CMD_CALIB_START: u8 = 168;
pub const CMD_CALIB_END: u8 = 169;
pub const CMD_CALIB_RESTART: u8 = 177;
pub const CMD_RT_COLORS_GET: u8 = 222;
pub const CMD_RESET: u8 = 238;

/// Strict command allowlist — permanently blocks bootloader (95), ROM erase (129), ROM end (131), and flash commands.
pub const fn is_allowed_cmd(cmd: u8) -> bool {
    matches!(
        cmd,
        CMD_INFO
            | CMD_BASE_GET
            | CMD_FUNC_GET
            | CMD_FUNC_SET
            | CMD_KEYS_DEFAULT
            | CMD_KEYS_GET
            | CMD_KEYS_SET
            | CMD_COLORS_GET
            | CMD_COLORS_SET
            | CMD_MACROS_GET
            | CMD_MACROS_SET
            | CMD_BASE_SET
            | CMD_TRIGGER_GET
            | CMD_TRIGGER_SET
            | CMD_DKS_GET
            | CMD_DKS_SET
            | CMD_MT_GET
            | CMD_MT_SET
            | CMD_TGL_GET
            | CMD_TGL_SET
            | CMD_CALIB_START
            | CMD_CALIB_END
            | CMD_CALIB_RESTART
            | CMD_RT_COLORS_GET
            | CMD_RESET
    )
}

/// Builds a 65-byte Win32 output report (`[0x00, 0x55, cmd, 0x00, checksum, len, lo, hi, 0x00, data...]`).
pub fn build_packet(
    cmd: u8,
    offset: u16,
    write_payload: Option<&[u8]>,
    read_len: u8,
) -> Result<[u8; MC_PACKET_LEN], String> {
    if !is_allowed_cmd(cmd) {
        return Err(format!("Lệnh bàn phím 0x{:02X} bị khóa vì an toàn", cmd));
    }
    let len = if let Some(data) = write_payload {
        if data.len() > MC_CHUNK {
            return Err(format!(
                "Gói ghi vượt quá {} byte ({})",
                MC_CHUNK,
                data.len()
            ));
        }
        data.len() as u8
    } else {
        read_len.min(MC_CHUNK as u8)
    };

    let lo = (offset & 0xFF) as u8;
    let hi = (offset >> 8) as u8;

    let mut sum: u32 = len as u32 + lo as u32 + hi as u32;
    if let Some(data) = write_payload {
        for &b in data {
            sum += b as u32;
        }
    }

    let mut pkt = [0u8; MC_PACKET_LEN];
    pkt[0] = 0x00; // Report ID 0
    pkt[1] = MC_REQ;
    pkt[2] = cmd;
    pkt[3] = 0x00;
    pkt[4] = (sum & 0xFF) as u8;
    pkt[5] = len;
    pkt[6] = lo;
    pkt[7] = hi;
    pkt[8] = 0x00;
    if let Some(data) = write_payload {
        pkt[9..9 + data.len()].copy_from_slice(data);
    }
    Ok(pkt)
}

/// Strips optional leading `0x00` report ID from a Win32 input report, returning the 64-byte body slice.
pub fn normalize_report(rep: &[u8]) -> &[u8] {
    if rep.len() == MC_PACKET_LEN && rep[0] == 0x00 {
        &rep[1..]
    } else {
        rep
    }
}

/// Checks whether an input report matches a pending `glw` command reply, returning its payload bytes.
pub fn matches_reply(rep: &[u8], cmd: u8, req_len: u8, offset: u16) -> Option<&[u8]> {
    let r = normalize_report(rep);
    if r.len() < 8 {
        return None;
    }
    let lo = (offset & 0xFF) as u8;
    let hi = (offset >> 8) as u8;
    if r[0] == MC_REP && r[1] == cmd && r[4] <= req_len && r[5] == lo && r[6] == hi {
        let end = (8 + r[4] as usize).min(r.len());
        Some(&r[8..end])
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct KbInfo {
    pub fw_version: String,
    pub build_date: String,
    pub board_id: String,
}

impl KbInfo {
    pub fn from_bytes(b: &[u8]) -> Self {
        let fw_version = if b.len() >= 2 {
            format!("v{:x}.{:02x}", b[1], b[0])
        } else {
            "v1.22".into()
        };
        let ascii = |slice: &[u8]| -> String {
            slice
                .iter()
                .take_while(|&&c| c != 0 && c != 0xFF)
                .filter(|&&c| (0x20..=0x7E).contains(&c))
                .map(|&c| c as char)
                .collect::<String>()
                .trim()
                .to_string()
        };
        let build_date = if b.len() >= 22 {
            ascii(&b[2..22])
        } else {
            String::new()
        };
        let board_id = if b.len() > 22 {
            ascii(&b[22..])
        } else {
            "Mix 87-III".into()
        };
        Self {
            fw_version,
            build_date,
            board_id: if board_id.is_empty() {
                "Mix 87-III".into()
            } else {
                board_id
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbBase {
    pub active_order_idx: u8,
    pub profile_count: u8,
    pub order: [u8; 4],
    pub raw: Vec<u8>,
}

impl Default for KbBase {
    fn default() -> Self {
        Self {
            active_order_idx: 0,
            profile_count: 2,
            order: [0, 1, 2, 3],
            raw: vec![0; 56],
        }
    }
}

impl KbBase {
    pub fn from_bytes(b: &[u8]) -> Self {
        let mut raw = vec![0u8; 56];
        let copy_len = b.len().min(56);
        raw[..copy_len].copy_from_slice(&b[..copy_len]);
        let idx = raw[0];
        let count = raw[1].clamp(1, 4);
        let order = [raw[2], raw[3], raw[4], raw[5]];
        Self {
            active_order_idx: idx,
            profile_count: count,
            order,
            raw,
        }
    }

    pub fn is_ordered(&self) -> bool {
        let mut sorted = self.order;
        sorted.sort_unstable();
        sorted == [0, 1, 2, 3]
    }

    pub fn active_profile(&self) -> u8 {
        if self.active_order_idx < 4 && self.is_ordered() {
            self.order[self.active_order_idx as usize].min(3)
        } else if self.active_order_idx < 4 {
            self.active_order_idx
        } else {
            0
        }
    }

    pub fn with_active_profile(&self, profile: u8) -> Self {
        let mut next = self.clone();
        let target = profile.min(3);
        let pos = if self.is_ordered() {
            self.order.iter().position(|&v| v == target).unwrap_or(0) as u8
        } else {
            target
        };
        next.active_order_idx = pos;
        if next.raw.len() < 56 {
            next.raw.resize(56, 0);
        }
        next.raw[0] = pos;
        next
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbRgbConfig {
    pub effect: u8,     // 0..=22, 255 = Off
    pub brightness: u8, // 0..=100
    pub speed: u8,      // 0..=4 (5 steps)
    pub direction: bool,
    pub rainbow: bool,
    pub color_index: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Default for KbRgbConfig {
    fn default() -> Self {
        Self {
            effect: 3,
            brightness: 100,
            speed: 3,
            direction: false,
            rainbow: false,
            color_index: 0,
            r: 254,
            g: 3,
            b: 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbFuncConfig {
    pub os_mode: u8,           // f[1] & 0x0F (0=Win, 1=Mac)
    pub polling_rate_code: u8, // f[4] & 0x0F (1=8K, 2=4K, 3=2K, 4=1K)
    pub tick_rate: u8,         // (f[4] >> 4) & 0x0F
    pub global_deadzone: u8,   // f[5]
    pub lock_win: bool,        // f[6] bit 0
    pub lock_alt_tab: bool,    // f[6] bit 1
    pub lock_alt_f4: bool,     // f[6] bit 2
    pub tachyon_mode: bool,    // f[7] bit 0
    pub bottom_rt: bool,       // f[7] bit 1
    pub travel_check: bool,    // f[7] bit 2
    pub debug_mode: bool,      // f[7] bit 3
    pub debounce_level: u8,    // (f[7] >> 5) & 7
    pub rgb: KbRgbConfig,      // f[8..=16]
    pub rt_smart: u8,          // f[20]
    pub roller_type: u8,       // f[33]
    pub sleep_steps_30s: u8,   // f[35] (30s per step, 0 = off)
    pub sleep_mode: u8,        // f[36]
}

impl Default for KbFuncConfig {
    fn default() -> Self {
        Self {
            os_mode: 0,
            polling_rate_code: 1,
            tick_rate: 0,
            global_deadzone: 1,
            lock_win: false,
            lock_alt_tab: false,
            lock_alt_f4: false,
            tachyon_mode: false,
            bottom_rt: true,
            travel_check: true,
            debug_mode: false,
            debounce_level: 0,
            rgb: KbRgbConfig::default(),
            rt_smart: 5,
            roller_type: 0,
            sleep_steps_30s: 16,
            sleep_mode: 0,
        }
    }
}

impl KbFuncConfig {
    pub fn from_bytes(f: &[u8; 64]) -> Self {
        Self {
            os_mode: f[1] & 0x0F,
            polling_rate_code: (f[4] & 0x0F).clamp(1, 4),
            tick_rate: (f[4] >> 4) & 0x0F,
            global_deadzone: f[5],
            lock_win: (f[6] & 0x01) != 0,
            lock_alt_tab: (f[6] & 0x02) != 0,
            lock_alt_f4: (f[6] & 0x04) != 0,
            tachyon_mode: (f[7] & 0x01) != 0,
            bottom_rt: (f[7] & 0x02) != 0,
            travel_check: (f[7] & 0x04) != 0,
            debug_mode: (f[7] & 0x08) != 0,
            debounce_level: (f[7] >> 5) & 0x07,
            rgb: KbRgbConfig {
                effect: f[8],
                brightness: f[9].min(100),
                speed: 4u8.saturating_sub(f[10].min(4)),
                direction: f[11] != 0,
                rainbow: f[12] != 0,
                color_index: f[13],
                r: f[14],
                g: f[15],
                b: f[16],
            },
            rt_smart: f[20],
            roller_type: f[33],
            sleep_steps_30s: f[35],
            sleep_mode: f[36],
        }
    }

    /// Encodes back into a copy of `prev`, preserving unknown/reserved firmware bytes.
    pub fn apply_to_bytes(&self, prev: &[u8; 64], update_report_rate: bool) -> [u8; 64] {
        let mut out = *prev;
        out[1] = (out[1] & 0xF0) | (self.os_mode & 0x0F);
        if update_report_rate {
            out[4] = ((self.tick_rate & 0x0F) << 4) | (self.polling_rate_code & 0x0F);
        }
        out[5] = self.global_deadzone;
        out[6] = (out[6] & !0x07)
            | u8::from(self.lock_win)
            | (u8::from(self.lock_alt_tab) << 1)
            | (u8::from(self.lock_alt_f4) << 2);
        out[7] = (out[7] & !0xEF)
            | ((self.debounce_level & 0x07) << 5)
            | (u8::from(self.debug_mode) << 3)
            | (u8::from(self.travel_check) << 2)
            | (u8::from(self.bottom_rt) << 1)
            | u8::from(self.tachyon_mode);

        out[8] = self.rgb.effect;
        out[9] = self.rgb.brightness.min(100);
        out[10] = 4u8.saturating_sub(self.rgb.speed.min(4));
        out[11] = u8::from(self.rgb.direction);
        out[12] = u8::from(self.rgb.rainbow);
        out[13] = self.rgb.color_index;
        out[14] = self.rgb.r;
        out[15] = self.rgb.g;
        out[16] = self.rgb.b;

        out[20] = self.rt_smart;
        out[33] = self.roller_type;
        out[35] = self.sleep_steps_30s;
        out[36] = self.sleep_mode;
        out
    }

    /// Returns true if the profile's active base layer (`FUNC[1] & 0x03`) is macOS (`>= 2`).
    pub fn is_mac_mode(&self) -> bool {
        (self.os_mode & 0x03) >= 2
    }

    /// Sets `os_mode` to `4 * profile + (0 = Win, 2 = Mac)` matching MCHOSE GLW firmware (`FUNC[1]`),
    /// and automatically clears `lock_win` when enabling macOS mode.
    pub fn set_mac_mode(&mut self, active_profile: u8, is_mac: bool) {
        self.os_mode = (active_profile & 0x03) * 4 + if is_mac { 2 } else { 0 };
        if is_mac {
            self.lock_win = false;
        }
    }
}

/// 8-byte per-key Hall Effect trigger configuration (`cmd 160` / `161`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyTrigger {
    pub switch_type: u8,       // 0..=4
    pub key_mode: u8,          // 0 = Normal, 1 = Rapid Trigger
    pub socd_priority: u8,     // upper nibble of byte 1
    pub actuation_raw: u16,    // 0.01 mm units: 4..=340
    pub press_precision: u8,   // 0=0.01mm (base 100), 1=0.005mm (200), 2=0.001mm (1000)
    pub release_precision: u8, // 0=0.01mm (base 100), 1=0.005mm (200), 2=0.001mm (1000)
    pub rt_press_raw: u16,     // stored in units of precision base
    pub rt_release_raw: u16,   // stored in units of precision base
    pub press_deadzone: u8,    // 0.01 mm units (0..=127)
    pub release_deadzone: u8,  // 0.01 mm units (0..=127)
}

impl Default for KeyTrigger {
    fn default() -> Self {
        Self {
            switch_type: 0,
            key_mode: 0,
            socd_priority: 0,
            actuation_raw: 150,
            press_precision: 0,
            release_precision: 0,
            rt_press_raw: 30,
            rt_release_raw: 30,
            press_deadzone: 15,
            release_deadzone: 15,
        }
    }
}

pub fn precision_base(code: u8) -> u16 {
    match code {
        1 => 200,
        2 => 1000,
        _ => 100,
    }
}

/// Hardware-valid `(min_mm, max_mm)` range for a given Rapid Trigger precision code (`0=0.01, 1=0.005, 2=0.001`).
pub fn rt_mm_bounds(prec: u8) -> (f32, f32) {
    let base = precision_base(prec.min(2)) as f32;
    let min_mm = 1.0 / base;
    let max_mm = (511.0 / base).min(3.40);
    (min_mm, max_mm)
}

impl KeyTrigger {
    pub fn from_bytes(b: &[u8]) -> Self {
        if b.len() < 8 {
            return Self::default();
        }
        Self {
            switch_type: b[0] & 0x0F,
            key_mode: b[1] & 0x0F,
            socd_priority: b[1] >> 4,
            actuation_raw: (b[2] as u16 | (((b[3] & 1) as u16) << 8)) + 1,
            press_precision: (b[3] >> 3) & 0x03,
            release_precision: (b[3] >> 1) & 0x03,
            rt_press_raw: (b[4] as u16 | (((b[5] & 1) as u16) << 8)) + 1,
            press_deadzone: (b[5] >> 1) & 0x7F,
            rt_release_raw: (b[6] as u16 | (((b[7] & 1) as u16) << 8)) + 1,
            release_deadzone: (b[7] >> 1) & 0x7F,
        }
    }

    pub fn to_bytes(self) -> [u8; 8] {
        let act = self.actuation_raw.clamp(4, 370).saturating_sub(1);
        let rtp = self.rt_press_raw.max(1).saturating_sub(1).min(511);
        let rtr = self.rt_release_raw.max(1).saturating_sub(1).min(511);
        [
            0xA0 | (self.switch_type & 0x0F),
            ((self.socd_priority & 0x0F) << 4) | (self.key_mode & 0x0F),
            (act & 0xFF) as u8,
            ((act >> 8) as u8 & 1)
                | ((self.press_precision & 0x03) << 3)
                | ((self.release_precision & 0x03) << 1),
            (rtp & 0xFF) as u8,
            ((rtp >> 8) as u8 & 1) | ((self.press_deadzone & 0x7F) << 1),
            (rtr & 0xFF) as u8,
            ((rtr >> 8) as u8 & 1) | ((self.release_deadzone & 0x7F) << 1),
        ]
    }

    pub fn is_rt(&self) -> bool {
        matches!(self.key_mode & 0x0F, 1 | 2)
    }

    pub fn is_continuous_rt(&self) -> bool {
        (self.key_mode & 0x0F) == 2
    }

    pub fn actuation_mm(&self) -> f32 {
        (self.actuation_raw as f32) / 100.0
    }

    pub fn set_actuation_mm(&mut self, mm: f32) {
        self.actuation_raw = (mm.clamp(0.04, 3.40) * 100.0).round() as u16;
    }

    pub fn rt_press_mm(&self) -> f32 {
        (self.rt_press_raw as f32) / (precision_base(self.press_precision) as f32)
    }

    pub fn rt_release_mm(&self) -> f32 {
        (self.rt_release_raw as f32) / (precision_base(self.release_precision) as f32)
    }

    pub fn set_rt_press_mm(&mut self, mm: f32, prec: u8) {
        self.press_precision = prec.min(2);
        let base = precision_base(self.press_precision) as f32;
        let (min_mm, max_mm) = rt_mm_bounds(self.press_precision);
        self.rt_press_raw = (mm.clamp(min_mm, max_mm) * base).round().clamp(1.0, 511.0) as u16;
    }

    pub fn set_rt_release_mm(&mut self, mm: f32, prec: u8) {
        self.release_precision = prec.min(2);
        let base = precision_base(self.release_precision) as f32;
        let (min_mm, max_mm) = rt_mm_bounds(self.release_precision);
        self.rt_release_raw = (mm.clamp(min_mm, max_mm) * base).round().clamp(1.0, 511.0) as u16;
    }
}

/// Validates every Hall Effect key trigger slot on Mix 87-III (`0.04 mm .. 3.70 mm` hardware bounds).
pub fn validate_triggers_safe(triggers: &[KeyTrigger]) -> Result<(), String> {
    if triggers.len() < 92 {
        return Err("Thiếu bảng trigger bàn phím".into());
    }
    for k in crate::keyboard::layout::MIX87_KEYS {
        if k.matrix_idx == crate::keyboard::layout::KEY_RT_BTN {
            continue;
        }
        let idx = k.matrix_idx as usize;
        let t = triggers[idx];
        if t.actuation_raw < 4 || t.actuation_raw > 370 {
            return Err(format!(
                "An toàn: Điểm kích hoạt phím {} #{} ({:.2} mm) nằm ngoài giới hạn phần cứng!",
                k.label(),
                idx,
                t.actuation_mm()
            ));
        }
    }
    Ok(())
}

/// Encodes a 3-byte keymap entry `[16, mods, code]` mapping modifier HID usages `224..=231`
/// directly into the hardware modifier bitmask (`[16, mods | bit, 0]`).
pub fn encode_hid_key_entry(mods: u8, hid: u8) -> [u8; 3] {
    if (224..=231).contains(&hid) {
        [16, mods | (1u8 << (hid - 224)), 0]
    } else {
        [16, mods, hid]
    }
}

/// Extracts a standalone HID picker code from a 3-byte keymap entry (`224..=231` when stored as a single mod bit).
pub fn decode_hid_picker_code(entry: [u8; 3]) -> u8 {
    if entry[0] == 16 && entry[2] != 0 {
        entry[2]
    } else if entry[0] == 16 && entry[1].count_ones() == 1 {
        224 + entry[1].trailing_zeros() as u8
    } else {
        0
    }
}

/// Constructs a hardware `KbMacroEvent` from a standard HID usage (`224..=231` -> `kind=1` mod bitmask; others -> `kind=2`).
pub fn make_macro_event_for_hid(hid: u8, down: bool, delay_ms: u16) -> KbMacroEvent {
    if (224..=231).contains(&hid) {
        KbMacroEvent {
            kind: 1,
            code: 1u8 << (hid - 224),
            down,
            delay_ms,
        }
    } else {
        KbMacroEvent {
            kind: 2,
            code: hid,
            down,
            delay_ms,
        }
    }
}

/// Decodes a `KbMacroEvent` target (modifier mask, HID key, or mouse button mask) into a readable label.
pub fn macro_event_label(ev: &KbMacroEvent) -> String {
    match ev.kind {
        1 => {
            const MOD_NAMES: [&str; 8] = [
                "L-Ctrl", "L-Shift", "L-Alt", "L-Win", "R-Ctrl", "R-Shift", "R-Alt", "R-Win",
            ];
            let parts: Vec<&str> = (0..8)
                .filter(|&b| (ev.code & (1u8 << b)) != 0)
                .map(|b| MOD_NAMES[b])
                .collect();
            if parts.is_empty() {
                "Mod".into()
            } else {
                parts.join("+")
            }
        }
        2 => crate::keyboard::layout::hid_usage_short_label(ev.code).to_string(),
        3 => match ev.code {
            1 => "Chuột Trái".into(),
            2 => "Chuột Phải".into(),
            4 => "Chuột Giữa".into(),
            8 => "Chuột Back".into(),
            16 => "Chuột Forward".into(),
            other => format!("Chuột 0x{:02X}", other),
        },
        other => format!("Mã {:02X}:{:02X}", other, ev.code),
    }
}

/// Decodes a 3-byte key matrix entry `[type, code1, code2]` into a concise Vietnamese label.
pub fn key_entry_label(entry: [u8; 3]) -> String {
    match entry[0] {
        0 | 255 => "Trống".into(),
        16 => {
            let mut parts = Vec::new();
            let mods = entry[1];
            if (mods & 0x01) != 0 {
                parts.push("Ctrl");
            }
            if (mods & 0x02) != 0 {
                parts.push("Shift");
            }
            if (mods & 0x04) != 0 {
                parts.push("Alt");
            }
            if (mods & 0x08) != 0 {
                parts.push("Win");
            }
            if (mods & 0x10) != 0 {
                parts.push("RCtrl");
            }
            if (mods & 0x20) != 0 {
                parts.push("RShift");
            }
            if (mods & 0x40) != 0 {
                parts.push("RAlt");
            }
            if (mods & 0x80) != 0 {
                parts.push("RWin");
            }
            if entry[2] != 0 {
                parts.push(crate::keyboard::layout::hid_usage_short_label(entry[2]));
            }
            if parts.is_empty() {
                "Phím".into()
            } else {
                parts.join("+")
            }
        }
        32 => match entry[1] {
            1 => "Chuột Trái".into(),
            2 => "Chuột Phải".into(),
            4 => "Chuột Giữa".into(),
            8 => "Chuột Back".into(),
            16 => "Chuột Forward".into(),
            _ => "Nút chuột".into(),
        },
        33 => if entry[2] == 1 {
            "Cuộn Lên"
        } else {
            "Cuộn Xuống"
        }
        .into(),
        48 => {
            let u = u16::from_le_bytes([entry[1], entry[2]]);
            match u {
                0x00CD => "Phát/Tạm dừng".into(),
                0x00B5 => "Bài tiếp".into(),
                0x00B6 => "Bài trước".into(),
                0x00E2 => "Tắt tiếng".into(),
                0x00E9 => "Âm lượng +".into(),
                0x00EA => "Âm lượng -".into(),
                _ => format!("Media {:04X}", u),
            }
        }
        112 => format!("Macro #{}", entry[1] + 1),
        144 => format!("DKS #{}", entry[1] + 1),
        145 => format!("TGL #{}", entry[1] + 1),
        146 => format!("MT #{} ({}ms)", entry[1] + 1, entry[2] as u16 * 10),
        147 => "RS".into(),
        148 => format!("SOCD #{}", entry[1] + 1),
        240 => {
            if entry[1] == 255 {
                format!("FN{}", entry[2])
            } else if entry[1] == 250 {
                "Nút RT".into()
            } else {
                format!("Fn ({})", entry[1])
            }
        }
        other => format!("Mã {:02X}:{:02X}", other, entry[1]),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocdPair {
    pub key1_idx: u8,
    pub key2_idx: u8,
    pub priority: u8, // 0=Last Input, 1=Key 1 wins, 2=Key 2 wins, 3=Neutral
    pub slot1: u8,
    pub slot2: u8,
}

/// Scans Layer 0 key entries & trigger priorities to extract configured SOCD pairs.
pub fn extract_socd_pairs(keys: &[[u8; 3]], triggers: &[KeyTrigger]) -> Vec<SocdPair> {
    let mut pairs = Vec::new();
    let mut visited = [false; MAX_KEYS];
    for (i, &k) in keys.iter().enumerate().take(MAX_KEYS) {
        if visited[i] || k[0] != 148 {
            continue;
        }
        let partner = k[2] as usize;
        if partner >= keys.len() || partner >= MAX_KEYS || partner == i {
            continue;
        }
        visited[i] = true;
        visited[partner] = true;
        let prio = triggers.get(i).map(|t| t.socd_priority).unwrap_or(0) & 0x03;
        pairs.push(SocdPair {
            key1_idx: i as u8,
            key2_idx: partner as u8,
            priority: prio,
            slot1: k[1],
            slot2: keys[partner][1],
        });
    }
    pairs
}

/// Applies a SOCD pair into keymap & triggers (`priority` 1<->2 mirrored on partner key).
pub fn apply_socd_pair(
    keys: &mut [[u8; 3]],
    triggers: &mut [KeyTrigger],
    pair: &SocdPair,
    slot1: u8,
    slot2: u8,
) {
    let k1 = pair.key1_idx as usize;
    let k2 = pair.key2_idx as usize;
    if k1 < keys.len() && k2 < keys.len() && k1 < triggers.len() && k2 < triggers.len() {
        keys[k1] = [148, slot1, pair.key2_idx];
        keys[k2] = [148, slot2, pair.key1_idx];
        let p1 = pair.priority & 0x03;
        let p2 = match p1 {
            1 => 2,
            2 => 1,
            other => other,
        };
        triggers[k1].socd_priority = p1;
        triggers[k2].socd_priority = p2;
    }
}

/// Restores a matrix key entry & SOCD priority back to its default HID binding.
fn clear_socd_binding(keys: &mut [[u8; 3]], triggers: &mut [KeyTrigger], idx: usize) {
    if idx >= keys.len() {
        return;
    }
    keys[idx] = crate::keyboard::layout::find_key_geom(idx as u8)
        .map(|g| g.default_entry())
        .unwrap_or([255, 0, 0]);
    if let Some(t) = triggers.get_mut(idx) {
        t.socd_priority = 0;
    }
}

/// Unlinks `key_idx` and any previous SOCD partner, restoring default HID keycodes so freed slots can be reused.
pub fn unlink_existing_socd_partner(
    keys: &mut [[u8; 3]],
    triggers: &mut [KeyTrigger],
    key_idx: usize,
) {
    if key_idx >= keys.len() {
        return;
    }
    if keys[key_idx][0] == 148 {
        let old_partner = keys[key_idx][2] as usize;
        clear_socd_binding(keys, triggers, key_idx);
        if old_partner != key_idx && old_partner < keys.len() && keys[old_partner][0] == 148 {
            clear_socd_binding(keys, triggers, old_partner);
        }
    }
}

/// Cleanly assigns a SOCD pair `(key1_idx, key2_idx)` by unlinking any prior partners of either key
/// and allocating the lowest unused even SOCD slot pair.
pub fn assign_socd_pair_clean(
    keys: &mut [[u8; 3]],
    triggers: &mut [KeyTrigger],
    key1_idx: u8,
    key2_idx: u8,
    priority: u8,
) {
    let k1 = key1_idx as usize;
    let k2 = key2_idx as usize;
    if k1 == k2
        || k1 >= keys.len()
        || k2 >= keys.len()
        || k1 >= triggers.len()
        || k2 >= triggers.len()
    {
        return;
    }
    unlink_existing_socd_partner(keys, triggers, k1);
    unlink_existing_socd_partner(keys, triggers, k2);

    let mut used = [false; 32];
    for entry in keys.iter().take(MAX_KEYS) {
        if entry[0] == 148 && (entry[1] as usize) < 32 {
            used[entry[1] as usize] = true;
        }
    }
    let mut slot1 = 0u8;
    let mut slot2 = 1u8;
    if let Some(even) = (0usize..31).step_by(2).find(|&s| !used[s] && !used[s + 1]) {
        slot1 = even as u8;
        slot2 = (even + 1) as u8;
    } else if let Some(s1) = (0usize..32).find(|&s| !used[s]) {
        if let Some(s2) = (s1 + 1..32).find(|&s| !used[s]) {
            slot1 = s1 as u8;
            slot2 = s2 as u8;
        }
    }

    let pair = SocdPair {
        key1_idx,
        key2_idx,
        priority: priority & 0x03,
        slot1,
        slot2,
    };
    apply_socd_pair(keys, triggers, &pair, slot1, slot2);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DksAction {
    pub key: [u8; 3],
    /// Bits `0..=2`: down/press points, bits `3..=5`: bottom, bits `6..=8`: release start, bit `9`: release end
    pub mask: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DksSlot {
    pub points: [u8; 4], // e.g. [10, 30, 30, 10] in 0.1 mm or % steps
    pub actions: [DksAction; 4],
}

impl Default for DksSlot {
    fn default() -> Self {
        Self {
            points: [10, 30, 30, 10],
            actions: [DksAction::default(); 4],
        }
    }
}

impl DksSlot {
    pub fn from_bytes(b: &[u8]) -> Self {
        if b.len() < 24 {
            return Self::default();
        }
        let points = [b[0], b[1], b[2], b[3]];
        let mut actions = [DksAction::default(); 4];
        for (idx, act) in actions.iter_mut().enumerate() {
            let o = 4 + idx * 5;
            act.key = [b[o], b[o + 1], b[o + 2]];
            act.mask = u16::from_le_bytes([b[o + 3], b[o + 4]]);
        }
        Self { points, actions }
    }

    pub fn to_bytes(&self) -> [u8; 24] {
        if self.is_empty() {
            return [0u8; 24];
        }
        let mut out = [0u8; 24];
        for (i, out_p) in out[0..4].iter_mut().enumerate() {
            let p = self.points[i];
            *out_p = if p == 0 { [10, 30, 30, 10][i] } else { p };
        }
        for (idx, act) in self.actions.iter().enumerate() {
            let o = 4 + idx * 5;
            out[o..o + 3].copy_from_slice(&act.key);
            let m = act.mask.to_le_bytes();
            out[o + 3] = m[0];
            out[o + 4] = m[1];
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.actions
            .iter()
            .all(|a| a.key[0] == 0 || a.key[0] == 255)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MtSlot {
    pub tap_key: [u8; 3],
    pub hold_key: [u8; 3],
}

impl MtSlot {
    pub fn from_bytes(b: &[u8]) -> Self {
        if b.len() < 6 {
            return Self::default();
        }
        Self {
            tap_key: [b[0], b[1], b[2]],
            hold_key: [b[3], b[4], b[5]],
        }
    }

    pub fn to_bytes(self) -> [u8; 6] {
        [
            self.tap_key[0],
            self.tap_key[1],
            self.tap_key[2],
            self.hold_key[0],
            self.hold_key[1],
            self.hold_key[2],
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TglSlot {
    pub key: [u8; 3],
}

impl TglSlot {
    pub fn from_bytes(b: &[u8]) -> Self {
        if b.len() < 3 {
            return Self::default();
        }
        Self {
            key: [b[0], b[1], b[2]],
        }
    }

    pub fn to_bytes(self) -> [u8; 3] {
        self.key
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbMacroEvent {
    pub kind: u8, // 1=mod bitmask, 2=HID key, 3=mouse button mask
    pub code: u8,
    pub down: bool,
    pub delay_ms: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct KbMacro {
    pub play_mode: u8,
    pub events: Vec<KbMacroEvent>,
}

pub fn macro_play_mode_to_ui(raw: u8) -> usize {
    match raw {
        0 => 1,
        255 => 2,
        _ => 0,
    }
}

pub fn ui_to_macro_play_mode(ui_idx: usize) -> u8 {
    match ui_idx {
        1 => 0,
        2 => 255,
        _ => 1,
    }
}

/// Encodes up to 16 macros into the shared 8192-byte MCHOSE macro memory region.
pub fn encode_macros_block(macros: &[KbMacro], buf_size: usize) -> Result<Vec<u8>, String> {
    let mut header = vec![0u8; 64];
    header[32] = 0x81;
    header[33] = 0x7E;
    let mut stream: Vec<u8> = vec![0, 0, 0x80, 0]; // Shared empty macro at offset 64

    for i in 0..MAX_MACROS {
        let m = macros.get(i);
        header[34 + i] = m.map(|x| x.play_mode).unwrap_or(0);
        let events = m.map(|x| x.events.as_slice()).unwrap_or(&[]);
        if !events.is_empty() && 64 + stream.len() + events.len() * 4 > buf_size {
            return Err("Dung lượng Macro vượt quá bộ nhớ của bàn phím".into());
        }
        let at: usize = if events.is_empty() {
            64
        } else {
            64 + stream.len()
        };
        for (ei, ev) in events.iter().enumerate() {
            let delay = if ev.delay_ms < 5 { 4 } else { ev.delay_ms };
            let kind = ev.kind.clamp(1, 3);
            let flags = (kind & 0x3F)
                | if ev.down { 0x40 } else { 0 }
                | if ei + 1 == events.len() { 0x80 } else { 0 };
            let dl = delay.to_le_bytes();
            stream.extend_from_slice(&[dl[0], dl[1], flags, ev.code]);
        }
        let off = (at as u16).to_le_bytes();
        header[2 * i] = off[0];
        header[2 * i + 1] = off[1];
    }

    let total_len = header.len() + stream.len();
    if total_len > buf_size {
        return Err("Dung lượng Macro vượt quá bộ nhớ của bàn phím".into());
    }
    let mut block = Vec::with_capacity(total_len);
    block.extend_from_slice(&header);
    block.extend_from_slice(&stream);
    Ok(block)
}

/// Decodes 16 macros from the MCHOSE macro memory region (`cmd 12`).
pub fn decode_macros_block(buf: &[u8]) -> Vec<KbMacro> {
    let mut out = Vec::with_capacity(MAX_MACROS);
    if buf.len() < 68 {
        out.resize_with(MAX_MACROS, KbMacro::default);
        return out;
    }
    for i in 0..MAX_MACROS {
        let at = u16::from_le_bytes([buf[2 * i], buf[2 * i + 1]]) as usize;
        let play_mode = buf[34 + i];
        let mut events = Vec::new();
        if at >= 64 && at + 4 <= buf.len() {
            let mut o = at;
            while o + 4 <= buf.len() {
                let delay_ms = u16::from_le_bytes([buf[o], buf[o + 1]]);
                let flags = buf[o + 2];
                let kind = flags & 0x3F;
                let down = (flags & 0x40) != 0;
                let code = buf[o + 3];
                if matches!(kind, 1..=3) && (code != 0 || kind == 3) {
                    events.push(KbMacroEvent {
                        kind,
                        code,
                        down,
                        delay_ms,
                    });
                }
                if (flags & 0x80) != 0 {
                    break;
                }
                o += 4;
            }
        }
        out.push(KbMacro { play_mode, events });
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbUnsolicited {
    LiveTravel {
        key_type: u8,
        code1: u8,
        code2: u8,
        depth_um: u16,
        calib_state: u8,
    },
    ProfileChanged(u8),
    FuncConfigChanged,
}

/// Parses unsolicited `glw` reports (live key travel `0xA0`, hardware profile switch `0xA1`, func `0xA3`).
pub fn parse_unsolicited_report(rep: &[u8]) -> Option<KbUnsolicited> {
    let r = normalize_report(rep);
    if r.len() < 11 {
        return None;
    }
    match r[0] {
        0xA0 => {
            // Live travel / calibration stream (`r[6..8]` is big-endian 0.001 mm depth!)
            let depth_um = u16::from_be_bytes([r[6], r[7]]);
            Some(KbUnsolicited::LiveTravel {
                key_type: r[1],
                code1: r[2],
                code2: r[3],
                depth_um: if depth_um > 10 { depth_um } else { 0 },
                calib_state: r[10],
            })
        }
        0xA1 => Some(KbUnsolicited::ProfileChanged(r[2].min(3))),
        0xA3 => Some(KbUnsolicited::FuncConfigChanged),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_command_allowlist_and_packet_checksum() {
        assert!(!is_allowed_cmd(95));
        assert!(!is_allowed_cmd(129));
        assert!(!is_allowed_cmd(131));
        assert!(build_packet(95, 0, Some(&[1, 2]), 0).is_err());

        let pkt = build_packet(CMD_FUNC_GET, 64, None, 56).unwrap();
        assert_eq!(pkt[0], 0x00);
        assert_eq!(pkt[1], 0x55);
        assert_eq!(pkt[2], CMD_FUNC_GET);
        assert_eq!(pkt[5], 56);
        assert_eq!(pkt[6], 64);
        assert_eq!(pkt[7], 0);
        assert_eq!(pkt[4], ((56u32 + 64) & 0xFF) as u8);

        let mut reply = [0u8; 65];
        reply[1] = 0xAA;
        reply[2] = CMD_FUNC_GET;
        reply[5] = 16;
        reply[6] = 64;
        reply[7] = 0;
        reply[9] = 0x50;
        let data = matches_reply(&reply, CMD_FUNC_GET, 56, 64).unwrap();
        assert_eq!(data.len(), 16);
        assert_eq!(data[0], 0x50);
    }

    #[test]
    fn test_live_mix87_info_base_and_func_decode() {
        // Real captured CMD3 bytes from user's Mix 87-III
        let info_bytes = [
            0x22, 0x01, b'N', b'o', b'v', b' ', b'1', b'5', b' ', b'2', b'0', b'2', b'5', b',',
            b'1', b'4', b':', b'4', b'2', b':', b'5', b'4', b'G', b'L', b'8', b'K', b'H', b'-',
            b'P', b'R', b'O',
        ];
        let info = KbInfo::from_bytes(&info_bytes);
        assert_eq!(info.fw_version, "v1.22");
        assert_eq!(info.board_id, "GL8KH-PRO");

        let mut base_bytes = [0u8; 56];
        base_bytes[..6].copy_from_slice(&[0, 2, 0, 1, 2, 3]);
        let base = KbBase::from_bytes(&base_bytes);
        assert_eq!(base.active_profile(), 0);
        assert_eq!(base.profile_count, 2);
        assert_eq!(base.with_active_profile(1).active_profile(), 1);

        let mut f = [0u8; 64];
        f[4] = 0x02; // 4000 Hz
        f[5] = 0x01;
        f[6] = 0x00;
        f[7] = 0x06; // bottom RT + travel check
        f[8] = 0x03; // static
        f[9] = 0x64; // 100%
        f[10] = 0x01; // speed 3
        f[14] = 0xFE;
        f[15] = 0x03;
        f[16] = 0x03;
        f[20] = 0x05;
        f[35] = 0x10;
        let cfg = KbFuncConfig::from_bytes(&f);
        assert_eq!(cfg.polling_rate_code, 2);
        assert!(cfg.bottom_rt);
        assert!(cfg.travel_check);
        assert!(!cfg.tachyon_mode);
        assert!(!cfg.debug_mode);
        assert_eq!(cfg.rgb.effect, 3);
        assert_eq!(cfg.rgb.brightness, 100);
        assert_eq!(cfg.rgb.speed, 3);
        assert_eq!((cfg.rgb.r, cfg.rgb.g, cfg.rgb.b), (0xFE, 3, 3));
        assert_eq!(cfg.apply_to_bytes(&f, true), f);
    }

    #[test]
    fn test_trigger_dks_socd_macro_and_live_travel_roundtrips() {
        let mut t = KeyTrigger {
            switch_type: 3, // Apollo
            key_mode: 1,    // RT
            ..Default::default()
        };
        t.set_actuation_mm(0.10);
        t.set_rt_press_mm(0.02, 2);
        t.set_rt_release_mm(0.05, 1);
        t.press_deadzone = 15;
        t.release_deadzone = 20;
        let round = KeyTrigger::from_bytes(&t.to_bytes());
        assert_eq!(round, t);
        assert!((round.actuation_mm() - 0.10).abs() < 0.001);
        assert!((round.rt_press_mm() - 0.020).abs() < 0.002);
        assert!((round.rt_release_mm() - 0.050).abs() < 0.006);

        let mut deep_act = KeyTrigger {
            actuation_raw: 365,
            ..Default::default()
        };
        let deep_round = KeyTrigger::from_bytes(&deep_act.to_bytes());
        assert_eq!(deep_round.actuation_raw, 365);
        deep_act.actuation_raw = 400;
        assert_eq!(
            KeyTrigger::from_bytes(&deep_act.to_bytes()).actuation_raw,
            370
        );

        let dks = DksSlot {
            points: [10, 30, 30, 10],
            actions: [
                DksAction {
                    key: [16, 0, 4],
                    mask: 0b000_0100_1001,
                },
                DksAction::default(),
                DksAction::default(),
                DksAction::default(),
            ],
        };
        assert_eq!(DksSlot::from_bytes(&dks.to_bytes()), dks);

        let mut keys = vec![[16, 0, 4]; MAX_KEYS];
        let mut trigs = vec![KeyTrigger::default(); MAX_KEYS];
        let k_a = crate::keyboard::layout::KEY_A;
        let k_d = crate::keyboard::layout::KEY_D;
        let socd = SocdPair {
            key1_idx: k_a,
            key2_idx: k_d,
            priority: 1,
            slot1: 0,
            slot2: 1,
        };
        apply_socd_pair(&mut keys, &mut trigs, &socd, 0, 1);
        assert_eq!(trigs[k_a as usize].socd_priority, 1);
        assert_eq!(trigs[k_d as usize].socd_priority, 2);
        let parsed_pairs = extract_socd_pairs(&keys, &trigs);
        assert_eq!(parsed_pairs.len(), 1);
        assert_eq!(parsed_pairs[0].key1_idx, k_a);
        assert_eq!(parsed_pairs[0].key2_idx, k_d);

        let macros = vec![KbMacro {
            play_mode: 0,
            events: vec![
                KbMacroEvent {
                    kind: 2,
                    code: 26,
                    down: true,
                    delay_ms: 15,
                },
                KbMacroEvent {
                    kind: 2,
                    code: 26,
                    down: false,
                    delay_ms: 10,
                },
            ],
        }];
        let block = encode_macros_block(&macros, MACRO_AREA_SIZE).unwrap();
        let decoded = decode_macros_block(&block);
        assert_eq!(decoded[0].events, macros[0].events);

        // Unsolicited live travel packet (0xA0, big-endian r[6..8] = 1.420 mm = 0x058C)
        let mut lt = [0u8; 65];
        lt[1] = 0xA0;
        lt[2] = 16;
        lt[3] = 0;
        lt[4] = 26;
        lt[7] = 0x05;
        lt[8] = 0x8C;
        lt[11] = 2;
        assert_eq!(
            parse_unsolicited_report(&lt),
            Some(KbUnsolicited::LiveTravel {
                key_type: 16,
                code1: 0,
                code2: 26,
                depth_um: 1420,
                calib_state: 2,
            })
        );
    }

    #[test]
    fn test_rt_sub_001mm_precision_bounds_and_roundtrip() {
        assert!((rt_mm_bounds(0).0 - 0.01).abs() < 0.0001);
        assert!((rt_mm_bounds(1).0 - 0.005).abs() < 0.0001);
        assert!((rt_mm_bounds(2).0 - 0.001).abs() < 0.0001);
        assert!((rt_mm_bounds(2).1 - 0.511).abs() < 0.0001);

        let mut t5 = KeyTrigger::default();
        t5.set_rt_press_mm(0.005, 1);
        t5.set_rt_release_mm(0.005, 1);
        assert_eq!(t5.rt_press_raw, 1);
        assert_eq!(t5.rt_release_raw, 1);
        let r5 = KeyTrigger::from_bytes(&t5.to_bytes());
        assert!((r5.rt_press_mm() - 0.005).abs() < 0.0001);
        assert!((r5.rt_release_mm() - 0.005).abs() < 0.0001);

        let mut t1 = KeyTrigger::default();
        t1.set_rt_press_mm(0.001, 2);
        t1.set_rt_release_mm(0.511, 2);
        assert_eq!(t1.rt_press_raw, 1);
        assert_eq!(t1.rt_release_raw, 511);
        let r1 = KeyTrigger::from_bytes(&t1.to_bytes());
        assert!((r1.rt_press_mm() - 0.001).abs() < 0.0001);
        assert!((r1.rt_release_mm() - 0.511).abs() < 0.0001);
    }

    #[test]
    fn test_assign_socd_pair_clean_unlinks_orphan_and_reuses_slots() {
        use crate::keyboard::layout::{KEY_A, KEY_D, KEY_W};
        let mut keys = vec![[16, 0, 0]; MAX_KEYS];
        keys[KEY_W as usize] = [16, 0, 26];
        keys[KEY_A as usize] = [16, 0, 4];
        keys[KEY_D as usize] = [16, 0, 7];
        let mut trigs = vec![KeyTrigger::default(); MAX_KEYS];

        // Pair A <-> D
        assign_socd_pair_clean(&mut keys, &mut trigs, KEY_A, KEY_D, 1);
        assert_eq!(keys[KEY_A as usize], [148, 0, KEY_D]);
        assert_eq!(keys[KEY_D as usize], [148, 1, KEY_A]);
        assert_eq!(trigs[KEY_A as usize].socd_priority, 1);
        assert_eq!(trigs[KEY_D as usize].socd_priority, 2);

        // Re-pair A <-> W: D must be unlinked back to default HID 7 and slot 0,1 reused!
        assign_socd_pair_clean(&mut keys, &mut trigs, KEY_A, KEY_W, 0);
        assert_eq!(keys[KEY_D as usize], [16, 0, 7]);
        assert_eq!(trigs[KEY_D as usize].socd_priority, 0);
        assert_eq!(keys[KEY_A as usize], [148, 0, KEY_W]);
        assert_eq!(keys[KEY_W as usize], [148, 1, KEY_A]);
        let pairs = extract_socd_pairs(&keys, &trigs);
        assert_eq!(pairs.len(), 1);
        assert_eq!((pairs[0].key1_idx, pairs[0].key2_idx), (KEY_A, KEY_W));
    }

    #[test]
    fn test_macro_overflow_and_play_mode_roundtrip() {
        assert_eq!(macro_play_mode_to_ui(1), 0);
        assert_eq!(macro_play_mode_to_ui(0), 1);
        assert_eq!(macro_play_mode_to_ui(255), 2);
        assert_eq!(ui_to_macro_play_mode(0), 1);
        assert_eq!(ui_to_macro_play_mode(1), 0);
        assert_eq!(ui_to_macro_play_mode(2), 255);

        let empty_dks = DksSlot {
            points: [0, 0, 0, 0],
            actions: [DksAction::default(); 4],
        };
        assert_eq!(empty_dks.to_bytes(), [0u8; 24]);

        let active_zero_pts = DksSlot {
            points: [0, 0, 0, 0],
            actions: [
                DksAction {
                    key: [16, 0, 4],
                    mask: 1,
                },
                DksAction::default(),
                DksAction::default(),
                DksAction::default(),
            ],
        };
        assert_eq!(&active_zero_pts.to_bytes()[0..4], &[10, 30, 30, 10]);

        let macros = vec![KbMacro {
            play_mode: 255,
            events: vec![KbMacroEvent {
                kind: 2,
                code: 4,
                down: true,
                delay_ms: 25,
            }],
        }];
        let block = encode_macros_block(&macros, MACRO_AREA_SIZE).unwrap();
        let decoded = decode_macros_block(&block);
        assert_eq!(decoded[0].play_mode, 255);
        assert_eq!(decoded[0].events, macros[0].events);

        assert!(encode_macros_block(&macros, 68).is_err());
    }

    #[test]
    fn test_continuous_rt_os_mode_and_modifier_macro_helpers() {
        // Trigger modes: 0=Normal, 1=RT, 2=Continuous RT
        let mut t = KeyTrigger::default();
        assert!(!t.is_rt());
        assert!(!t.is_continuous_rt());
        t.key_mode = 1;
        assert!(t.is_rt());
        assert!(!t.is_continuous_rt());
        t.key_mode = 2;
        assert!(t.is_rt());
        assert!(t.is_continuous_rt());
        let round_crt = KeyTrigger::from_bytes(&t.to_bytes());
        assert!(round_crt.is_rt());
        assert!(round_crt.is_continuous_rt());

        // OS mode: 4 * profile + (0=Win, 2=Mac)
        let mut f = [0u8; 64];
        f[1] = 0x04; // Real factory Profile 1 Win mode
        let mut cfg = KbFuncConfig::from_bytes(&f);
        assert!(!cfg.is_mac_mode());
        cfg.lock_win = true;
        cfg.set_mac_mode(1, true);
        assert_eq!(cfg.os_mode, 6);
        assert!(cfg.is_mac_mode());
        assert!(!cfg.lock_win);
        let out_mac = cfg.apply_to_bytes(&f, false);
        assert_eq!(out_mac[1], 0x06);
        cfg.set_mac_mode(1, false);
        assert_eq!(cfg.os_mode, 4);
        assert!(!cfg.is_mac_mode());
        let out_win = cfg.apply_to_bytes(&out_mac, false);
        assert_eq!(out_win[1], 0x04);

        for prof in 0..=3u8 {
            cfg.set_mac_mode(prof, false);
            assert_eq!(cfg.os_mode, prof * 4);
            assert!(!cfg.is_mac_mode());
            cfg.set_mac_mode(prof, true);
            assert_eq!(cfg.os_mode, prof * 4 + 2);
            assert!(cfg.is_mac_mode());
        }

        // Modifier HID encode/decode helpers
        for (hid, bit) in [(224u8, 0x01u8), (225, 0x02), (227, 0x08), (231, 0x80)] {
            let e = encode_hid_key_entry(0, hid);
            assert_eq!(e, [16, bit, 0]);
            assert_eq!(decode_hid_picker_code(e), hid);
        }
        assert_eq!(encode_hid_key_entry(0x03, 4), [16, 0x03, 4]);
        assert_eq!(decode_hid_picker_code([16, 0x03, 4]), 4);
        assert_eq!(decode_hid_picker_code([16, 0x05, 0]), 0); // Multi-mod without key -> 0

        // Macro event helpers (kind=1 mod, kind=2 HID, kind=3 mouse)
        let ev_mod = make_macro_event_for_hid(225, true, 12);
        assert_eq!(ev_mod.kind, 1);
        assert_eq!(ev_mod.code, 0x02);
        assert_eq!(macro_event_label(&ev_mod), "L-Shift");

        let ev_key = make_macro_event_for_hid(26, false, 15);
        assert_eq!(ev_key.kind, 2);
        assert_eq!(ev_key.code, 26);
        assert_eq!(macro_event_label(&ev_key), "W");

        let ev_mouse = KbMacroEvent {
            kind: 3,
            code: 2,
            down: true,
            delay_ms: 10,
        };
        assert_eq!(macro_event_label(&ev_mouse), "Chuột Phải");
    }

    #[test]
    fn test_extract_socd_pairs_short_slice_no_panic() {
        let pairs = extract_socd_pairs(&[[148, 0, 99]], &[]);
        assert!(pairs.is_empty());
    }
}
