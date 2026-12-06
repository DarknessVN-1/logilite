use crate::profile::OnboardProfile;
use crate::win32;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub minimize_to_tray: bool,
    pub profile_names: [String; 5],
    pub split_xy_dpi: bool,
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

fn write_string_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Không tạo được thư mục {}: {}", parent.display(), e))?;
    }
    let mut tmp_name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    tmp_name.push(".tmp");
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, content)
        .map_err(|e| format!("Không ghi được tệp tạm {}: {}", tmp_path.display(), e))?;
    if let Err(e) = win32::atomic_replace_file(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "Không thể lưu nguyên tử tới {}: {}",
            display_safe_path(path),
            e
        ));
    }
    Ok(())
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("Lỗi serialize config: {}", e))?;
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

pub fn decode_hex(s: &str) -> Result<Vec<u8>, String> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return Err("Chuỗi hex độ dài lẻ".into());
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for i in (0..clean.len()).step_by(2) {
        let b = u8::from_str_radix(&clean[i..i + 2], 16)
            .map_err(|e| format!("Hex không hợp lệ: {}", e))?;
        out.push(b);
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
    fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục backups: {}", e))?;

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
        .map_err(|e| format!("Lỗi serialize backup: {}", e))?;
    write_string_atomic(&path, &json)?;
    Ok(path)
}

pub fn load_factory_backup(unit_id: &str) -> Result<FactoryBackup, String> {
    let path = factory_backup_path(unit_id);
    let txt = fs::read_to_string(&path)
        .map_err(|e| format!("Không đọc được bản sao lưu gốc ({}): {}", path.display(), e))?;
    serde_json::from_str(&txt).map_err(|e| format!("File sao lưu gốc bị lỗi định dạng: {}", e))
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
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let payload = ExportedProfile {
        name: name.to_string(),
        profile: profile.clone(),
    };
    let json =
        serde_json::to_string_pretty(&payload).map_err(|e| format!("Lỗi serialize: {}", e))?;
    write_string_atomic(path, &json)
}

pub fn import_profile_from_file(path: &Path) -> Result<ExportedProfile, String> {
    let txt = fs::read_to_string(path)
        .map_err(|e| format!("Không đọc được file {}: {}", path.display(), e))?;
    serde_json::from_str(&txt).map_err(|e| format!("File JSON profile không hợp lệ: {}", e))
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
        assert!(!dir.join("atomic.json.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
