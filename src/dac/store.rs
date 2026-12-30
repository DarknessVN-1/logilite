use crate::config;
use crate::dac::eq::{EqBank, EqTuning, BUILT_IN_NAMES, PROFILE_ORIGINAL, PROFILE_VALORANT};
use crate::dac::options::DacOptions;
use serde::{Deserialize, Deserializer, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_PROFILES: usize = 8;
pub const MAX_NAME_CHARS: usize = 24;
const STORE_FILE: &str = "dac_black_pearl.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqProfile {
    pub name: String,
    pub tuning: EqTuning,
}

pub fn built_in_profiles(original: EqBank) -> Vec<EqProfile> {
    [original, EqBank::valorant()]
        .into_iter()
        .zip(BUILT_IN_NAMES)
        .map(|(bank, name)| EqProfile {
            name: name.into(),
            tuning: EqTuning::from_bank(bank),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DacStore {
    pub first_seen: EqBank,
    #[serde(default)]
    pub first_options: Option<DacOptions>,
    #[serde(deserialize_with = "read_profiles")]
    pub profiles: Vec<EqProfile>,
    pub active_profile: usize,
    #[serde(default)]
    pub auto_switch: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredProfile {
    Named(EqProfile),
    BankOnly(EqBank),
}

fn read_profiles<'de, D: Deserializer<'de>>(source: D) -> Result<Vec<EqProfile>, D::Error> {
    let stored = Vec::<StoredProfile>::deserialize(source)?;
    Ok(stored
        .into_iter()
        .enumerate()
        .map(|(idx, profile)| match profile {
            StoredProfile::Named(profile) => profile,
            StoredProfile::BankOnly(bank) => EqProfile {
                name: BUILT_IN_NAMES.get(idx).copied().unwrap_or("EQ").into(),
                tuning: EqTuning::from_bank(bank),
            },
        })
        .collect())
}

impl DacStore {
    pub fn seeded_from(current: EqBank) -> Self {
        Self {
            first_seen: current,
            first_options: None,
            profiles: built_in_profiles(current),
            active_profile: PROFILE_ORIGINAL,
            auto_switch: false,
        }
    }

    pub fn factory_tuning(&self, idx: usize) -> Option<EqTuning> {
        match idx {
            PROFILE_ORIGINAL => Some(EqTuning::from_bank(self.first_seen)),
            PROFILE_VALORANT => Some(EqTuning::from_bank(EqBank::valorant())),
            _ => None,
        }
    }

    pub fn checked_name(&self, name: &str, skip: Option<usize>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("Gõ tên profile trước đã".into());
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("Tên profile dài tối đa {MAX_NAME_CHARS} ký tự"));
        }
        let taken = self
            .profiles
            .iter()
            .enumerate()
            .any(|(idx, p)| Some(idx) != skip && p.name.to_lowercase() == name.to_lowercase());
        if taken {
            return Err(format!("Đã có profile tên {name}"));
        }
        Ok(name.into())
    }

    fn is_valid(&self) -> bool {
        (BUILT_IN_NAMES.len()..=MAX_PROFILES).contains(&self.profiles.len())
            && self.active_profile < self.profiles.len()
            && self.first_seen.is_valid()
            && self.first_options.is_none_or(|options| options.is_valid())
            && self
                .profiles
                .iter()
                .all(|p| !p.name.is_empty() && p.tuning.bank.is_valid())
    }
}

pub fn store_path() -> PathBuf {
    config::app_data_dir().join(STORE_FILE)
}

pub fn load(path: &Path) -> Result<Option<DacStore>, String> {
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
    let parsed = serde_json::from_str::<DacStore>(&text)
        .ok()
        .filter(DacStore::is_valid);
    if parsed.is_none() {
        fs::copy(path, path.with_extension("json.bad"))
            .map_err(|e| format!("Không giữ được bản hỏng của profile EQ: {}", e))?;
    }
    Ok(parsed)
}

pub fn save(path: &Path, store: &DacStore) -> Result<(), String> {
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| format!("Lỗi serialize profile EQ: {}", e))?;
    config::write_string_atomic(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_roundtrip_and_corrupt_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("logilite_dac_store_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(STORE_FILE);
        assert_eq!(load(&path).unwrap(), None);

        let store = DacStore::seeded_from(EqBank::default());
        save(&path, &store).unwrap();
        assert_eq!(load(&path).unwrap(), Some(store.clone()));

        let mut invalid = store;
        invalid.profiles[1].tuning.bank.bands[0].freq_hz = 0;
        save(&path, &invalid).unwrap();
        assert_eq!(load(&path).unwrap(), None);
        assert!(path.with_extension("json.bad").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn test_a_file_with_unnamed_profiles_keeps_its_tuning() {
        let mut store = DacStore::seeded_from(EqBank::default());
        store.active_profile = PROFILE_VALORANT;
        store.profiles[1].tuning.set_preamp_db(-7);
        let mut old = serde_json::to_value(&store).unwrap();
        old.as_object_mut().unwrap().remove("first_options");
        for profile in old["profiles"].as_array_mut().unwrap() {
            *profile = profile["tuning"]["bank"].take();
        }
        assert_eq!(serde_json::from_value::<DacStore>(old).unwrap(), store);
    }

    #[test]
    fn test_names_are_trimmed_and_must_be_new() {
        let store = DacStore::seeded_from(EqBank::default());
        assert_eq!(store.checked_name("  Nhạc ", None).unwrap(), "Nhạc");
        assert!(store.checked_name("   ", None).is_err());
        assert!(store.checked_name("valorant", None).is_err());
        assert!(store
            .checked_name("valorant", Some(PROFILE_VALORANT))
            .is_ok());
        assert!(store.checked_name(&"a".repeat(25), None).is_err());
    }
}
