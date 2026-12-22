pub const KEY_W: u8 = 91;
pub const KEY_A: u8 = 89;
pub const KEY_S: u8 = 88;
pub const KEY_D: u8 = 90;
pub const KEY_C: u8 = 3;
pub const KEY_CAPS: u8 = 11;
pub const KEY_LSHIFT: u8 = 55;
pub const KEY_FN: u8 = 65;
pub const KEY_RT_BTN: u8 = 93;
pub const WASD_KEYS: [u8; 4] = [KEY_W, KEY_A, KEY_S, KEY_D];

#[derive(Debug, Clone, Copy)]
pub struct KeyGeom {
    pub matrix_idx: u8,
    pub default_hid: u8,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub override_label: &'static str,
}

impl KeyGeom {
    pub fn label(&self) -> &'static str {
        if !self.override_label.is_empty() {
            return self.override_label;
        }
        hid_usage_short_label(self.default_hid)
    }

    /// Encodes this physical key's Mix 87-III hardware default 3-byte entry `[type, code1, code2]`.
    pub const fn default_entry(&self) -> [u8; 3] {
        if self.matrix_idx == KEY_RT_BTN {
            return [240, 250, 0];
        }
        if self.matrix_idx == KEY_FN {
            return [240, 255, 1];
        }
        match self.default_hid {
            224 => [16, 0x01, 0], // L-Ctrl
            225 => [16, 0x02, 0], // L-Shift
            226 => [16, 0x04, 0], // L-Alt
            227 => [16, 0x08, 0], // L-Win
            228 => [16, 0x10, 0], // R-Ctrl
            229 => [16, 0x20, 0], // R-Shift
            230 => [16, 0x40, 0], // R-Alt
            231 => [16, 0x80, 0], // R-Win
            0 => [255, 0, 0],
            hid => [16, 0, hid],
        }
    }
}

/// Exact 88 physical keys + dedicated `RT` button geometry & hardware scan-matrix indices (`0..=93`)
/// of MCHOSE Mix 87-III (`VID 0x3837`, `PID 0x300D`), verified against hardware `CMD_KEYS_DEFAULT`.
pub const MIX87_KEYS: &[KeyGeom] = &[
    // Dedicated RT button at top-right above F11/F12
    KeyGeom {
        matrix_idx: KEY_RT_BTN,
        default_hid: 0,
        x: 13.5,
        y: 0.0,
        w: 0.75,
        h: 0.75,
        override_label: "RT",
    },
    // Row 1 (F-row, y = 1.25)
    KeyGeom {
        matrix_idx: 28,
        default_hid: 41,
        x: 0.0,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 70,
        default_hid: 58,
        x: 2.0,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 26,
        default_hid: 59,
        x: 3.0,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 68,
        default_hid: 60,
        x: 4.0,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 44,
        default_hid: 61,
        x: 5.0,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 22,
        default_hid: 62,
        x: 6.75,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 39,
        default_hid: 63,
        x: 7.75,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 16,
        default_hid: 64,
        x: 8.75,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 29,
        default_hid: 65,
        x: 9.75,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 73,
        default_hid: 66,
        x: 11.5,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 5,
        default_hid: 67,
        x: 12.5,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 30,
        default_hid: 68,
        x: 13.5,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 10,
        default_hid: 69,
        x: 14.5,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 76,
        default_hid: 70,
        x: 15.5,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 36,
        default_hid: 71,
        x: 16.5,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 79,
        default_hid: 72,
        x: 17.5,
        y: 1.25,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    // Row 2 (Numbers, y = 2.5)
    KeyGeom {
        matrix_idx: 72,
        default_hid: 53,
        x: 0.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 4,
        default_hid: 30,
        x: 1.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 48,
        default_hid: 31,
        x: 2.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 24,
        default_hid: 32,
        x: 3.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 0,
        default_hid: 33,
        x: 4.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 66,
        default_hid: 34,
        x: 5.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 83,
        default_hid: 35,
        x: 6.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 82,
        default_hid: 36,
        x: 7.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 51,
        default_hid: 37,
        x: 8.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 49,
        default_hid: 38,
        x: 9.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 71,
        default_hid: 39,
        x: 10.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 74,
        default_hid: 45,
        x: 11.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 32,
        default_hid: 46,
        x: 12.0,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 54,
        default_hid: 42,
        x: 13.0,
        y: 2.5,
        w: 2.25,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 80,
        default_hid: 73,
        x: 15.5,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 13,
        default_hid: 74,
        x: 16.5,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 87,
        default_hid: 75,
        x: 17.5,
        y: 2.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    // Row 3 (QWERTY, y = 3.5)
    KeyGeom {
        matrix_idx: 50,
        default_hid: 43,
        x: 0.0,
        y: 3.5,
        w: 1.5,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 6,
        default_hid: 20,
        x: 1.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: KEY_W,
        default_hid: 26,
        x: 2.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 46,
        default_hid: 8,
        x: 3.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 61,
        default_hid: 21,
        x: 4.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 17,
        default_hid: 23,
        x: 5.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 60,
        default_hid: 28,
        x: 6.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 38,
        default_hid: 24,
        x: 7.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 7,
        default_hid: 12,
        x: 8.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 27,
        default_hid: 18,
        x: 9.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 52,
        default_hid: 19,
        x: 10.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 8,
        default_hid: 47,
        x: 11.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 58,
        default_hid: 48,
        x: 12.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 14,
        default_hid: 49,
        x: 13.5,
        y: 3.5,
        w: 1.75,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 21,
        default_hid: 76,
        x: 15.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 35,
        default_hid: 77,
        x: 16.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 43,
        default_hid: 78,
        x: 17.5,
        y: 3.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    // Row 4 (ASDF, y = 4.5)
    KeyGeom {
        matrix_idx: KEY_CAPS,
        default_hid: 57,
        x: 0.0,
        y: 4.5,
        w: 1.75,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: KEY_A,
        default_hid: 4,
        x: 1.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: KEY_S,
        default_hid: 22,
        x: 2.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: KEY_D,
        default_hid: 7,
        x: 3.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 23,
        default_hid: 9,
        x: 4.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 45,
        default_hid: 10,
        x: 5.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 78,
        default_hid: 11,
        x: 6.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 12,
        default_hid: 13,
        x: 7.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 86,
        default_hid: 14,
        x: 8.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 42,
        default_hid: 15,
        x: 9.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 59,
        default_hid: 51,
        x: 10.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 15,
        default_hid: 52,
        x: 11.75,
        y: 4.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 62,
        default_hid: 40,
        x: 12.75,
        y: 4.5,
        w: 2.5,
        h: 1.0,
        override_label: "",
    },
    // Row 5 (ZXCV, y = 5.5)
    KeyGeom {
        matrix_idx: KEY_LSHIFT,
        default_hid: 225,
        x: 0.0,
        y: 5.5,
        w: 2.25,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 75,
        default_hid: 29,
        x: 2.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 69,
        default_hid: 27,
        x: 3.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: KEY_C,
        default_hid: 6,
        x: 4.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 67,
        default_hid: 25,
        x: 5.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 34,
        default_hid: 5,
        x: 6.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 56,
        default_hid: 17,
        x: 7.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 20,
        default_hid: 16,
        x: 8.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 64,
        default_hid: 54,
        x: 9.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 81,
        default_hid: 55,
        x: 10.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 18,
        default_hid: 56,
        x: 11.25,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 40,
        default_hid: 229,
        x: 12.25,
        y: 5.5,
        w: 3.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 19,
        default_hid: 82,
        x: 16.5,
        y: 5.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    // Row 6 (Bottom, y = 6.5)
    KeyGeom {
        matrix_idx: 33,
        default_hid: 224,
        x: 0.0,
        y: 6.5,
        w: 1.25,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 77,
        default_hid: 227,
        x: 1.25,
        y: 6.5,
        w: 1.25,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 9,
        default_hid: 226,
        x: 2.5,
        y: 6.5,
        w: 1.25,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 1,
        default_hid: 44,
        x: 3.75,
        y: 6.5,
        w: 6.5,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 37,
        default_hid: 230,
        x: 10.25,
        y: 6.5,
        w: 1.25,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: KEY_FN,
        default_hid: 0,
        x: 11.5,
        y: 6.5,
        w: 1.25,
        h: 1.0,
        override_label: "FN",
    },
    KeyGeom {
        matrix_idx: 57,
        default_hid: 101,
        x: 12.75,
        y: 6.5,
        w: 1.25,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 84,
        default_hid: 228,
        x: 14.0,
        y: 6.5,
        w: 1.25,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 41,
        default_hid: 80,
        x: 15.5,
        y: 6.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 63,
        default_hid: 81,
        x: 16.5,
        y: 6.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
    KeyGeom {
        matrix_idx: 85,
        default_hid: 79,
        x: 17.5,
        y: 6.5,
        w: 1.0,
        h: 1.0,
        override_label: "",
    },
];

pub const SWITCH_TYPES: &[(&str, u8)] = &[
    ("Mặc định (Default)", 0),
    ("Soda / Star", 1),
    ("KTEK Max", 2),
    ("Gateron Apollo", 3),
    ("Mount Tai GT", 4),
];

pub fn switch_type_label(id: u8) -> &'static str {
    SWITCH_TYPES
        .iter()
        .find(|&&(_, v)| v == id)
        .map(|&(s, _)| s)
        .unwrap_or("Không rõ")
}

pub const POLLING_RATES: &[(&str, u8)] = &[
    ("1000 Hz", 4),
    ("2000 Hz", 3),
    ("4000 Hz", 2),
    ("8000 Hz", 1),
];

pub fn polling_rate_label(code: u8) -> &'static str {
    POLLING_RATES
        .iter()
        .find(|&&(_, c)| c == code)
        .map(|&(s, _)| s)
        .unwrap_or("8000 Hz")
}

/// All 23 native Mix 87-III RGB effect IDs + 255 (Off).
pub const LIGHTING_EFFECTS: &[(u8, &str)] = &[
    (3, "Tĩnh (Static)"),
    (0, "Tùy chỉnh từng phím"),
    (6, "Sóng ngang"),
    (7, "Sóng dọc"),
    (1, "Cầu vồng xoay"),
    (2, "Chuyển sắc Gradient"),
    (4, "Hô hấp (Breathing)"),
    (5, "Disco"),
    (8, "Lan tỏa trung tâm"),
    (9, "Ánh sao (Starlight)"),
    (10, "Xoắn ốc (Spiral)"),
    (11, "Lên & Xuống"),
    (12, "Nảy (Bounce)"),
    (13, "Gợn sóng phản hồi"),
    (14, "Gợn sóng (Ripple)"),
    (15, "Dư ảnh (Afterimage)"),
    (16, "Pháo hoa phản hồi"),
    (17, "Cột sáng (Light Pillars)"),
    (18, "Dòng chảy chéo"),
    (19, "Mưa Laser"),
    (20, "Lấp lánh (Twinkle)"),
    (21, "Pháo hoa (Fireworks)"),
    (22, "Tam giác nảy"),
    (255, "Tắt đèn (OFF)"),
];

pub fn lighting_effect_label(effect_id: u8) -> &'static str {
    LIGHTING_EFFECTS
        .iter()
        .find(|&&(id, _)| id == effect_id)
        .map(|&(_, s)| s)
        .unwrap_or("Tùy chỉnh")
}

const fn build_matrix_lut() -> [u8; 128] {
    let mut lut = [0xFFu8; 128];
    let mut i = 0usize;
    while i < MIX87_KEYS.len() {
        let m = MIX87_KEYS[i].matrix_idx as usize;
        if m < 128 {
            lut[m] = i as u8;
        }
        i += 1;
    }
    lut
}

const MATRIX_TO_KEY_IDX: [u8; 128] = build_matrix_lut();

pub fn find_key_geom(matrix_idx: u8) -> Option<&'static KeyGeom> {
    let slot = *MATRIX_TO_KEY_IDX.get(matrix_idx as usize)?;
    if slot == 0xFF {
        None
    } else {
        MIX87_KEYS.get(slot as usize)
    }
}

pub fn key_name_by_matrix(matrix_idx: u8) -> &'static str {
    find_key_geom(matrix_idx).map(|k| k.label()).unwrap_or("?")
}

/// Complete standard HID keycode -> short keycap label table.
pub fn hid_usage_short_label(code: u8) -> &'static str {
    match code {
        4 => "A",
        5 => "B",
        6 => "C",
        7 => "D",
        8 => "E",
        9 => "F",
        10 => "G",
        11 => "H",
        12 => "I",
        13 => "J",
        14 => "K",
        15 => "L",
        16 => "M",
        17 => "N",
        18 => "O",
        19 => "P",
        20 => "Q",
        21 => "R",
        22 => "S",
        23 => "T",
        24 => "U",
        25 => "V",
        26 => "W",
        27 => "X",
        28 => "Y",
        29 => "Z",
        30 => "1",
        31 => "2",
        32 => "3",
        33 => "4",
        34 => "5",
        35 => "6",
        36 => "7",
        37 => "8",
        38 => "9",
        39 => "0",
        40 => "ENTER",
        41 => "ESC",
        42 => "BKSP",
        43 => "TAB",
        44 => "SPACE",
        45 => "-",
        46 => "=",
        47 => "[",
        48 => "]",
        49 => "\\",
        51 => ";",
        52 => "'",
        53 => "`",
        54 => ",",
        55 => ".",
        56 => "/",
        57 => "CAPS",
        58 => "F1",
        59 => "F2",
        60 => "F3",
        61 => "F4",
        62 => "F5",
        63 => "F6",
        64 => "F7",
        65 => "F8",
        66 => "F9",
        67 => "F10",
        68 => "F11",
        69 => "F12",
        70 => "PRT",
        71 => "SCR",
        72 => "PAU",
        73 => "INS",
        74 => "HOM",
        75 => "PGU",
        76 => "DEL",
        77 => "END",
        78 => "PGD",
        79 => "→",
        80 => "←",
        81 => "↓",
        82 => "↑",
        101 => "MENU",
        224 => "CTRL",
        225 => "SHIFT",
        226 => "ALT",
        227 => "WIN",
        228 => "RCTRL",
        229 => "RSHIFT",
        230 => "RALT",
        231 => "RWIN",
        _ => "—",
    }
}

/// Quick picker list for Remap / DKS / Mod-Tap / Toggle / Macro events.
pub const KEY_PICKER_OPTIONS: &[(u8, &str)] = &[
    (4, "A"),
    (5, "B"),
    (6, "C"),
    (7, "D"),
    (8, "E"),
    (9, "F"),
    (10, "G"),
    (11, "H"),
    (12, "I"),
    (13, "J"),
    (14, "K"),
    (15, "L"),
    (16, "M"),
    (17, "N"),
    (18, "O"),
    (19, "P"),
    (20, "Q"),
    (21, "R"),
    (22, "S"),
    (23, "T"),
    (24, "U"),
    (25, "V"),
    (26, "W"),
    (27, "X"),
    (28, "Y"),
    (29, "Z"),
    (30, "1"),
    (31, "2"),
    (32, "3"),
    (33, "4"),
    (34, "5"),
    (35, "6"),
    (36, "7"),
    (37, "8"),
    (38, "9"),
    (39, "0"),
    (40, "Enter"),
    (41, "Esc"),
    (42, "Backspace"),
    (43, "Tab"),
    (44, "Space"),
    (57, "Caps Lock"),
    (58, "F1"),
    (59, "F2"),
    (60, "F3"),
    (61, "F4"),
    (62, "F5"),
    (63, "F6"),
    (64, "F7"),
    (65, "F8"),
    (66, "F9"),
    (67, "F10"),
    (68, "F11"),
    (69, "F12"),
    (70, "Print Screen"),
    (73, "Insert"),
    (74, "Home"),
    (75, "Page Up"),
    (76, "Delete"),
    (77, "End"),
    (78, "Page Down"),
    (79, "Mũi tên Phải"),
    (80, "Mũi tên Trái"),
    (81, "Mũi tên Xuống"),
    (82, "Mũi tên Lên"),
    (224, "L-Ctrl"),
    (225, "L-Shift"),
    (226, "L-Alt"),
    (227, "L-Win"),
    (228, "R-Ctrl"),
    (229, "R-Shift"),
    (230, "R-Alt"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_key_geom_o1_lut_matches_table() {
        let mut seen = [false; 128];
        for k in MIX87_KEYS {
            assert!(
                !seen[k.matrix_idx as usize],
                "duplicate matrix_idx {}",
                k.matrix_idx
            );
            seen[k.matrix_idx as usize] = true;
            let found = find_key_geom(k.matrix_idx).expect("every layout entry must resolve");
            assert_eq!(found.matrix_idx, k.matrix_idx);
            assert_eq!(found.default_hid, k.default_hid);
            assert_ne!(found.default_entry()[0], 255);
        }
        assert_eq!(find_key_geom(KEY_W).unwrap().default_hid, 26);
        assert_eq!(find_key_geom(KEY_A).unwrap().default_hid, 4);
        assert_eq!(find_key_geom(KEY_S).unwrap().default_hid, 22);
        assert_eq!(find_key_geom(KEY_D).unwrap().default_hid, 7);
        assert_eq!(
            find_key_geom(KEY_RT_BTN).unwrap().default_entry(),
            [240, 250, 0]
        );
        for unused in [2u8, 25, 31, 47, 53, 95, 255] {
            assert!(find_key_geom(unused).is_none());
        }
    }
}
