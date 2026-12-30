use crate::monitor::picture::{
    MonitorSetting, MonitorState, PictureState, COLOR_TEMP_USER, PRESET_SRGB,
};
use crate::monitor::tone::SoftTone;
use std::time::Duration;

pub const VCP_BRIGHTNESS: u8 = 0x10;
pub const VCP_CONTRAST: u8 = 0x12;
pub const VCP_COLOR_TEMP: u8 = 0x14;
pub const VCP_RED_GAIN: u8 = 0x16;
pub const VCP_GREEN_GAIN: u8 = 0x18;
pub const VCP_BLUE_GAIN: u8 = 0x1A;
pub const VCP_VOLUME: u8 = 0x62;
pub const VCP_SATURATION: u8 = 0x8A;
pub const VCP_MUTE: u8 = 0x8D;
pub const VCP_GAME_VISUAL: u8 = 0xDC;
pub const VCP_OVERDRIVE: u8 = 0xE0;
pub const VCP_HDR: u8 = 0xE2;
pub const VCP_CROSSHAIR: u8 = 0xE3;
pub const VCP_SHADOW_BOOST: u8 = 0xE5;
pub const VCP_BLUE_LIGHT: u8 = 0xE6;
pub const VCP_FPS_COUNTER: u8 = 0xEA;
pub const VCP_MODE_RESET: u8 = 0xEC;
pub const VCP_ASUS_ID: u8 = 0xEF;
pub const VCP_FLAGS: u8 = 0xFD;

pub const ASUS_GAMING_ID: u16 = 177;
const FLAG_VRR: u16 = 0x0001;
const FLAG_ASCR: u16 = 0x0002;
const RESET_CURRENT_MODE: u16 = 1;
const MUTE_ON: u16 = 1;
const MUTE_OFF: u16 = 2;

const PRESET_SETTLE: Duration = Duration::from_millis(350);
const VERIFY_DELAY: Duration = Duration::from_millis(60);
const VERIFY_READS: usize = 3;
const WRITE_ROUNDS: usize = 2;

pub trait DdcBus {
    fn read(&mut self, code: u8) -> Result<u16, String>;
    fn write(&mut self, code: u8, value: u16) -> Result<(), String>;
    fn set_tone(&mut self, tone: SoftTone) -> Result<(), String>;
    fn pause(&mut self, duration: Duration);
}

fn read_byte(bus: &mut impl DdcBus, code: u8) -> Result<u8, String> {
    bus.read(code).map(|value| (value & 0xFF) as u8)
}

pub fn read_preset(bus: &mut impl DdcBus) -> Result<u8, String> {
    read_byte(bus, VCP_GAME_VISUAL)
}

pub fn read_picture(bus: &mut impl DdcBus) -> Result<PictureState, String> {
    Ok(PictureState {
        preset: read_preset(bus)?,
        brightness: read_byte(bus, VCP_BRIGHTNESS)?,
        contrast: read_byte(bus, VCP_CONTRAST)?,
        color_temp: read_byte(bus, VCP_COLOR_TEMP)?,
        rgb_gain: [
            read_byte(bus, VCP_RED_GAIN)?,
            read_byte(bus, VCP_GREEN_GAIN)?,
            read_byte(bus, VCP_BLUE_GAIN)?,
        ],
        saturation: read_byte(bus, VCP_SATURATION)?,
        shadow_boost: read_byte(bus, VCP_SHADOW_BOOST)?,
        overdrive: read_byte(bus, VCP_OVERDRIVE)?,
        ascr: bus.read(VCP_FLAGS)? & FLAG_ASCR != 0,
        tone: SoftTone::NEUTRAL,
    })
}

pub fn is_hdr(bus: &mut impl DdcBus) -> Result<bool, String> {
    bus.read(VCP_HDR).map(|value| value != 0)
}

pub fn read_state(bus: &mut impl DdcBus) -> Result<MonitorState, String> {
    Ok(MonitorState {
        picture: read_picture(bus)?,
        blue_light: read_byte(bus, VCP_BLUE_LIGHT)?,
        volume: read_byte(bus, VCP_VOLUME)?,
        muted: bus.read(VCP_MUTE)? == MUTE_ON,
        crosshair: read_byte(bus, VCP_CROSSHAIR)?,
        fps_counter: read_byte(bus, VCP_FPS_COUNTER)?,
        hdr: is_hdr(bus)?,
        vrr: bus.read(VCP_FLAGS)? & FLAG_VRR != 0,
    })
}

fn encode(bus: &mut impl DdcBus, setting: MonitorSetting) -> Result<(u8, u16), String> {
    Ok(match setting {
        MonitorSetting::Preset(v) => (VCP_GAME_VISUAL, v.into()),
        MonitorSetting::Brightness(v) => (VCP_BRIGHTNESS, v.into()),
        MonitorSetting::Contrast(v) => (VCP_CONTRAST, v.into()),
        MonitorSetting::ColorTemp(v) => (VCP_COLOR_TEMP, v.into()),
        MonitorSetting::RedGain(v) => (VCP_RED_GAIN, v.into()),
        MonitorSetting::GreenGain(v) => (VCP_GREEN_GAIN, v.into()),
        MonitorSetting::BlueGain(v) => (VCP_BLUE_GAIN, v.into()),
        MonitorSetting::Saturation(v) => (VCP_SATURATION, v.into()),
        MonitorSetting::ShadowBoost(v) => (VCP_SHADOW_BOOST, v.into()),
        MonitorSetting::Overdrive(v) => (VCP_OVERDRIVE, v.into()),
        MonitorSetting::BlueLight(v) => (VCP_BLUE_LIGHT, v.into()),
        MonitorSetting::Volume(v) => (VCP_VOLUME, v.into()),
        MonitorSetting::Crosshair(v) => (VCP_CROSSHAIR, v.into()),
        MonitorSetting::FpsCounter(v) => (VCP_FPS_COUNTER, v.into()),
        MonitorSetting::SoftShadow(_)
        | MonitorSetting::SoftDepth(_)
        | MonitorSetting::SoftDim(_) => {
            return Err(format!("{} không phải mục của màn hình", setting.label()));
        }
        MonitorSetting::Muted(on) => (VCP_MUTE, if on { MUTE_ON } else { MUTE_OFF }),
        MonitorSetting::Ascr(on) => {
            let flags = bus.read(VCP_FLAGS)?;
            let next = if on {
                flags | FLAG_ASCR
            } else {
                flags & !FLAG_ASCR
            };
            (VCP_FLAGS, next)
        }
    })
}

pub fn write_verified(bus: &mut impl DdcBus, setting: MonitorSetting) -> Result<(), String> {
    if !setting.is_valid() {
        return Err(format!("{}: giá trị không hợp lệ", setting.label()));
    }
    let (code, value) = encode(bus, setting)?;
    let settle = if setting.changes_preset() {
        PRESET_SETTLE
    } else {
        VERIFY_DELAY
    };
    let mut last = Err(format!("Màn hình không nhận {}", setting.label()));
    for _ in 0..WRITE_ROUNDS {
        bus.write(code, value)?;
        bus.pause(settle);
        for _ in 0..VERIFY_READS {
            match bus.read(code) {
                Ok(got) if got == value => return Ok(()),
                Ok(got) => {
                    last = Err(format!(
                        "Màn hình không nhận {} (gửi {}, đọc lại {})",
                        setting.label(),
                        value,
                        got
                    ));
                }
                Err(e) => last = Err(e),
            }
            bus.pause(VERIFY_DELAY);
        }
    }
    last
}

fn persist_overdrive(bus: &mut impl DdcBus) -> Result<(), String> {
    let brightness = bus.read(VCP_BRIGHTNESS)?;
    bus.write(VCP_BRIGHTNESS, brightness)?;
    bus.pause(VERIFY_DELAY);
    Ok(())
}

pub fn write_setting(
    bus: &mut impl DdcBus,
    preset: u8,
    setting: MonitorSetting,
) -> Result<(), String> {
    if setting.is_locked(preset) {
        return Err(format!(
            "Chế độ GameVisual này không cho chỉnh {}",
            setting.label()
        ));
    }
    write_verified(bus, setting)?;
    if matches!(setting, MonitorSetting::Overdrive(_)) {
        persist_overdrive(bus)?;
    }
    Ok(())
}

pub fn enter_preset(bus: &mut impl DdcBus, preset: u8) -> Result<PictureState, String> {
    if read_byte(bus, VCP_BLUE_LIGHT)? != 0 {
        write_verified(bus, MonitorSetting::BlueLight(0))?;
    }
    if read_preset(bus)? != preset {
        write_verified(bus, MonitorSetting::Preset(preset))?;
    }
    read_picture(bus)
}

pub fn write_picture(
    bus: &mut impl DdcBus,
    current: &PictureState,
    target: &PictureState,
) -> Result<(), String> {
    let mut settings = Vec::new();
    let mut push_if = |changed: bool, setting: MonitorSetting| {
        if changed && !setting.is_locked(target.preset) {
            settings.push(setting);
        }
    };
    let gain_stale = |i: usize| current.rgb_gain[i] != target.rgb_gain[i];
    let any_gain_stale = (0..3).any(gain_stale);
    push_if(
        any_gain_stale && current.color_temp != COLOR_TEMP_USER,
        MonitorSetting::ColorTemp(COLOR_TEMP_USER),
    );
    push_if(gain_stale(0), MonitorSetting::RedGain(target.rgb_gain[0]));
    push_if(gain_stale(1), MonitorSetting::GreenGain(target.rgb_gain[1]));
    push_if(gain_stale(2), MonitorSetting::BlueGain(target.rgb_gain[2]));
    let temp_before = if any_gain_stale {
        COLOR_TEMP_USER
    } else {
        current.color_temp
    };
    push_if(
        temp_before != target.color_temp,
        MonitorSetting::ColorTemp(target.color_temp),
    );
    push_if(
        current.contrast != target.contrast,
        MonitorSetting::Contrast(target.contrast),
    );
    push_if(
        current.saturation != target.saturation,
        MonitorSetting::Saturation(target.saturation),
    );
    push_if(
        current.shadow_boost != target.shadow_boost,
        MonitorSetting::ShadowBoost(target.shadow_boost),
    );
    push_if(
        current.ascr != target.ascr,
        MonitorSetting::Ascr(target.ascr),
    );
    push_if(
        current.brightness != target.brightness,
        MonitorSetting::Brightness(target.brightness),
    );
    push_if(
        current.overdrive != target.overdrive,
        MonitorSetting::Overdrive(target.overdrive),
    );

    let failures: Vec<String> = settings
        .into_iter()
        .filter_map(|setting| write_setting(bus, target.preset, setting).err())
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

pub fn restore_picture(bus: &mut impl DdcBus, original: &PictureState) -> Result<(), String> {
    let current = enter_preset(bus, original.preset)?;
    write_picture(bus, &current, original)?;
    if original.preset != PRESET_SRGB {
        return Ok(());
    }
    bus.write(VCP_MODE_RESET, RESET_CURRENT_MODE)?;
    bus.pause(PRESET_SETTLE);
    let after_reset = read_picture(bus)?;
    write_picture(bus, &after_reset, original)
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use crate::monitor::picture::{PRESET_RACING, PRESET_SCENERY};
    use std::collections::HashMap;

    pub struct FakeMonitor {
        pub preset: u16,
        pub per_preset: HashMap<(u16, u8), u16>,
        pub globals: HashMap<u8, u16>,
        pub live_overdrive: Option<u16>,
        pub tone: SoftTone,
        pub srgb_touched: bool,
        pub writes: Vec<(u8, u16)>,
        pub reject: Option<u8>,
        pub offline: bool,
    }

    const PER_PRESET: [(u8, u16); 9] = [
        (VCP_BRIGHTNESS, 90),
        (VCP_CONTRAST, 80),
        (VCP_COLOR_TEMP, 11),
        (VCP_RED_GAIN, 100),
        (VCP_GREEN_GAIN, 100),
        (VCP_BLUE_GAIN, 100),
        (VCP_SATURATION, 50),
        (VCP_SHADOW_BOOST, 0),
        (VCP_OVERDRIVE, 3),
    ];

    impl Default for FakeMonitor {
        fn default() -> Self {
            let mut per_preset = HashMap::new();
            for preset in 1..=9u16 {
                for (code, value) in PER_PRESET {
                    per_preset.insert((preset, code), value);
                }
            }
            per_preset.insert((u16::from(PRESET_SRGB), VCP_COLOR_TEMP), 5);
            per_preset.insert((u16::from(PRESET_SCENERY), VCP_BRIGHTNESS), 100);
            per_preset.insert((u16::from(PRESET_SCENERY), VCP_SHADOW_BOOST), 3);
            let globals = HashMap::from([
                (VCP_BLUE_LIGHT, 0),
                (VCP_VOLUME, 100),
                (VCP_MUTE, MUTE_OFF),
                (VCP_CROSSHAIR, 0),
                (VCP_FPS_COUNTER, 0),
                (VCP_HDR, 0),
                (VCP_FLAGS, FLAG_VRR),
                (VCP_ASUS_ID, ASUS_GAMING_ID),
            ]);
            Self {
                preset: PRESET_SCENERY.into(),
                per_preset,
                globals,
                live_overdrive: None,
                tone: SoftTone::NEUTRAL,
                srgb_touched: false,
                writes: Vec::new(),
                reject: None,
                offline: false,
            }
        }
    }

    impl DdcBus for FakeMonitor {
        fn read(&mut self, code: u8) -> Result<u16, String> {
            if self.offline {
                return Err("offline".into());
            }
            if code == VCP_GAME_VISUAL {
                return Ok(self.preset);
            }
            if code == VCP_OVERDRIVE {
                if let Some(live) = self.live_overdrive {
                    return Ok(live);
                }
            }
            self.per_preset
                .get(&(self.preset, code))
                .or_else(|| self.globals.get(&code))
                .copied()
                .ok_or_else(|| format!("unsupported 0x{:02X}", code))
        }

        fn write(&mut self, code: u8, value: u16) -> Result<(), String> {
            if self.offline {
                return Err("offline".into());
            }
            self.writes.push((code, value));
            if self.reject == Some(code) {
                return Ok(());
            }
            match code {
                VCP_GAME_VISUAL => {
                    self.live_overdrive = None;
                    self.preset = value;
                    if self.srgb_touched {
                        self.per_preset
                            .insert((PRESET_SRGB.into(), VCP_COLOR_TEMP), 11);
                    }
                }
                VCP_OVERDRIVE => self.live_overdrive = Some(value),
                VCP_BLUE_LIGHT => {
                    self.live_overdrive = None;
                    self.preset = PRESET_RACING.into();
                    self.globals.insert(code, value);
                }
                VCP_MODE_RESET => {
                    self.srgb_touched &= self.preset != u16::from(PRESET_SRGB);
                    let default_temp = if self.preset == u16::from(PRESET_SRGB) {
                        5
                    } else {
                        11
                    };
                    self.per_preset
                        .insert((self.preset, VCP_COLOR_TEMP), default_temp);
                }
                VCP_BRIGHTNESS if self.globals[&VCP_BLUE_LIGHT] != 0 => {}
                _ => {
                    let gain = matches!(code, VCP_RED_GAIN | VCP_GREEN_GAIN | VCP_BLUE_GAIN);
                    if gain {
                        self.per_preset.insert((self.preset, VCP_COLOR_TEMP), 11);
                    }
                    self.srgb_touched |= self.preset == u16::from(PRESET_SRGB);
                    if let Some(live) = self.live_overdrive.take() {
                        self.per_preset.insert((self.preset, VCP_OVERDRIVE), live);
                    }
                    if let Some(slot) = self.per_preset.get_mut(&(self.preset, code)) {
                        *slot = value;
                    } else {
                        self.globals.insert(code, value);
                    }
                }
            }
            Ok(())
        }

        fn set_tone(&mut self, tone: SoftTone) -> Result<(), String> {
            self.tone = tone;
            Ok(())
        }

        fn pause(&mut self, _duration: Duration) {}
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeMonitor;
    use super::*;
    use crate::monitor::picture::{PRESET_CINEMA, PRESET_FPS, PRESET_SCENERY, PRESET_SRGB};

    fn apply(bus: &mut FakeMonitor, target: &PictureState) -> Result<(), String> {
        let current = enter_preset(bus, target.preset)?;
        write_picture(bus, &current, target)
    }

    #[test]
    fn test_apply_picture_survives_leaving_and_returning_to_the_preset() {
        let mut bus = FakeMonitor::default();
        let before = read_picture(&mut bus).unwrap();
        for (preset, picture) in [
            (PRESET_FPS, PictureState::valorant(&PictureState::default())),
            (PRESET_CINEMA, PictureState::movie(&PictureState::default())),
        ] {
            let target = PictureState {
                preset,
                rgb_gain: [93, 97, 100],
                saturation: 65,
                ..picture
            };
            apply(&mut bus, &target).unwrap();
            let target = PictureState {
                tone: SoftTone::NEUTRAL,
                ..target
            };
            assert!(read_picture(&mut bus).unwrap().matches(&target));
            assert_eq!(enter_preset(&mut bus, PRESET_SCENERY).unwrap(), before);
            let again = enter_preset(&mut bus, target.preset).unwrap();
            assert!(again.matches(&target));
        }
    }

    #[test]
    fn test_applying_the_same_picture_twice_writes_nothing() {
        let mut bus = FakeMonitor::default();
        apply(&mut bus, &PictureState::valorant(&PictureState::default())).unwrap();
        bus.writes.clear();
        apply(&mut bus, &PictureState::valorant(&PictureState::default())).unwrap();
        assert!(bus.writes.is_empty());
    }

    #[test]
    fn test_blue_light_is_cleared_before_a_preset_is_selected() {
        let mut bus = FakeMonitor::default();
        write_setting(&mut bus, PRESET_SCENERY, MonitorSetting::BlueLight(2)).unwrap();
        assert_ne!(read_preset(&mut bus).unwrap(), PRESET_SCENERY);
        let entered = enter_preset(&mut bus, PRESET_FPS).unwrap();
        assert_eq!(entered.preset, PRESET_FPS);
        assert_eq!(bus.read(VCP_BLUE_LIGHT).unwrap(), 0);
    }

    #[test]
    fn test_ascr_toggle_keeps_the_other_flag_bits() {
        let mut bus = FakeMonitor::default();
        write_setting(&mut bus, PRESET_SCENERY, MonitorSetting::Ascr(true)).unwrap();
        assert_eq!(bus.read(VCP_FLAGS).unwrap(), FLAG_VRR | FLAG_ASCR);
        write_setting(&mut bus, PRESET_SCENERY, MonitorSetting::Ascr(false)).unwrap();
        assert_eq!(bus.read(VCP_FLAGS).unwrap(), FLAG_VRR);
    }

    #[test]
    fn test_restore_brings_back_srgb_temperature_and_hidden_gains() {
        let mut bus = FakeMonitor::default();
        let srgb = enter_preset(&mut bus, PRESET_SRGB).unwrap();
        write_setting(&mut bus, PRESET_SRGB, MonitorSetting::Brightness(40)).unwrap();
        write_setting(&mut bus, PRESET_SRGB, MonitorSetting::Overdrive(5)).unwrap();
        restore_picture(&mut bus, &srgb).unwrap();
        enter_preset(&mut bus, PRESET_SCENERY).unwrap();
        assert_eq!(enter_preset(&mut bus, PRESET_SRGB).unwrap(), srgb);

        let movie = PictureState {
            preset: PRESET_CINEMA,
            tone: SoftTone::NEUTRAL,
            ..PictureState::movie(&PictureState::default())
        };
        apply(&mut bus, &movie).unwrap();
        for setting in [MonitorSetting::RedGain(70), MonitorSetting::BlueGain(80)] {
            write_setting(&mut bus, movie.preset, setting).unwrap();
        }
        restore_picture(&mut bus, &movie).unwrap();
        assert_eq!(read_picture(&mut bus).unwrap(), movie);
    }

    #[test]
    fn test_locked_and_invalid_settings_never_reach_the_monitor() {
        let mut bus = FakeMonitor::default();
        assert!(write_setting(&mut bus, PRESET_SRGB, MonitorSetting::Saturation(60)).is_err());
        assert!(write_setting(&mut bus, PRESET_FPS, MonitorSetting::Brightness(120)).is_err());
        assert!(bus.writes.is_empty());
    }

    #[test]
    fn test_ignored_write_is_reported_and_other_values_still_apply() {
        let mut bus = FakeMonitor {
            reject: Some(VCP_SATURATION),
            ..Default::default()
        };
        let err = apply(
            &mut bus,
            &PictureState {
                saturation: 65,
                shadow_boost: 1,
                ..PictureState::valorant(&PictureState::default())
            },
        )
        .unwrap_err();
        assert!(err.contains("Độ bão hòa"));
        let got = read_picture(&mut bus).unwrap();
        assert_eq!(got.saturation, 50);
        assert_eq!(got.shadow_boost, 1);
        assert_eq!(got.overdrive, 4);
    }
}
