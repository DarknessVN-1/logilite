use crate::monitor::tone::{SoftTone, MAX_SOFT_DIM};
use serde::{Deserialize, Serialize};

pub const PRESET_CINEMA: u8 = 1;
pub const PRESET_SCENERY: u8 = 2;
pub const PRESET_SRGB: u8 = 3;
pub const PRESET_RACING: u8 = 5;
pub const PRESET_FPS: u8 = 7;
pub const PRESET_MOBA: u8 = 8;

pub const PRESETS: [(u8, &str); 9] = [
    (PRESET_FPS, "FPS"),
    (PRESET_RACING, "Racing"),
    (6, "RTS/RPG"),
    (PRESET_MOBA, "MOBA"),
    (PRESET_CINEMA, "Cinema"),
    (PRESET_SCENERY, "Scenery"),
    (PRESET_SRGB, "sRGB"),
    (9, "Night Vision"),
    (4, "User"),
];

pub const COLOR_TEMP_6500K: u8 = 5;
pub const COLOR_TEMP_USER: u8 = 11;
pub const COLOR_TEMPS: [(u8, &str); 4] = [
    (COLOR_TEMP_6500K, "Ấm 6500K"),
    (6, "Chuẩn 7500K"),
    (8, "Lạnh 9300K"),
    (COLOR_TEMP_USER, "Tự chỉnh"),
];

pub const CROSSHAIRS: [(u8, &str); 7] = [
    (0, "Tắt"),
    (7, "Chấm xanh dương"),
    (8, "Chấm xanh lá"),
    (9, "Hồng tâm xanh dương"),
    (10, "Hồng tâm xanh lá"),
    (11, "Chữ thập xanh dương"),
    (12, "Chữ thập xanh lá"),
];

pub const MAX_PERCENT: u8 = 100;
pub const MAX_SHADOW_BOOST: u8 = 4;
pub const MAX_OVERDRIVE: u8 = 5;
pub const MAX_BLUE_LIGHT: u8 = 4;
pub const MAX_FPS_COUNTER: u8 = 2;

pub const PROFILE_COUNT: usize = 3;
pub const PROFILE_DAILY: usize = 0;
pub const PROFILE_VALORANT: usize = 1;
pub const PROFILE_MOVIE: usize = 2;
pub const PROFILE_NAMES: [&str; PROFILE_COUNT] = ["Thường ngày", "Valorant", "Xem phim"];

pub fn preset_label(preset: u8) -> &'static str {
    PRESETS
        .iter()
        .find(|(id, _)| *id == preset)
        .map_or("Không rõ", |(_, label)| label)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PictureState {
    pub preset: u8,
    pub brightness: u8,
    pub contrast: u8,
    pub color_temp: u8,
    pub rgb_gain: [u8; 3],
    pub saturation: u8,
    pub shadow_boost: u8,
    pub overdrive: u8,
    pub ascr: bool,
    pub tone: SoftTone,
}

impl Default for PictureState {
    fn default() -> Self {
        Self {
            preset: PRESET_SCENERY,
            brightness: 80,
            contrast: 80,
            color_temp: COLOR_TEMP_USER,
            rgb_gain: [100; 3],
            saturation: 50,
            shadow_boost: 0,
            overdrive: 3,
            ascr: false,
            tone: SoftTone::NEUTRAL,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PictureLocks {
    pub saturation: bool,
    pub color_temp: bool,
    pub shadow_boost: bool,
}

impl PictureLocks {
    pub fn for_preset(preset: u8) -> Self {
        let srgb = preset == PRESET_SRGB;
        Self {
            saturation: srgb || preset == PRESET_MOBA,
            color_temp: srgb,
            shadow_boost: srgb,
        }
    }
}

impl PictureState {
    fn with_white_of(base: &Self) -> Self {
        let locks = PictureLocks::for_preset(base.preset);
        if locks.color_temp || locks.saturation {
            return Self::default();
        }
        Self {
            preset: base.preset,
            color_temp: base.color_temp,
            rgb_gain: base.rgb_gain,
            ..Self::default()
        }
    }

    pub fn valorant(base: &Self) -> Self {
        Self {
            brightness: 100,
            shadow_boost: 3,
            overdrive: 4,
            tone: SoftTone {
                shadow: 20,
                ..SoftTone::NEUTRAL
            },
            ..Self::with_white_of(base)
        }
    }

    pub fn movie(base: &Self) -> Self {
        Self {
            brightness: 100,
            saturation: 54,
            tone: SoftTone {
                depth: 25,
                ..SoftTone::NEUTRAL
            },
            ..Self::with_white_of(base)
        }
    }

    pub fn is_valid(&self) -> bool {
        PRESETS.iter().any(|(id, _)| *id == self.preset)
            && self.brightness <= MAX_PERCENT
            && self.contrast <= MAX_PERCENT
            && COLOR_TEMPS.iter().any(|(id, _)| *id == self.color_temp)
            && self.rgb_gain.iter().all(|gain| *gain <= MAX_PERCENT)
            && self.saturation <= MAX_PERCENT
            && self.shadow_boost <= MAX_SHADOW_BOOST
            && self.overdrive <= MAX_OVERDRIVE
            && self.tone.is_valid()
    }

    pub fn matches(&self, other: &Self) -> bool {
        let locks = PictureLocks::for_preset(self.preset);
        let same_temp = self.color_temp == other.color_temp && self.rgb_gain == other.rgb_gain;
        self.preset == other.preset
            && self.brightness == other.brightness
            && self.contrast == other.contrast
            && self.overdrive == other.overdrive
            && self.ascr == other.ascr
            && self.tone == other.tone
            && (locks.saturation || self.saturation == other.saturation)
            && (locks.shadow_boost || self.shadow_boost == other.shadow_boost)
            && (locks.color_temp || same_temp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MonitorState {
    pub picture: PictureState,
    pub blue_light: u8,
    pub volume: u8,
    pub muted: bool,
    pub crosshair: u8,
    pub fps_counter: u8,
    pub hdr: bool,
    pub vrr: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonitorSetting {
    Preset(u8),
    Brightness(u8),
    Contrast(u8),
    ColorTemp(u8),
    RedGain(u8),
    GreenGain(u8),
    BlueGain(u8),
    Saturation(u8),
    ShadowBoost(u8),
    Overdrive(u8),
    Ascr(bool),
    BlueLight(u8),
    Volume(u8),
    Muted(bool),
    Crosshair(u8),
    FpsCounter(u8),
    SoftShadow(u8),
    SoftDepth(u8),
    SoftDim(u8),
}

impl MonitorSetting {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Preset(_) => "GameVisual",
            Self::Brightness(_) => "Độ sáng",
            Self::Contrast(_) => "Tương phản",
            Self::ColorTemp(_) => "Nhiệt màu",
            Self::RedGain(_) => "Kênh đỏ",
            Self::GreenGain(_) => "Kênh xanh lá",
            Self::BlueGain(_) => "Kênh xanh dương",
            Self::Saturation(_) => "Độ bão hòa",
            Self::ShadowBoost(_) => "Shadow Boost",
            Self::Overdrive(_) => "OverDrive",
            Self::Ascr(_) => "ASCR",
            Self::BlueLight(_) => "Lọc ánh sáng xanh",
            Self::Volume(_) => "Âm lượng",
            Self::Muted(_) => "Tắt tiếng",
            Self::Crosshair(_) => "Tâm ngắm",
            Self::FpsCounter(_) => "Bộ đếm FPS",
            Self::SoftShadow(_) => "Soi góc tối",
            Self::SoftDepth(_) => "Độ sâu màu",
            Self::SoftDim(_) => "Giảm sáng thêm",
        }
    }

    pub fn is_valid(&self) -> bool {
        match *self {
            Self::Preset(v) => PRESETS.iter().any(|(id, _)| *id == v),
            Self::ColorTemp(v) => COLOR_TEMPS.iter().any(|(id, _)| *id == v),
            Self::Crosshair(v) => CROSSHAIRS.iter().any(|(id, _)| *id == v),
            Self::Brightness(v)
            | Self::Contrast(v)
            | Self::RedGain(v)
            | Self::GreenGain(v)
            | Self::BlueGain(v)
            | Self::Saturation(v)
            | Self::Volume(v)
            | Self::SoftShadow(v)
            | Self::SoftDepth(v) => v <= MAX_PERCENT,
            Self::SoftDim(v) => v <= MAX_SOFT_DIM,
            Self::ShadowBoost(v) => v <= MAX_SHADOW_BOOST,
            Self::Overdrive(v) => v <= MAX_OVERDRIVE,
            Self::BlueLight(v) => v <= MAX_BLUE_LIGHT,
            Self::FpsCounter(v) => v <= MAX_FPS_COUNTER,
            Self::Ascr(_) | Self::Muted(_) => true,
        }
    }

    pub fn is_locked(&self, preset: u8) -> bool {
        let locks = PictureLocks::for_preset(preset);
        match self {
            Self::Saturation(_) => locks.saturation,
            Self::ShadowBoost(_) => locks.shadow_boost,
            Self::ColorTemp(_) | Self::RedGain(_) | Self::GreenGain(_) | Self::BlueGain(_) => {
                locks.color_temp
            }
            _ => false,
        }
    }

    pub fn is_soft(&self) -> bool {
        matches!(
            self,
            Self::SoftShadow(_) | Self::SoftDepth(_) | Self::SoftDim(_)
        )
    }

    pub fn changes_preset(&self) -> bool {
        matches!(self, Self::Preset(_) | Self::BlueLight(_))
    }

    pub fn is_picture(&self) -> bool {
        !matches!(
            self,
            Self::Volume(_) | Self::Muted(_) | Self::Crosshair(_) | Self::FpsCounter(_)
        )
    }

    pub fn store_in(&self, state: &mut MonitorState) {
        let picture = &mut state.picture;
        match *self {
            Self::Preset(v) => picture.preset = v,
            Self::Brightness(v) => picture.brightness = v,
            Self::Contrast(v) => picture.contrast = v,
            Self::ColorTemp(v) => picture.color_temp = v,
            Self::RedGain(v) => picture.rgb_gain[0] = v,
            Self::GreenGain(v) => picture.rgb_gain[1] = v,
            Self::BlueGain(v) => picture.rgb_gain[2] = v,
            Self::Saturation(v) => picture.saturation = v,
            Self::ShadowBoost(v) => picture.shadow_boost = v,
            Self::Overdrive(v) => picture.overdrive = v,
            Self::Ascr(v) => picture.ascr = v,
            Self::BlueLight(v) => state.blue_light = v,
            Self::Volume(v) => state.volume = v,
            Self::Muted(v) => state.muted = v,
            Self::Crosshair(v) => state.crosshair = v,
            Self::FpsCounter(v) => state.fps_counter = v,
            Self::SoftShadow(v) => picture.tone.shadow = v,
            Self::SoftDepth(v) => picture.tone.depth = v,
            Self::SoftDim(v) => picture.tone.dim = v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_profiles_keep_the_white_of_the_daily_picture() {
        let daily = PictureState {
            preset: PRESET_RACING,
            color_temp: 6,
            rgb_gain: [98, 100, 97],
            ..Default::default()
        };
        let valorant = PictureState::valorant(&daily);
        let movie = PictureState::movie(&daily);
        for picture in [valorant, movie] {
            assert!(picture.is_valid());
            assert_eq!(picture.preset, daily.preset);
            assert_eq!(picture.color_temp, daily.color_temp);
            assert_eq!(picture.rgb_gain, daily.rgb_gain);
            assert_eq!(picture.brightness, 100);
        }
        assert_eq!(valorant.saturation, 50);
        assert_eq!(movie.saturation, 54);
        assert!(!valorant.matches(&movie));
        assert!(!valorant.matches(&daily));
    }

    #[test]
    fn test_builtin_profiles_avoid_presets_that_lock_color() {
        for preset in [PRESET_SRGB, PRESET_MOBA] {
            let daily = PictureState {
                preset,
                ..Default::default()
            };
            assert_eq!(PictureState::valorant(&daily).preset, PRESET_SCENERY);
            assert_eq!(PictureState::movie(&daily).preset, PRESET_SCENERY);
        }
    }

    #[test]
    fn test_matches_ignores_only_values_the_preset_locks() {
        let base = PictureState::movie(&PictureState::default());
        let other_gain = PictureState {
            rgb_gain: [90, 80, 70],
            ..base
        };
        assert!(!base.matches(&other_gain));

        let srgb = PictureState {
            preset: PRESET_SRGB,
            ..base
        };
        let srgb_locked = PictureState {
            saturation: 10,
            shadow_boost: 3,
            color_temp: COLOR_TEMP_USER,
            ..srgb
        };
        assert!(srgb.matches(&srgb_locked));
    }

    #[test]
    fn test_setting_validation_rejects_values_outside_the_monitor_range() {
        assert!(MonitorSetting::Preset(PRESET_FPS).is_valid());
        assert!(!MonitorSetting::Preset(10).is_valid());
        assert!(!MonitorSetting::Brightness(101).is_valid());
        assert!(!MonitorSetting::Overdrive(6).is_valid());
        assert!(!MonitorSetting::ColorTemp(3).is_valid());
        assert!(!MonitorSetting::Crosshair(1).is_valid());
        assert!(MonitorSetting::Saturation(60).is_locked(PRESET_MOBA));
        assert!(!MonitorSetting::ShadowBoost(1).is_locked(PRESET_MOBA));
        assert!(MonitorSetting::ColorTemp(5).is_locked(PRESET_SRGB));
    }
}
