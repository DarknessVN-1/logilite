use crate::profile::OnboardProfile;
use crate::win32;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Vi,
    En,
}

impl Language {
    pub fn pick(self, vi: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Vi => vi,
            Self::En => en,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Vi => "VI",
            Self::En => "EN",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub minimize_to_tray: bool,
    pub profile_names: [String; 5],
    pub split_xy_dpi: bool,
    #[serde(default)]
    pub language: Language,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            minimize_to_tray: true,
            profile_names: [
                "Mặc định".into(),
                "FPS / Valorant".into(),
                "Văn phòng".into(),
                "Profile 4".into(),
                "Profile 5".into(),
            ],
            split_xy_dpi: false,
            language: Language::Vi,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactoryBackup {
    pub unit_id: String,
    pub model_name: String,
    pub created_unix: u64,
    pub sector_size: usize,
    pub directory_hex: String,
    pub profiles_hex: Vec<(u16, String)>,
    pub rom_profile_hex: Option<String>,
}

pub fn app_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("LogiLite")
    } else {
        PathBuf::from("LogiLiteData")
    }
}

/// Formats a path inside `%APPDATA%` using the `%APPDATA%` variable so UI displays
/// and screenshots never leak the user's Windows account name.
pub fn display_safe_path(path: &Path) -> String {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if let Ok(rel) = path.strip_prefix(&appdata) {
            return format!("%APPDATA%\\{}", rel.display());
        }
    }
    path.display().to_string()
}

pub fn backups_dir() -> PathBuf {
    app_data_dir().join("backups")
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn factory_backup_path(unit_id: &str) -> PathBuf {
    let safe_id: String = unit_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let name = if safe_id.is_empty() {
        "factory_default.json".to_string()
    } else {
        format!("factory_{}.json", safe_id)
    };
    backups_dir().join(name)
}

pub fn load_config() -> AppConfig {
    let p = config_path();
    if let Ok(txt) = fs::read_to_string(&p) {
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&txt) {
            return cfg;
        }
    }
    AppConfig::default()
}

fn make_unique_tmp_path(path: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let base = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    path.with_file_name(format!("{}.{}.{}.tmp", base, std::process::id(), seq))
}

fn write_string_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed to create directory {}: {}",
                display_safe_path(parent),
                e
            )
        })?;
    }
    let tmp_path = make_unique_tmp_path(path);
    fs::write(&tmp_path, content).map_err(|e| {
        format!(
            "Failed to write temp file {}: {}",
            display_safe_path(&tmp_path),
            e
        )
    })?;
    if let Err(e) = win32::atomic_replace_file(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed atomic save to {}: {}",
            display_safe_path(path),
            e
        ));
    }
    Ok(())
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("Config serialize error: {}", e))?;
    write_string_atomic(&config_path(), &json)
}

pub fn encode_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

#[inline]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn decode_hex(s: &str) -> Result<Vec<u8>, String> {
    decode_hex_lang(s, Language::Vi)
}

pub fn decode_hex_lang(s: &str, lang: Language) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() / 2);
    let mut hi: Option<u8> = None;
    for b in s.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        let nib = hex_nibble(b).ok_or_else(|| match lang {
            Language::Vi => format!("Ký tự hex không hợp lệ (0x{:02X})", b),
            Language::En => format!("Invalid hex byte (0x{:02X})", b),
        })?;
        if let Some(h) = hi.take() {
            out.push((h << 4) | nib);
        } else {
            hi = Some(nib);
        }
    }
    if hi.is_some() {
        return Err(lang
            .pick("Chuỗi hex độ dài lẻ", "Odd-length hex string")
            .into());
    }
    Ok(out)
}

/// Saves an immutable factory backup JSON once per `unit_id` (never overwrites an existing backup).
pub fn save_factory_backup_once(
    unit_id: &str,
    model_name: &str,
    sector_size: usize,
    directory_raw: &[u8],
    profiles_raw: &[(u16, Vec<u8>)],
    rom_raw: Option<&[u8]>,
) -> Result<PathBuf, String> {
    let path = factory_backup_path(unit_id);
    if path.exists() {
        return Ok(path);
    }
    let dir = backups_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create backups directory: {}", e))?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let backup = FactoryBackup {
        unit_id: unit_id.to_string(),
        model_name: model_name.to_string(),
        created_unix: now,
        sector_size,
        directory_hex: encode_hex(directory_raw),
        profiles_hex: profiles_raw
            .iter()
            .map(|(sec, data)| (*sec, encode_hex(data)))
            .collect(),
        rom_profile_hex: rom_raw.map(encode_hex),
    };
    let json = serde_json::to_string_pretty(&backup)
        .map_err(|e| format!("Backup serialize error: {}", e))?;
    let tmp_path = make_unique_tmp_path(&path);
    fs::write(&tmp_path, &json).map_err(|e| {
        format!(
            "Failed to write temp backup {}: {}",
            display_safe_path(&tmp_path),
            e
        )
    })?;
    match win32::atomic_create_file_no_overwrite(&tmp_path, &path) {
        Ok(true) => Ok(path),
        Ok(false) => {
            let _ = fs::remove_file(&tmp_path);
            Ok(path)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            Err(e)
        }
    }
}

pub fn load_factory_backup(unit_id: &str) -> Result<FactoryBackup, String> {
    load_factory_backup_lang(unit_id, Language::Vi)
}

pub fn load_factory_backup_lang(unit_id: &str, lang: Language) -> Result<FactoryBackup, String> {
    let path = factory_backup_path(unit_id);
    let txt = fs::read_to_string(&path).map_err(|e| match lang {
        Language::Vi => format!(
            "Không đọc được bản sao lưu gốc ({}): {}",
            display_safe_path(&path),
            e
        ),
        Language::En => format!(
            "Failed to read factory backup ({}): {}",
            display_safe_path(&path),
            e
        ),
    })?;
    serde_json::from_str(&txt).map_err(|e| match lang {
        Language::Vi => format!("File sao lưu gốc bị lỗi định dạng: {}", e),
        Language::En => format!("Invalid factory backup JSON format: {}", e),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedProfile {
    pub name: String,
    pub profile: OnboardProfile,
}

pub fn export_profile_to_file(
    path: &Path,
    name: &str,
    profile: &OnboardProfile,
) -> Result<(), String> {
    export_profile_to_file_lang(path, name, profile, Language::Vi)
}

pub fn export_profile_to_file_lang(
    path: &Path,
    name: &str,
    profile: &OnboardProfile,
    lang: Language,
) -> Result<(), String> {
    let payload = ExportedProfile {
        name: name.to_string(),
        profile: profile.clone(),
    };
    let json = serde_json::to_string_pretty(&payload).map_err(|e| match lang {
        Language::Vi => format!("Lỗi serialize profile: {}", e),
        Language::En => format!("Profile serialize error: {}", e),
    })?;
    write_string_atomic(path, &json)
}

pub fn import_profile_from_file(path: &Path) -> Result<ExportedProfile, String> {
    import_profile_from_file_lang(path, Language::Vi)
}

pub fn import_profile_from_file_lang(
    path: &Path,
    lang: Language,
) -> Result<ExportedProfile, String> {
    let txt = fs::read_to_string(path).map_err(|e| match lang {
        Language::Vi => format!("Không đọc được file {}: {}", display_safe_path(path), e),
        Language::En => format!("Failed to read file {}: {}", display_safe_path(path), e),
    })?;
    serde_json::from_str(&txt).map_err(|e| match lang {
        Language::Vi => format!("File JSON profile không hợp lệ: {}", e),
        Language::En => format!("Invalid profile JSON file: {}", e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hex_encode_decode_roundtrip() {
        let src = [0x00u8, 0x0A, 0x7F, 0x80, 0xFF];
        let hex = encode_hex(&src);
        assert_eq!(hex, "000a7f80ff");
        assert_eq!(decode_hex(&hex).unwrap(), src);
        assert_eq!(decode_hex("00 0A\n7F 80 FF").unwrap(), src);
        assert!(decode_hex("abc").is_err());
        assert!(decode_hex("zz").is_err());
    }

    #[test]
    fn test_display_safe_path_masks_appdata() {
        let p = app_data_dir().join("backups").join("factory_sample.json");
        let shown = display_safe_path(&p);
        if std::env::var("APPDATA").is_ok() {
            assert_eq!(shown, r"%APPDATA%\LogiLite\backups\factory_sample.json");
        }
    }

    #[test]
    fn test_write_string_atomic_create_and_replace() {
        let dir = std::env::temp_dir().join(format!("logilite_test_{}", std::process::id()));
        let file = dir.join("atomic.json");
        write_string_atomic(&file, "{\"v\":1}").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "{\"v\":1}");
        write_string_atomic(&file, "{\"v\":2}").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "{\"v\":2}");
        let leftover_tmps: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftover_tmps.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_decode_hex_multibyte_utf8_no_panic() {
        assert!(decode_hex("aéa").is_err());
        assert!(decode_hex("éé").is_err());
        assert!(decode_hex("00🔥ff").is_err());
        assert_eq!(
            decode_hex_lang("abc", Language::En).unwrap_err(),
            "Odd-length hex string"
        );
    }

    #[test]
    fn test_atomic_create_file_no_overwrite_is_immutable() {
        let dir = std::env::temp_dir().join(format!("logilite_immut_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dst = dir.join("backup.json");
        let tmp1 = make_unique_tmp_path(&dst);
        fs::write(&tmp1, "original").unwrap();
        assert!(win32::atomic_create_file_no_overwrite(&tmp1, &dst).unwrap());
        assert_eq!(fs::read_to_string(&dst).unwrap(), "original");

        let tmp2 = make_unique_tmp_path(&dst);
        fs::write(&tmp2, "overwrite").unwrap();
        assert!(!win32::atomic_create_file_no_overwrite(&tmp2, &dst).unwrap());
        let _ = fs::remove_file(&tmp2);
        assert_eq!(fs::read_to_string(&dst).unwrap(), "original");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_config_language_serde_and_default() {
        // Legacy config without "language" field must deserialize to Language::Vi
        let legacy_json = r#"{
            "minimize_to_tray": true,
            "profile_names": ["A", "B", "C", "D", "E"],
            "split_xy_dpi": false
        }"#;
        let legacy: AppConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.language, Language::Vi);

        // Explicit "en" deserializes and roundtrips
        let en_json = r#"{
            "minimize_to_tray": false,
            "profile_names": ["Default", "FPS", "Office", "P4", "P5"],
            "split_xy_dpi": true,
            "language": "en"
        }"#;
        let en_cfg: AppConfig = serde_json::from_str(en_json).unwrap();
        assert_eq!(en_cfg.language, Language::En);
        assert_eq!(en_cfg.language.code(), "EN");
        assert_eq!(en_cfg.language.pick("Xin chào", "Hello"), "Hello");

        let serialized = serde_json::to_string(&en_cfg).unwrap();
        assert!(serialized.contains(r#""language":"en""#));
        let roundtrip: AppConfig = serde_json::from_str(&serialized).unwrap();
        assert_eq!(roundtrip.language, Language::En);
    }
}
