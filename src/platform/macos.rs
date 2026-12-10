use std::fs::{self, File, OpenOptions};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use sysinfo::System;

const PLIST_LABEL: &str = "com.bitrix24.ringtone-replacer";

pub struct SingleInstanceGuard {
    _file: Option<File>,
}

impl SingleInstanceGuard {
    pub fn acquire() -> (Self, bool) {
        let lock_path = std::env::temp_dir().join("bitrix24_ringtone_replacer.lock");
        if let Ok(file) = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&lock_path)
        {
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            if rc == 0 {
                return (Self { _file: Some(file) }, true);
            }
            return (Self { _file: None }, false);
        }
        (Self { _file: None }, true)
    }
}

fn plist_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        Path::new(&home)
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{PLIST_LABEL}.plist")),
    )
}

pub fn get_autostart_enabled() -> bool {
    plist_path().map(|p| p.exists()).unwrap_or(false)
}

pub fn set_autostart_enabled(enabled: bool) -> bool {
    let Some(path) = plist_path() else {
        return false;
    };
    if !enabled {
        return fs::remove_file(&path).is_ok() || !path.exists();
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{PLIST_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
        exe.display()
    );
    fs::write(&path, plist).is_ok()
}

pub fn find_bitrix_log_path(custom: &str) -> Option<PathBuf> {
    let trimmed = custom.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.exists() {
            return Some(p);
        }
    }

    let home = std::env::var_os("HOME")?;
    let base = Path::new(&home)
        .join("Library")
        .join("Application Support")
        .join("Bitrix")
        .join("Desktop");
    let primary = base.join("3.0").join("bitrix24.log");
    if primary.exists() {
        return Some(primary);
    }

    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    if let Ok(entries) = fs::read_dir(&base) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("bitrix24.log");
            if candidate.exists() {
                if let Ok(meta) = fs::metadata(&candidate) {
                    if let Ok(mtime) = meta.modified() {
                        if newest.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
                            newest = Some((mtime, candidate));
                        }
                    }
                }
            }
        }
    }
    newest.map(|(_, p)| p)
}

pub fn count_bitrix_processes() -> usize {
    let my_pid = std::process::id();
    let mut sys = System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes()
        .iter()
        .filter(|(pid, p)| {
            if pid.as_u32() == my_pid {
                return false;
            }
            let n = p.name().to_string_lossy().to_ascii_lowercase();
            (n.contains("bitrix24") || n.contains("битрикс24")) && !n.contains("ringtone")
        })
        .count()
}

pub fn get_logical_work_area() -> (f32, f32, f32, f32) {
    (0.0, 28.0, 1440.0, 900.0)
}

pub fn set_bitrix_muted(_muted: bool) -> usize {
    // macOS CoreAudio has no public per-application mute API without a virtual audio driver.
    0
}
