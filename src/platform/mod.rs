#[cfg(windows)]
mod windows;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(windows)]
pub use windows::{
    count_bitrix_processes, find_bitrix_log_path, get_autostart_enabled, get_logical_work_area,
    set_autostart_enabled, set_bitrix_muted, SingleInstanceGuard,
};

#[cfg(target_os = "macos")]
pub use macos::{
    count_bitrix_processes, find_bitrix_log_path, get_autostart_enabled, get_logical_work_area,
    set_autostart_enabled, set_bitrix_muted, SingleInstanceGuard,
};

pub fn autostart_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Запускать вместе с macOS"
    } else {
        "Запускать вместе с Windows"
    }
}

pub fn supports_per_app_mute() -> bool {
    cfg!(windows)
}
