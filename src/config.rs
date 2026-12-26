use crate::mouse::profile::OnboardProfile;
use crate::win32;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn default_kb_profile_names() -> [String; 4] {
    [
        "Gaming FPS".into(),
        "Gõ văn bản".into(),
        "Profile 3".into(),
        "Profile 4".into(),
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub minimize_to_tray: bool,
    pub profile_names: [String; 5],
    pub split_xy_dpi: bool,
    pub kb_profile_names: [String; 4],
    pub last_device: u8,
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
            kb_profile_names: default_kb_profile_names(),
            last_device: 0,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboardProfileBackup {
    pub profile_index: u8,
    pub func_hex: String,
    pub defaults_hex: String,
    pub keys_layers_hex: Vec<String>,
    pub triggers_hex: String,
    pub dks_hex: String,
    pub mt_hex: String,
    pub tgl_hex: String,
    pub colors_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboardFactoryBackup {
    pub vid: u16,
    pub pid: u16,
    pub board_id: String,
    pub fw_version: String,
    pub created_unix: u64,
    pub base_hex: String,
    pub profiles: Vec<KeyboardProfileBackup>,
    pub macros_hex: String,
}

pub fn app_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("LogiLite")
    } else {
        PathBuf::from("LogiLiteData")
    }
}

/// Formats a path inside `%APPDATA%` using `%APPDATA%` to keep local usernames private.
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

pub fn keyboard_factory_backup_path() -> PathBuf {
    backups_dir().join("mix87_300d_factory.json")
}

pub fn load_config() -> AppConfig {
    load_config_from(&config_path())
}

fn load_config_from(path: &Path) -> AppConfig {
    let Ok(txt) = fs::read_to_string(path) else {
        return AppConfig::default();
    };
    serde_json::from_str(&txt).unwrap_or_else(|_| {
        let _ = fs::copy(path, path.with_extension("json.bad"));
        AppConfig::default()
    })
}

fn write_synced(path: &Path, content: &str) -> std::io::Result<()> {
    let result = fs::File::create(path).and_then(|mut file| {
        file.write_all(content.as_bytes())?;
        file.sync_all()
    });
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn make_unique_tmp_path(path: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let base = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    path.with_file_name(format!("{}.{}.{}.tmp", base, std::process::id(), seq))
}

pub(crate) fn write_string_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Không tạo được thư mục {}: {}",
                display_safe_path(parent),
                e
            )
        })?;
    }
    let tmp_path = make_unique_tmp_path(path);
    write_synced(&tmp_path, content).map_err(|e| {
        format!(
            "Không ghi được file tạm {}: {}",
            display_safe_path(&tmp_path),
            e
        )
    })?;
    if let Err(e) = win32::atomic_replace_file(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "Lưu an toàn tới {} thất bại: {}",
            display_safe_path(path),
            e
        ));
    }
    Ok(())
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("Lỗi serialize cấu hình: {}", e))?;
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
    let mut out = Vec::with_capacity(s.len() / 2);
    let mut hi: Option<u8> = None;
    for b in s.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        let nib = hex_nibble(b).ok_or_else(|| format!("Ký tự hex không hợp lệ (0x{:02X})", b))?;
        if let Some(h) = hi.take() {
            out.push((h << 4) | nib);
        } else {
            hi = Some(nib);
        }
    }
    if hi.is_some() {
        return Err("Chuỗi hex độ dài lẻ".into());
    }
    Ok(out)
}

fn save_immutable_json(path: &Path, json: &str) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    let dir = backups_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục sao lưu: {}", e))?;
    let tmp_path = make_unique_tmp_path(path);
    write_synced(&tmp_path, json).map_err(|e| {
        format!(
            "Không ghi được file sao lưu tạm {}: {}",
            display_safe_path(&tmp_path),
            e
        )
    })?;
    match win32::atomic_create_file_no_overwrite(&tmp_path, path) {
        Ok(true) => Ok(true),
        Ok(false) => {
            let _ = fs::remove_file(&tmp_path);
            Ok(false)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            Err(e)
        }
    }
}

/// Saves an immutable mouse factory backup JSON once per `unit_id`.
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
        .map_err(|e| format!("Lỗi serialize sao lưu chuột: {}", e))?;
    let _ = save_immutable_json(&path, &json)?;
    Ok(path)
}

pub fn load_factory_backup(unit_id: &str) -> Result<FactoryBackup, String> {
    let path = factory_backup_path(unit_id);
    let txt = fs::read_to_string(&path).map_err(|e| {
        format!(
            "Không đọc được bản sao lưu gốc ({}): {}",
            display_safe_path(&path),
            e
        )
    })?;
    serde_json::from_str(&txt).map_err(|e| format!("File sao lưu gốc bị lỗi định dạng: {}", e))
}

/// Saves an immutable Mix 87-III factory backup once (returns `(path, newly_created)`).
pub fn save_keyboard_factory_backup_once(
    backup: &KeyboardFactoryBackup,
) -> Result<(PathBuf, bool), String> {
    let path = keyboard_factory_backup_path();
    let json = serde_json::to_string_pretty(backup)
        .map_err(|e| format!("Lỗi serialize sao lưu bàn phím: {}", e))?;
    let created = save_immutable_json(&path, &json)?;
    Ok((path, created))
}

pub fn load_keyboard_factory_backup() -> Result<KeyboardFactoryBackup, String> {
    let path = keyboard_factory_backup_path();
    let txt = fs::read_to_string(&path).map_err(|e| {
        format!(
            "Không đọc được sao lưu gốc bàn phím ({}): {}",
            display_safe_path(&path),
            e
        )
    })?;
    serde_json::from_str(&txt).map_err(|e| format!("File sao lưu bàn phím bị lỗi định dạng: {}", e))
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
    let payload = ExportedProfile {
        name: name.to_string(),
        profile: profile.clone(),
    };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Lỗi serialize profile: {}", e))?;
    write_string_atomic(path, &json)
}

pub fn import_profile_from_file(path: &Path) -> Result<ExportedProfile, String> {
    let txt = fs::read_to_string(path)
        .map_err(|e| format!("Không đọc được file {}: {}", display_safe_path(path), e))?;
    serde_json::from_str(&txt).map_err(|e| format!("File JSON profile không hợp lệ: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_config_keeps_known_fields_and_preserves_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("logilite_cfg_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");

        fs::write(&path, r#"{"minimize_to_tray": false}"#).unwrap();
        let partial = load_config_from(&path);
        assert!(!partial.minimize_to_tray);
        assert_eq!(partial.profile_names, AppConfig::default().profile_names);

        fs::write(&path, "{broken").unwrap();
        assert_eq!(load_config_from(&path), AppConfig::default());
        let kept = fs::read_to_string(dir.join("config.json.bad")).unwrap();
        assert_eq!(kept, "{broken");
        fs::remove_dir_all(&dir).unwrap();
    }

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
    fn test_config_backward_compat_ignores_legacy_language_field() {
        let legacy_json = r#"{
            "minimize_to_tray": true,
            "profile_names": ["Mặc định", "FPS / Valorant", "Văn phòng", "Profile 4", "Profile 5"],
            "split_xy_dpi": false,
            "language": "vi"
        }"#;
        let cfg: AppConfig = serde_json::from_str(legacy_json).unwrap();
        assert!(cfg.minimize_to_tray);
        assert_eq!(cfg.kb_profile_names[0], "Gaming FPS");
        assert_eq!(cfg.last_device, 0);
    }
}
