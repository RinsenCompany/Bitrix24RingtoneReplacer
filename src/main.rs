#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod detector;
mod icons;
mod logging;
mod platform;
mod ui;

use crate::audio::{check_audio_output_ready, AudioManager};
use crate::config::{
    get_config_path, get_data_dir, get_log_path, load_config, resolve_outgoing_ringtone_path,
    resolve_ringtone_path, save_config, AppConfig, DONATE_URL,
};
use crate::detector::{CallDetector, CallDirection, DetectorEvent};
use crate::icons::{create_tray_icon, IconState};
use crate::logging::{init_logging, set_debug_enabled};
use crate::platform::SingleInstanceGuard;
use crate::ui::spawn_ui_mode;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tao::event::Event;
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{TrayIconBuilder, TrayIconEvent};

#[derive(Debug)]
enum UserEvent {
    Menu(MenuEvent),
    Tray(TrayIconEvent),
    HotKey(GlobalHotKeyEvent),
    Detector(DetectorEvent),
    ConfigReload(AppConfig),
}

fn run_diagnostics(cfg: &AppConfig) -> i32 {
    let ringtone = resolve_ringtone_path(cfg);
    let bitrix_log = platform::find_bitrix_log_path(&cfg.bitrix_log_path);
    let proc_count = platform::count_bitrix_processes();
    let audio_ok = check_audio_output_ready();

    log::info!("=== Bitrix24 Ringtone Replacer (Rust) Diagnostics ===");
    log::info!("Data dir: {}", get_data_dir().display());
    log::info!("Config path: {}", get_config_path().display());
    log::info!(
        "Ringtone path: {} (exists={})",
        ringtone.display(),
        ringtone.exists()
    );
    log::info!("Bitrix24 processes found: {proc_count}");
    log::info!("Audio output ready: {audio_ok}");
    log::info!(
        "Bitrix24 log path: {}",
        bitrix_log
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not found".to_string())
    );
    0
}

fn nearest_preset(vol: f32) -> u32 {
    let pct = (vol * 100.0).round() as i32;
    [20, 40, 60, 80, 100]
        .into_iter()
        .min_by_key(|p| (*p - pct).abs())
        .unwrap_or(80) as u32
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let check_mode = args.iter().any(|a| a == "--check");
    let debug_cli = args.iter().any(|a| a == "--debug");
    let ui_mode = args
        .iter()
        .find_map(|a| a.strip_prefix("--ui=").map(|s| s.to_string()));

    let cfg = load_config();
    let effective_debug = debug_cli || cfg.debug_mode || check_mode;
    init_logging(&get_log_path(), effective_debug, check_mode || debug_cli);

    if let Some(mode) = ui_mode {
        match mode.as_str() {
            "settings" => ui::settings::run_settings_window(),
            "onboarding" => ui::onboarding::run_onboarding_window(),
            other => log::warn!("Unknown UI mode: {other}"),
        }
        return;
    }

    if check_mode {
        std::process::exit(run_diagnostics(&cfg));
    }

    let (_guard, acquired) = SingleInstanceGuard::acquire();
    if !acquired {
        log::warn!("Another instance of Bitrix24RingtoneReplacer is already running.");
        return;
    }

    let mut event_loop_builder = EventLoopBuilder::<UserEvent>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop_builder.with_activation_policy(ActivationPolicy::Accessory);
    }
    let event_loop = event_loop_builder.build();
    let proxy = event_loop.create_proxy();

    // Forward tray, menu, and hotkey events into tao event loop
    let proxy_m = proxy.clone();
    MenuEvent::set_event_handler(Some(move |ev| {
        let _ = proxy_m.send_event(UserEvent::Menu(ev));
    }));
    let proxy_t = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |ev| {
        let _ = proxy_t.send_event(UserEvent::Tray(ev));
    }));
    let proxy_h = proxy.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |ev| {
        let _ = proxy_h.send_event(UserEvent::HotKey(ev));
    }));

    // Register global hotkey Ctrl+Alt+S (or Cmd+Alt+S on macOS)
    let hotkey_manager = GlobalHotKeyManager::new().ok();
    let reset_mods = if cfg!(target_os = "macos") {
        Modifiers::SUPER | Modifiers::ALT
    } else {
        Modifiers::CONTROL | Modifiers::ALT
    };
    let reset_hotkey = HotKey::new(Some(reset_mods), Code::KeyS);
    if let Some(ref mgr) = hotkey_manager {
        if let Err(err) = mgr.register(reset_hotkey) {
            log::warn!("Could not register global reset hotkey: {err}");
        }
    }

    // Build tray menu
    let menu = Menu::new();
    let status_lbl = if cfg.enabled {
        "Статус: Активен"
    } else {
        "Статус: Пауза"
    };
    let item_status = MenuItem::new(status_lbl, true, None);
    let hotkey_text = if cfg!(target_os = "macos") {
        "Сбросить звук (Cmd+Alt+S)"
    } else {
        "Сбросить звук (Ctrl+Alt+S)"
    };
    let item_reset = MenuItem::new(hotkey_text, true, None);
    let item_settings = MenuItem::new("Настройки...", true, None);

    let active_preset = nearest_preset(cfg.volume);
    let vol_20 = CheckMenuItem::new("20%", true, active_preset == 20, None);
    let vol_40 = CheckMenuItem::new("40%", true, active_preset == 40, None);
    let vol_60 = CheckMenuItem::new("60%", true, active_preset == 60, None);
    let vol_80 = CheckMenuItem::new("80%", true, active_preset == 80, None);
    let vol_100 = CheckMenuItem::new("100%", true, active_preset == 100, None);
    let vol_submenu = Submenu::with_items(
        "Громкость",
        true,
        &[&vol_20, &vol_40, &vol_60, &vol_80, &vol_100],
    )
    .expect("volume submenu");

    let item_pick = MenuItem::new("Выбрать мелодию (.mp3 / .wav)...", true, None);
    let item_test = MenuItem::new("Тест мелодии", true, None);
    let item_debug = CheckMenuItem::new("Режим отладки (Лог событий)", true, cfg.debug_mode, None);
    let item_autostart = CheckMenuItem::new(
        platform::autostart_label(),
        true,
        platform::get_autostart_enabled(),
        None,
    );
    let item_tutorial = MenuItem::new("Обучение...", true, None);
    let item_coffee = MenuItem::new("☕ На кофе", true, None);
    let item_exit = MenuItem::new("Выход", true, None);

    let _ = menu.append_items(&[
        &item_status,
        &item_reset,
        &PredefinedMenuItem::separator(),
        &item_settings,
        &vol_submenu,
        &item_pick,
        &item_test,
        &item_debug,
        &PredefinedMenuItem::separator(),
        &item_autostart,
        &PredefinedMenuItem::separator(),
        &item_tutorial,
        &item_coffee,
        &item_exit,
    ]);

    let initial_icon = create_tray_icon(if cfg.enabled {
        IconState::Active
    } else {
        IconState::Paused
    });

    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Bitrix24 Ringtone Replacer")
        .with_icon(initial_icon)
        .build()
        .expect("Failed to create tray icon");

    let shared_cfg = Arc::new(Mutex::new(cfg.clone()));
    let audio = AudioManager::new();
    audio.preload(resolve_ringtone_path(&cfg));

    let proxy_d = proxy.clone();
    let mut detector = CallDetector::start(Arc::clone(&shared_cfg), move |ev| {
        let _ = proxy_d.send_event(UserEvent::Detector(ev));
    });

    // Background config.json watcher so Settings / Onboarding child processes hot-reload live
    let cfg_path = get_config_path();
    let proxy_c = proxy.clone();
    std::thread::Builder::new()
        .name("ConfigWatcher".to_string())
        .spawn(move || {
            let mut last_mtime: Option<SystemTime> =
                fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();
            loop {
                std::thread::sleep(Duration::from_millis(800));
                if let Ok(meta) = fs::metadata(&cfg_path) {
                    if let Ok(mtime) = meta.modified() {
                        if last_mtime != Some(mtime) {
                            last_mtime = Some(mtime);
                            let reloaded = load_config();
                            let _ = proxy_c.send_event(UserEvent::ConfigReload(reloaded));
                        }
                    }
                }
            }
        })
        .ok();

    log::info!("Tray application started (Rust v2.0).");
    if !cfg.onboarding_completed {
        spawn_ui_mode("onboarding");
    }

    let mut current_cfg = cfg;

    event_loop.run(move |event, _, control_flow| {
        let update_tray_visuals = |c: &AppConfig, ringing: bool| {
            let (state, tip) = if ringing {
                (
                    IconState::Ringing,
                    "Bitrix24 Ringtone Replacer — Звонок!",
                )
            } else if c.enabled {
                (
                    IconState::Active,
                    "Bitrix24 Ringtone Replacer — Активен",
                )
            } else {
                (IconState::Paused, "Bitrix24 Ringtone Replacer — Пауза")
            };
            let _ = tray_icon.set_icon(Some(create_tray_icon(state)));
            let _ = tray_icon.set_tooltip(Some(tip));
            item_status.set_text(if c.enabled {
                "Статус: Активен"
            } else {
                "Статус: Пауза"
            });
            item_debug.set_checked(c.debug_mode);
            item_autostart.set_checked(platform::get_autostart_enabled());
            let p = nearest_preset(c.volume);
            vol_20.set_checked(p == 20);
            vol_40.set_checked(p == 40);
            vol_60.set_checked(p == 60);
            vol_80.set_checked(p == 80);
            vol_100.set_checked(p == 100);
        };
        *control_flow = ControlFlow::Wait;

        let Event::UserEvent(user_ev) = event else {
            return;
        };

        match user_ev {
            UserEvent::Detector(det_ev) => match det_ev {
                DetectorEvent::CallStarted { direction, source } => {
                    let ringtone = match direction {
                        CallDirection::Outgoing => resolve_outgoing_ringtone_path(&current_cfg),
                        CallDirection::Incoming => resolve_ringtone_path(&current_cfg),
                    };
                    log::info!(
                        "Call started ({source}), playing {}",
                        ringtone.display()
                    );
                    audio.start_call_override(
                        ringtone,
                        current_cfg.volume,
                        current_cfg.fade_in_ms,
                    );
                    update_tray_visuals(&current_cfg, true);
                }
                DetectorEvent::RingingTick => {
                    audio.ensure_bitrix_muted();
                }
                DetectorEvent::CallEnded { reason } => {
                    log::info!("Ending call override (reason={reason})");
                    audio.stop_call_override();
                    update_tray_visuals(&current_cfg, false);
                }
            },
            UserEvent::HotKey(hk_ev) => {
                if hk_ev.id == reset_hotkey.id()
                    && hk_ev.state == global_hotkey::HotKeyState::Pressed
                {
                    log::info!("Global reset hotkey pressed.");
                    detector.reset_call(current_cfg.cooldown_after_reset_sec);
                    audio.stop_call_override();
                    update_tray_visuals(&current_cfg, false);
                }
            }
            UserEvent::Tray(TrayIconEvent::DoubleClick { .. }) => {
                spawn_ui_mode("settings");
            }
            UserEvent::Tray(_) => {}
            UserEvent::ConfigReload(new_cfg) => {
                set_debug_enabled(new_cfg.debug_mode);
                audio.set_live_volume(new_cfg.volume);
                audio.preload(resolve_ringtone_path(&new_cfg));
                if !new_cfg.enabled {
                    detector.reset_call(2);
                    audio.stop_call_override();
                }
                detector.update_config(new_cfg.clone());
                current_cfg = new_cfg;
                update_tray_visuals(&current_cfg, detector.is_ringing());
            }
            UserEvent::Menu(menu_ev) => {
                let id = menu_ev.id;
                if id == item_status.id() {
                    current_cfg.enabled = !current_cfg.enabled;
                    save_config(&current_cfg);
                    detector.update_config(current_cfg.clone());
                    if !current_cfg.enabled {
                        detector.reset_call(2);
                        audio.stop_call_override();
                    }
                    update_tray_visuals(&current_cfg, detector.is_ringing());
                } else if id == item_reset.id() {
                    detector.reset_call(current_cfg.cooldown_after_reset_sec);
                    audio.stop_call_override();
                    update_tray_visuals(&current_cfg, false);
                } else if id == item_settings.id() {
                    spawn_ui_mode("settings");
                } else if id == item_pick.id() {
                    let proxy_pick = proxy.clone();
                    let cur_cfg_pick = current_cfg.clone();
                    std::thread::Builder::new()
                        .name("FilePickerThread".to_string())
                        .spawn(move || {
                            if let Some(selected) = rfd::FileDialog::new()
                                .set_title("Выберите мелодию звонка (.mp3 / .wav)")
                                .set_directory(get_data_dir())
                                .add_filter("Аудиофайлы", &["mp3", "wav", "ogg", "flac"])
                                .pick_file()
                            {
                                let mut updated = cur_cfg_pick;
                                updated.ringtone_path = selected.to_string_lossy().to_string();
                                save_config(&updated);
                                let _ = proxy_pick.send_event(UserEvent::ConfigReload(updated));
                            }
                        })
                        .ok();
                } else if id == item_test.id() {
                    let p = resolve_ringtone_path(&current_cfg);
                    audio.play_test(p, current_cfg.volume, 3.0);
                } else if id == item_debug.id() {
                    current_cfg.debug_mode = !current_cfg.debug_mode;
                    save_config(&current_cfg);
                    set_debug_enabled(current_cfg.debug_mode);
                    detector.update_config(current_cfg.clone());
                    update_tray_visuals(&current_cfg, detector.is_ringing());
                    if current_cfg.debug_mode {
                        let _ = open::that(get_log_path());
                    }
                } else if id == item_autostart.id() {
                    let target = !platform::get_autostart_enabled();
                    if platform::set_autostart_enabled(target) {
                        current_cfg.autostart = target;
                        save_config(&current_cfg);
                    }
                    update_tray_visuals(&current_cfg, detector.is_ringing());
                } else if id == item_tutorial.id() {
                    spawn_ui_mode("onboarding");
                } else if id == item_coffee.id() {
                    if !DONATE_URL.is_empty() {
                        let _ = open::that(DONATE_URL);
                    }
                } else if id == item_exit.id() {
                    log::info!("Shutting down Bitrix24 Ringtone Replacer...");
                    detector.stop();
                    audio.shutdown();
                    *control_flow = ControlFlow::Exit;
                } else {
                    let preset_opt = if id == vol_20.id() {
                        Some(0.20)
                    } else if id == vol_40.id() {
                        Some(0.40)
                    } else if id == vol_60.id() {
                        Some(0.60)
                    } else if id == vol_80.id() {
                        Some(0.80)
                    } else if id == vol_100.id() {
                        Some(1.00)
                    } else {
                        None
                    };
                    if let Some(v) = preset_opt {
                        current_cfg.volume = v;
                        save_config(&current_cfg);
                        audio.set_live_volume(v);
                        detector.update_config(current_cfg.clone());
                        update_tray_visuals(&current_cfg, detector.is_ringing());
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::nearest_preset;

    #[test]
    fn volume_presets_snap_accurately() {
        assert_eq!(nearest_preset(0.15), 20);
        assert_eq!(nearest_preset(0.39), 40);
        assert_eq!(nearest_preset(0.60), 60);
        assert_eq!(nearest_preset(0.78), 80);
        assert_eq!(nearest_preset(0.95), 100);
    }
}
