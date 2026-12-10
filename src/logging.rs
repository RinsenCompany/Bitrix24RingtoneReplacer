use chrono::Local;
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const BACKUP_COUNT: usize = 3;

static DEBUG_ENABLED: AtomicBool = AtomicBool::new(false);
static CONSOLE_ENABLED: AtomicBool = AtomicBool::new(false);

struct AppLogger {
    file: Mutex<Option<(PathBuf, File)>>,
}

impl AppLogger {
    fn open_file(path: &Path) -> Option<File> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        OpenOptions::new().create(true).append(true).open(path).ok()
    }

    fn rotate_if_needed(path: &Path, guard: &mut Option<(PathBuf, File)>) {
        let len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if len < MAX_LOG_BYTES {
            return;
        }
        *guard = None;
        for idx in (1..=BACKUP_COUNT).rev() {
            let src = if idx == 1 {
                path.to_path_buf()
            } else {
                PathBuf::from(format!("{}.{}", path.display(), idx - 1))
            };
            let dst = PathBuf::from(format!("{}.{}", path.display(), idx));
            if src.exists() {
                let _ = fs::rename(&src, &dst);
            }
        }
        if let Some(f) = Self::open_file(path) {
            *guard = Some((path.to_path_buf(), f));
        }
    }
}

impl Log for AppLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        if metadata.level() <= Level::Info {
            return true;
        }
        DEBUG_ENABLED.load(Ordering::Relaxed)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let target = record.target();
        // Silence noisy GUI/GPU dependencies unless debug is on
        if !DEBUG_ENABLED.load(Ordering::Relaxed)
            && (target.starts_with("eframe")
                || target.starts_with("egui")
                || target.starts_with("winit")
                || target.starts_with("calloop")
                || target.starts_with("tao"))
            && record.level() > Level::Warn
        {
            return;
        }

        let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
        let line = format!("{ts} [{}] {target}: {}\n", record.level(), record.args());

        if CONSOLE_ENABLED.load(Ordering::Relaxed) {
            eprint!("{line}");
        }

        if let Ok(mut guard) = self.file.lock() {
            if let Some((path, _)) = guard.as_ref() {
                let path = path.clone();
                Self::rotate_if_needed(&path, &mut guard);
            }
            if let Some((_, ref mut file)) = *guard {
                let _ = file.write_all(line.as_bytes());
                let _ = file.flush();
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock() {
            if let Some((_, ref mut file)) = *guard {
                let _ = file.flush();
            }
        }
    }
}

static LOGGER: AppLogger = AppLogger {
    file: Mutex::new(None),
};

pub fn init_logging(log_path: &Path, debug: bool, to_console: bool) {
    DEBUG_ENABLED.store(debug, Ordering::Relaxed);
    CONSOLE_ENABLED.store(to_console, Ordering::Relaxed);

    if let Ok(mut guard) = LOGGER.file.lock() {
        *guard = AppLogger::open_file(log_path).map(|f| (log_path.to_path_buf(), f));
    }

    let _ = log::set_logger(&LOGGER);
    log::set_max_level(if debug {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    });
}

pub fn set_debug_enabled(debug: bool) {
    DEBUG_ENABLED.store(debug, Ordering::Relaxed);
    log::set_max_level(if debug {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    });
}

/// Mask user logins and corporate Bitrix24 portal domains in logged lines.
pub fn sanitize_log_line(line: &str) -> String {
    let mut out = line.to_string();

    // Mask all login=<value> occurrences
    let mut search_from = 0usize;
    while let Some(rel) = out[search_from..].find("login=") {
        let start = search_from + rel + "login=".len();
        let end = out[start..]
            .find(['&', ' ', ']', '\r', '\n'])
            .map(|i| start + i)
            .unwrap_or(out.len());
        if &out[start..end] != "***" {
            out.replace_range(start..end, "***");
            search_from = start + 3;
        } else {
            search_from = end;
        }
    }

    // Mask all *.bitrix24.<tld> portal hostnames
    let mut domain_from = 0usize;
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(rel) = lower[domain_from..].find(".bitrix24.") else {
            break;
        };
        let b_idx = domain_from + rel;
        let prefix_start = out[..b_idx]
            .rfind(['/', ' ', '"', '\'', '='])
            .map(|i| i + 1)
            .unwrap_or(0);
        let tld_end = out[b_idx + ".bitrix24.".len()..]
            .find(['/', ' ', '?', '&', '"', '\'', ']', '\r', '\n', ')'])
            .map(|i| b_idx + ".bitrix24.".len() + i)
            .unwrap_or(out.len());
        if prefix_start < b_idx && tld_end <= out.len() && &out[prefix_start..b_idx] != "[portal]" {
            out.replace_range(prefix_start..tld_end, "[portal].bitrix24");
            domain_from = prefix_start + "[portal].bitrix24".len();
        } else {
            domain_from = b_idx + ".bitrix24.".len();
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::sanitize_log_line;

    #[test]
    fn masks_login_and_portal_domain() {
        let raw = "Opening https://mycorp.bitrix24.ru/online/?login=ivan.petrov&tab=1 (https://crm-123.bitrix24.ru/app.js)";
        let masked = sanitize_log_line(raw);
        assert!(!masked.contains("mycorp"));
        assert!(!masked.contains("crm-123"));
        assert!(!masked.contains("ivan.petrov"));
        assert!(masked.contains("[portal].bitrix24"));
        assert!(masked.contains("login=***"));
    }
}
