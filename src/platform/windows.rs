use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, RECT, RPC_E_CHANGED_MODE,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

const MUTEX_NAME: &str = "Global\\Bitrix24RingtoneReplacer_Rust_Mutex";
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "Bitrix24RingtoneReplacer";

pub struct SingleInstanceGuard {
    handle: Option<HANDLE>,
}

impl SingleInstanceGuard {
    pub fn acquire() -> (Self, bool) {
        unsafe {
            let name = HSTRING::from(MUTEX_NAME);
            match CreateMutexW(None, false, &name) {
                Ok(handle) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        let _ = CloseHandle(handle);
                        (Self { handle: None }, false)
                    } else {
                        (Self { handle: Some(handle) }, true)
                    }
                }
                Err(_) => (Self { handle: None }, true),
            }
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

pub fn get_autostart_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = HSTRING::from(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let val_name = HSTRING::from(RUN_VALUE_NAME);
        let exists = RegQueryValueExW(hkey, &val_name, None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_autostart_enabled(enabled: bool) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = HSTRING::from(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, 0, KEY_WRITE, &mut hkey).is_err() {
            return false;
        }
        let val_name = HSTRING::from(RUN_VALUE_NAME);
        let ok = if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\"", exe.display());
                let mut wide: Vec<u16> = cmd.encode_utf16().collect();
                wide.push(0);
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, &val_name, 0, REG_SZ, Some(bytes)).is_ok()
            } else {
                false
            }
        } else {
            let _ = RegDeleteValueW(hkey, &val_name);
            true
        };
        let _ = RegCloseKey(hkey);
        ok
    }
}

pub fn find_bitrix_log_path(custom: &str) -> Option<PathBuf> {
    let trimmed = custom.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.exists() {
            return Some(p);
        }
    }

    let appdata = std::env::var_os("APPDATA")?;
    let base = Path::new(&appdata).join("Bitrix").join("Desktop");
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

fn collect_bitrix_pids() -> HashSet<u32> {
    let my_pid = std::process::id();
    let mut entries: Vec<(u32, u32, String)> = Vec::new();

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return HashSet::new();
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                entries.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }

    let mut pids = HashSet::new();
    for (pid, _, name) in &entries {
        if *pid != my_pid && name == "bitrix24.exe" {
            pids.insert(*pid);
        }
    }
    for (pid, ppid, _) in &entries {
        if *pid != my_pid && pids.contains(ppid) {
            pids.insert(*pid);
        }
    }
    pids
}

fn get_bitrix_pids(force_refresh: bool) -> HashSet<u32> {
    static CACHE: OnceLock<Mutex<Option<(Instant, HashSet<u32>)>>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| Mutex::new(None));
    if !force_refresh {
        if let Ok(guard) = mutex.lock() {
            if let Some((ts, ref pids)) = *guard {
                if ts.elapsed() < Duration::from_secs(3) {
                    return pids.clone();
                }
            }
        }
    }
    let fresh = collect_bitrix_pids();
    if let Ok(mut guard) = mutex.lock() {
        *guard = Some((Instant::now(), fresh.clone()));
    }
    fresh
}

pub fn get_logical_work_area() -> (f32, f32, f32, f32) {
    unsafe {
        let mut rect = RECT::default();
        let dpi = GetDpiForSystem().max(96) as f32;
        let scale = dpi / 96.0;
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            return (
                rect.left as f32 / scale,
                rect.top as f32 / scale,
                rect.right as f32 / scale,
                rect.bottom as f32 / scale,
            );
        }
    }
    (0.0, 0.0, 1536.0, 816.0)
}

pub fn count_bitrix_processes() -> usize {
    get_bitrix_pids(true).len()
}

fn mute_sessions_for_pids(target_pids: &HashSet<u32>, muted: bool) -> usize {
    if target_pids.is_empty() {
        return 0;
    }

    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr.is_ok();
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            log::debug!("CoInitializeEx failed: {hr:?}");
            return 0;
        }

        let mut affected = 0usize;
        if let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    if let Ok(session_enum) = mgr.GetSessionEnumerator() {
                        if let Ok(count) = session_enum.GetCount() {
                            for i in 0..count {
                                let Ok(ctrl) = session_enum.GetSession(i) else {
                                    continue;
                                };
                                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                                    continue;
                                };
                                let Ok(pid) = ctrl2.GetProcessId() else {
                                    continue;
                                };
                                if pid == 0 || !target_pids.contains(&pid) {
                                    continue;
                                }
                                if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                                    if vol.SetMute(muted, std::ptr::null()).is_ok() {
                                        affected += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if should_uninit {
            CoUninitialize();
        }
        affected
    }
}

pub fn set_bitrix_muted(muted: bool) -> usize {
    let pids = get_bitrix_pids(false);
    let affected = mute_sessions_for_pids(&pids, muted);
    if affected == 0 {
        let fresh = get_bitrix_pids(true);
        if fresh != pids {
            return mute_sessions_for_pids(&fresh, muted);
        }
    }
    affected
}
