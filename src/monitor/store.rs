use crate::config;
use crate::monitor::picture::{
    PictureState, PROFILE_COUNT, PROFILE_DAILY, PROFILE_MOVIE, PROFILE_VALORANT,
};
use crate::monitor::tone::SoftTone;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorStore {
    pub first_seen: PictureState,
    pub profiles: [PictureState; PROFILE_COUNT],
    pub active_profile: usize,
    pub originals: Vec<PictureState>,
    #[serde(default)]
    pub tone: SoftTone,
    #[serde(default)]
    pub auto_switch: bool,
}

impl MonitorStore {
    pub fn seeded_from(current: PictureState) -> Self {
        Self {
            first_seen: current,
            profiles: [
                current,
                PictureState::valorant(&current),
                PictureState::movie(&current),
            ],
            active_profile: PROFILE_DAILY,
            originals: vec![current],
            tone: SoftTone::NEUTRAL,
            auto_switch: false,
        }
    }

    pub fn factory_profile(&self, idx: usize) -> PictureState {
        match idx {
            PROFILE_VALORANT => PictureState::valorant(&self.first_seen),
            PROFILE_MOVIE => PictureState::movie(&self.first_seen),
            _ => self.first_seen,
        }
    }

    pub fn record_original(&mut self, picture: PictureState) -> bool {
        let known = self.originals.iter().any(|o| o.preset == picture.preset);
        if !known && picture.is_valid() {
            self.originals.push(picture);
        }
        !known
    }

    fn is_valid(&self) -> bool {
        self.active_profile < PROFILE_COUNT
            && self.tone.is_valid()
            && self.first_seen.is_valid()
            && self.profiles.iter().all(PictureState::is_valid)
            && self.originals.iter().all(PictureState::is_valid)
    }
}

pub fn store_path(device_id: &str) -> PathBuf {
    let safe: String = device_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    config::app_data_dir().join(format!("monitor_{}.json", safe))
}

pub fn load(path: &Path) -> Result<Option<MonitorStore>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "Không đọc được {}: {}",
                config::display_safe_path(path),
                e
            ))
        }
    };
    let parsed = serde_json::from_str::<MonitorStore>(&text)
        .ok()
        .filter(MonitorStore::is_valid);
    if parsed.is_none() {
        fs::copy(path, path.with_extension("json.bad"))
            .map_err(|e| format!("Không giữ được bản hỏng của profile màn hình: {}", e))?;
    }
    Ok(parsed)
}

pub fn save(path: &Path, store: &MonitorStore) -> Result<(), String> {
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| format!("Lỗi serialize profile màn hình: {}", e))?;
    config::write_string_atomic(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::picture::PRESET_FPS;

    #[test]
    fn test_store_roundtrip_and_corrupt_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("logilite_mon_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("monitor_TEST.json");
        assert_eq!(load(&path).unwrap(), None);

        let store = MonitorStore::seeded_from(PictureState::default());
        save(&path, &store).unwrap();
        assert_eq!(load(&path).unwrap(), Some(store.clone()));

        let mut invalid = store;
        invalid.profiles[1].brightness = 200;
        save(&path, &invalid).unwrap();
        assert_eq!(load(&path).unwrap(), None);
        assert!(dir.join("monitor_TEST.json.bad").exists());

        fs::write(&path, "{broken").unwrap();
        assert_eq!(load(&path).unwrap(), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn test_original_is_recorded_once_per_preset() {
        let mut store = MonitorStore::seeded_from(PictureState::default());
        let fps = PictureState {
            preset: PRESET_FPS,
            ..Default::default()
        };
        assert!(store.record_original(fps));
        assert!(!store.record_original(PictureState {
            saturation: 65,
            ..fps
        }));
        assert_eq!(store.originals, vec![PictureState::default(), fps]);
    }

    #[test]
    fn test_store_path_keeps_only_safe_characters() {
        let path = store_path("AUS258A\\..\\x");
        assert_eq!(path.file_name().unwrap(), "monitor_AUS258Ax.json");
    }
}
