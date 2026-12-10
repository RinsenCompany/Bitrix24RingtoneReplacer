use crate::platform;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "Bitrix24RingtoneReplacer";
pub const DONATE_URL: &str = "https://t.tb.ru/pm_short/6Zt1NekmJMA";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub ringtone_path: String,
    pub outgoing_ringtone_path: String,
    pub volume: f32,
    pub fade_in_ms: u32,
    pub enable_incoming: bool,
    pub enable_outgoing: bool,
    pub onboarding_completed: bool,
    pub autostart: bool,
    pub enabled: bool,
    pub debug_mode: bool,
    pub max_ring_duration_sec: u64,
    pub cooldown_after_reset_sec: u64,
    pub bitrix_log_path: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ringtone_path: "ringtone.mp3".to_string(),
            outgoing_ringtone_path: String::new(),
            volume: 0.8,
            fade_in_ms: 500,
            enable_incoming: true,
            enable_outgoing: true,
            onboarding_completed: false,
            autostart: false,
            enabled: true,
            debug_mode: false,
            max_ring_duration_sec: 45,
            cooldown_after_reset_sec: 10,
            bitrix_log_path: String::new(),
        }
    }
}

pub fn get_exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Portable-first data directory:
/// - If `config.json` sits next to the executable (or on Windows portable builds), use exe dir.
/// - Otherwise (especially macOS `.app` bundles), use OS standard config dir.
pub fn get_data_dir() -> PathBuf {
    let exe_dir = get_exe_dir();
    let portable_cfg = exe_dir.join("config.json");
    if portable_cfg.exists() {
        return exe_dir;
    }
    if cfg!(windows) && !exe_dir.to_string_lossy().contains("\\Program Files") {
        return exe_dir;
    }
    if let Some(proj) = directories::ProjectDirs::from("com", "bitrix24-ringtone", APP_NAME) {
        let dir = proj.config_dir().to_path_buf();
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    exe_dir
}

pub fn get_config_path() -> PathBuf {
    get_data_dir().join("config.json")
}

pub fn get_log_path() -> PathBuf {
    get_data_dir().join("bitrix_ringtone.log")
}

pub fn load_config() -> AppConfig {
    let path = get_config_path();
    if !path.exists() {
        let mut cfg = AppConfig::default();
        cfg.autostart = platform::get_autostart_enabled();
        save_config(&cfg);
        return cfg;
    }

    match fs::read_to_string(&path) {
        Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
            Ok(mut cfg) => {
                cfg.volume = cfg.volume.clamp(0.0, 1.0);
                cfg.fade_in_ms = cfg.fade_in_ms.min(5000);
                cfg.max_ring_duration_sec = cfg.max_ring_duration_sec.clamp(10, 120);
                cfg
            }
            Err(err) => {
                log::warn!("Corrupted config.json ({err}); backing up and resetting to defaults.");
                let stamp = Local::now().format("%Y%m%d_%H%M%S");
                let backup = path.with_file_name(format!("config.corrupt.{stamp}.json"));
                let _ = fs::rename(&path, backup);
                let cfg = AppConfig::default();
                save_config(&cfg);
                cfg
            }
        },
        Err(err) => {
            log::warn!("Failed to read {}: {err}", path.display());
            AppConfig::default()
        }
    }
}

pub fn save_config(cfg: &AppConfig) {
    let path = get_config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, &json).is_ok() {
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::write(&path, &json);
                let _ = fs::remove_file(&tmp);
            }
        } else {
            let _ = fs::write(&path, &json);
        }
    }
}

pub fn resolve_ringtone_path(cfg: &AppConfig) -> PathBuf {
    let raw = if cfg.ringtone_path.trim().is_empty() {
        "ringtone.mp3"
    } else {
        cfg.ringtone_path.trim()
    };
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        get_data_dir().join(p)
    }
}

pub fn resolve_outgoing_ringtone_path(cfg: &AppConfig) -> PathBuf {
    let raw = cfg.outgoing_ringtone_path.trim();
    if !raw.is_empty() {
        let p = Path::new(raw);
        let candidate = if p.is_absolute() {
            p.to_path_buf()
        } else {
            get_data_dir().join(p)
        };
        if candidate.exists() {
            return candidate;
        }
    }
    resolve_ringtone_path(cfg)
}

#[cfg(test)]
mod tests {
    use super::{resolve_outgoing_ringtone_path, AppConfig};
    use std::fs;

    #[test]
    fn outgoing_ringtone_falls_back_or_uses_existing_custom() {
        let tmp_inc = std::env::temp_dir().join("b24_inc_test.mp3");
        let tmp_out = std::env::temp_dir().join("b24_out_test.mp3");
        let _ = fs::write(&tmp_inc, b"inc");
        let _ = fs::write(&tmp_out, b"out");

        let mut cfg = AppConfig::default();
        cfg.ringtone_path = tmp_inc.to_string_lossy().to_string();
        assert_eq!(resolve_outgoing_ringtone_path(&cfg), tmp_inc);

        cfg.outgoing_ringtone_path = tmp_out.to_string_lossy().to_string();
        assert_eq!(resolve_outgoing_ringtone_path(&cfg), tmp_out);

        cfg.outgoing_ringtone_path = "C:\\nonexistent_file_12345.mp3".to_string();
        assert_eq!(resolve_outgoing_ringtone_path(&cfg), tmp_inc);

        let _ = fs::remove_file(&tmp_inc);
        let _ = fs::remove_file(&tmp_out);
    }
}
