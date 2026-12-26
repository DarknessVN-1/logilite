use crate::config;
use crate::win32::{self, CreateDCW, DeleteDC, GetDeviceGammaRamp, SetDeviceGammaRamp, HDC};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const RAMP_STEPS: usize = 256;
const RAMP_LEN: usize = RAMP_STEPS * 3;
const RAMP_MAX: f32 = 65535.0;
const SHADOW_STRENGTH: f32 = 1.5;
const DEPTH_STRENGTH: f32 = 0.25;
const RAMP_TOLERANCE: u16 = 600;
pub const MAX_SOFT_DIM: u8 = 45;

type Ramp = [u16; RAMP_LEN];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SoftTone {
    pub shadow: u8,
    pub depth: u8,
    pub dim: u8,
}

impl SoftTone {
    pub const NEUTRAL: Self = Self {
        shadow: 0,
        depth: 0,
        dim: 0,
    };

    pub fn is_valid(&self) -> bool {
        self.shadow <= 100 && self.depth <= 100 && self.dim <= MAX_SOFT_DIM
    }

    fn curve(&self, x: f32) -> f32 {
        let lift = SHADOW_STRENGTH * f32::from(self.shadow) / 100.0;
        let lifted = x + lift * x * (1.0 - x).powi(3);
        lifted.powf(1.0 + DEPTH_STRENGTH * f32::from(self.depth) / 100.0)
    }

    fn compose(&self, base: &Ramp) -> Ramp {
        let mut out = [0; RAMP_LEN];
        let scale = 1.0 - f32::from(self.dim) / 100.0;
        for channel in 0..3 {
            let table = &base[channel * RAMP_STEPS..(channel + 1) * RAMP_STEPS];
            for step in 0..RAMP_STEPS {
                let x = step as f32 / (RAMP_STEPS - 1) as f32;
                let at = self.curve(x).clamp(0.0, 1.0) * (RAMP_STEPS - 1) as f32;
                let low = at.floor() as usize;
                let high = (low + 1).min(RAMP_STEPS - 1);
                let mix = at - low as f32;
                let value = f32::from(table[low]) * (1.0 - mix) + f32::from(table[high]) * mix;
                let floor = x * RAMP_MAX * 0.5;
                let ceiling = floor + RAMP_MAX * 0.5;
                out[channel * RAMP_STEPS + step] =
                    (value * scale).clamp(floor, ceiling).round() as u16;
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SavedBase {
    adapter: String,
    base: Vec<u16>,
}

static ENGAGED: Mutex<Option<SavedBase>> = Mutex::new(None);

struct DisplayDc(HDC);

impl DisplayDc {
    fn open(adapter: &str) -> Result<Self, String> {
        let name = win32::to_wide_null(adapter);
        let dc = unsafe {
            CreateDCW(
                name.as_ptr(),
                name.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if dc.is_null() {
            return Err("Không mở được kênh màu của card đồ họa".into());
        }
        Ok(Self(dc))
    }

    fn read(&self) -> Result<Ramp, String> {
        let mut ramp = [0; RAMP_LEN];
        if unsafe { GetDeviceGammaRamp(self.0, ramp.as_mut_ptr().cast()) } == 0 {
            return Err("Không đọc được đường cong màu của card đồ họa".into());
        }
        Ok(ramp)
    }

    fn write(&self, ramp: &Ramp) -> Result<(), String> {
        let accepted = unsafe { SetDeviceGammaRamp(self.0, ramp.as_ptr().cast()) } != 0;
        let applied = accepted
            && self
                .read()?
                .iter()
                .zip(ramp)
                .all(|(got, want)| got.abs_diff(*want) <= RAMP_TOLERANCE);
        if applied {
            Ok(())
        } else {
            Err("Windows từ chối đường cong màu này".into())
        }
    }
}

impl Drop for DisplayDc {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.0);
        }
    }
}

fn base_path() -> PathBuf {
    config::app_data_dir().join("monitor_ramp.json")
}

fn load_saved_base() -> Option<SavedBase> {
    let text = fs::read_to_string(base_path()).ok()?;
    serde_json::from_str::<SavedBase>(&text)
        .ok()
        .filter(|saved| saved.base.len() == RAMP_LEN)
}

fn restore_base(saved: &SavedBase) -> Result<(), String> {
    let ramp: &Ramp = saved
        .base
        .as_slice()
        .try_into()
        .map_err(|_| "Bản lưu đường cong màu bị hỏng".to_string())?;
    DisplayDc::open(&saved.adapter)?.write(ramp)?;
    match fs::remove_file(base_path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("Không xóa được bản lưu đường cong màu: {}", e))
        }
        _ => Ok(()),
    }
}

pub fn release() -> Result<(), String> {
    let mut engaged = ENGAGED.lock();
    let Some(saved) = engaged.take().or_else(load_saved_base) else {
        return Ok(());
    };
    let restored = restore_base(&saved);
    if restored.is_err() {
        *engaged = Some(saved);
    }
    restored
}

pub fn apply(adapter: &str, tone: SoftTone) -> Result<(), String> {
    if tone == SoftTone::NEUTRAL {
        return release();
    }
    let mut engaged = ENGAGED.lock();
    let previous = engaged.take().or_else(load_saved_base);
    let saved = match previous {
        Some(saved) if saved.adapter == adapter => saved,
        other => {
            if let Some(old) = other {
                let _ = restore_base(&old);
            }
            let saved = SavedBase {
                adapter: adapter.to_string(),
                base: DisplayDc::open(adapter)?.read()?.to_vec(),
            };
            let json = serde_json::to_string(&saved)
                .map_err(|e| format!("Lỗi serialize đường cong màu: {}", e))?;
            config::write_string_atomic(&base_path(), &json)?;
            saved
        }
    };
    let base: Ramp = saved
        .base
        .as_slice()
        .try_into()
        .map_err(|_| "Bản lưu đường cong màu bị hỏng".to_string())?;
    *engaged = Some(saved);
    DisplayDc::open(adapter)?.write(&tone.compose(&base))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> Ramp {
        std::array::from_fn(|i| ((i % RAMP_STEPS) * 257) as u16)
    }

    #[test]
    fn test_neutral_tone_leaves_the_ramp_untouched() {
        assert_eq!(SoftTone::NEUTRAL.compose(&identity()), identity());
    }

    #[test]
    fn test_every_tone_is_monotonic_and_keeps_pure_black() {
        for shadow in (0..=100).step_by(20) {
            for depth in (0..=100).step_by(20) {
                for dim in (0..=MAX_SOFT_DIM).step_by(15) {
                    let tone = SoftTone { shadow, depth, dim };
                    let ramp = tone.compose(&identity());
                    for channel in ramp.chunks(RAMP_STEPS) {
                        assert_eq!(channel[0], 0, "{tone:?}");
                        assert!(channel.windows(2).all(|w| w[0] <= w[1]), "{tone:?}");
                        if dim == 0 {
                            assert_eq!(channel[255], u16::MAX, "{tone:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_shadow_lifts_dark_tones_and_depth_lowers_midtones() {
        let base = identity();
        let shadow = SoftTone {
            shadow: 30,
            ..SoftTone::NEUTRAL
        }
        .compose(&base);
        assert!(shadow[25] > base[25] + 1500);
        assert!(shadow[230].abs_diff(base[230]) < 100);
        let depth = SoftTone {
            depth: 40,
            ..SoftTone::NEUTRAL
        }
        .compose(&base);
        assert!(depth[128] < base[128] - 1500);
    }

    #[test]
    #[ignore = "changes the color curve of the ASUS monitor and restores it"]
    fn test_live_tones_are_accepted_and_restored() {
        use crate::monitor::ddc::AsusMonitor;
        let adapter = AsusMonitor::open().expect("ASUS monitor").adapter_name();
        let read = || DisplayDc::open(&adapter).unwrap().read().unwrap();
        let before = read();
        println!(
            "base identity={} saved={}",
            before == identity(),
            base_path().exists()
        );
        let mut rejected = Vec::new();
        for shadow in [0, 30, 100] {
            for depth in [0, 40, 100] {
                for dim in [0, 20, MAX_SOFT_DIM] {
                    let tone = SoftTone { shadow, depth, dim };
                    if let Err(e) = apply(&adapter, tone) {
                        rejected.push((tone, e));
                    }
                }
            }
        }
        release().unwrap();
        assert_eq!(read(), before);
        assert!(!base_path().exists());
        assert!(rejected.is_empty(), "{rejected:?}");
    }
}
