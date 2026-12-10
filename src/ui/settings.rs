use crate::audio::AudioManager;
use crate::config::{
    get_data_dir, load_config, resolve_ringtone_path, save_config, AppConfig, DONATE_URL,
};
use crate::platform;
use crate::ui::{apply_dark_theme, install_cyrillic_fonts};
use eframe::egui;
use std::path::PathBuf;

pub fn run_settings_window() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Bitrix24 Ringtone Replacer — Настройки")
            .with_inner_size([540.0, 445.0])
            .with_resizable(false),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "Bitrix24 Ringtone Replacer — Настройки",
        options,
        Box::new(|cc| {
            install_cyrillic_fonts(&cc.egui_ctx);
            apply_dark_theme(&cc.egui_ctx);
            Ok(Box::new(SettingsApp::new()))
        }),
    );
}

struct SettingsApp {
    cfg: AppConfig,
    volume_pct: u32,
    autostart: bool,
    audio: AudioManager,
    status_note: String,
}

impl SettingsApp {
    fn new() -> Self {
        let cfg = load_config();
        let volume_pct = (cfg.volume * 100.0).round() as u32;
        let autostart = platform::get_autostart_enabled();
        Self {
            cfg,
            volume_pct,
            autostart,
            audio: AudioManager::new(),
            status_note: String::new(),
        }
    }

    fn pick_audio_file(&self, current: &str) -> Option<String> {
        let cur_path = PathBuf::from(current.trim());
        let start_dir = cur_path
            .parent()
            .filter(|p| p.exists())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(get_data_dir);

        rfd::FileDialog::new()
            .set_title("Выберите мелодию (.mp3 / .wav / .ogg / .flac)")
            .set_directory(start_dir)
            .add_filter("Аудиофайлы", &["mp3", "wav", "ogg", "flac"])
            .pick_file()
            .map(|p| p.to_string_lossy().to_string())
    }
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).inner_margin(16.0))
            .show(ctx, |ui| {
                ui.heading("Настройки Bitrix24 Ringtone Replacer");
                ui.add_space(10.0);

                // Volume + 3s test
                ui.horizontal(|ui| {
                    ui.label("Громкость рингтона:");
                    if ui
                        .add(egui::Slider::new(&mut self.volume_pct, 0..=100).suffix("%"))
                        .changed()
                    {
                        self.audio.set_live_volume(self.volume_pct as f32 / 100.0);
                    }
                    if ui.button("▶ Тест (3 сек)").clicked() {
                        let p = resolve_ringtone_path(&self.cfg);
                        if p.exists() {
                            self.audio
                                .play_test(p, self.volume_pct as f32 / 100.0, 3.0);
                            self.status_note = "Воспроизводится тест (3 сек)...".to_string();
                        } else {
                            self.status_note = format!("Файл не найден: {}", p.display());
                        }
                    }
                });

                ui.add_space(8.0);
                // Incoming melody
                ui.label("Мелодия (входящие):");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cfg.ringtone_path)
                            .desired_width(400.0),
                    );
                    if ui.button("Обзор...").clicked() {
                        if let Some(p) = self.pick_audio_file(&self.cfg.ringtone_path) {
                            self.cfg.ringtone_path = p;
                        }
                    }
                });

                ui.add_space(6.0);
                // Outgoing melody
                ui.label("Мелодия (исходящие, опционально):");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cfg.outgoing_ringtone_path)
                            .desired_width(340.0),
                    );
                    if ui.button("Обзор...").clicked() {
                        if let Some(p) = self.pick_audio_file(&self.cfg.outgoing_ringtone_path) {
                            self.cfg.outgoing_ringtone_path = p;
                        }
                    }
                    if ui.button("Сброс").clicked() {
                        self.cfg.outgoing_ringtone_path.clear();
                    }
                });
                ui.label(
                    egui::RichText::new(
                        "Если поле исходящих пустое — используется основная мелодия.",
                    )
                    .small()
                    .color(egui::Color32::from_rgb(148, 163, 184)),
                );

                ui.add_space(8.0);
                // Fade-in & max duration
                ui.horizontal(|ui| {
                    ui.label("Плавное нарастание:");
                    egui::ComboBox::from_id_salt("fade_in_combo")
                        .selected_text(format!("{} мс", self.cfg.fade_in_ms))
                        .show_ui(ui, |ui| {
                            for ms in [0u32, 300, 500, 1000, 2000] {
                                ui.selectable_value(&mut self.cfg.fade_in_ms, ms, format!("{ms} мс"));
                            }
                        });
                    ui.add_space(16.0);
                    ui.label("Макс. длительность:");
                    ui.add(
                        egui::DragValue::new(&mut self.cfg.max_ring_duration_sec)
                            .range(10..=120)
                            .suffix(" сек"),
                    );
                });

                ui.add_space(10.0);
                ui.checkbox(
                    &mut self.cfg.enable_incoming,
                    "Заменять входящие звонки (от коллег)",
                );
                ui.checkbox(
                    &mut self.cfg.enable_outgoing,
                    "Заменять исходящие звонки (коллегам)",
                );
                ui.checkbox(&mut self.autostart, platform::autostart_label());
                ui.checkbox(&mut self.cfg.debug_mode, "Режим отладки (подробный лог)");

                if !platform::supports_per_app_mute() {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "macOS: отключите стандартный звук вызова в настройках Bitrix24 Desktop, чтобы не накладывался на рингтон.",
                        )
                        .small()
                        .color(egui::Color32::from_rgb(251, 191, 36)),
                    );
                }

                if !self.status_note.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(&self.status_note)
                            .small()
                            .color(egui::Color32::from_rgb(56, 189, 248)),
                    );
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.horizontal(|ui| {
                        if !DONATE_URL.is_empty() && ui.button("☕ На кофе").clicked() {
                            let _ = open::that(DONATE_URL);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Отмена").clicked() {
                                self.audio.shutdown();
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            let save_btn = egui::Button::new(
                                egui::RichText::new("Сохранить").strong(),
                            )
                            .fill(egui::Color32::from_rgb(2, 132, 199));
                            if ui.add(save_btn).clicked() {
                                self.cfg.volume = (self.volume_pct as f32 / 100.0).clamp(0.0, 1.0);
                                if self.autostart != platform::get_autostart_enabled() {
                                    if platform::set_autostart_enabled(self.autostart) {
                                        self.cfg.autostart = self.autostart;
                                    }
                                } else {
                                    self.cfg.autostart = self.autostart;
                                }
                                save_config(&self.cfg);
                                self.audio.shutdown();
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    });
                });
            });
    }
}
