use crate::audio::AudioManager;
use crate::config::{get_data_dir, load_config, resolve_ringtone_path, save_config, AppConfig};
use crate::platform;
use crate::ui::{apply_dark_theme, install_cyrillic_fonts, spawn_ui_mode};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, Vec2};
use std::path::Path;
use std::time::{Duration, Instant};

const CANVAS_W: f32 = 680.0;
const CANVAS_H: f32 = 440.0;

const BG_DARK: Color32 = Color32::from_rgb(15, 23, 42);
const ACCENT: Color32 = Color32::from_rgb(56, 189, 248);
const PRIMARY_BLUE: Color32 = Color32::from_rgb(2, 132, 199);
const TEXT_LIGHT: Color32 = Color32::from_rgb(248, 250, 252);
const TEXT_BODY: Color32 = Color32::from_rgb(203, 213, 225);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);

pub fn run_onboarding_window() {
    let (_wl, wt, wr, wb) = platform::get_logical_work_area();
    let pos_x = (wr - CANVAS_W - 14.0).max(8.0);
    let pos_y = if cfg!(target_os = "macos") {
        (wt + 8.0).max(8.0)
    } else {
        (wb - CANVAS_H - 4.0).max(8.0)
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Bitrix24 Ringtone Replacer — Обучение")
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_inner_size([CANVAS_W, CANVAS_H])
            .with_position([pos_x, pos_y]),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "Bitrix24 Ringtone Replacer — Обучение",
        options,
        Box::new(|cc| {
            install_cyrillic_fonts(&cc.egui_ctx);
            apply_dark_theme(&cc.egui_ctx);
            Ok(Box::new(OnboardingApp::new()))
        }),
    );
}

struct OnboardingApp {
    step: usize,
    cfg: AppConfig,
    audio: AudioManager,
    melody_name: String,
    testing_until: Option<Instant>,
}

impl OnboardingApp {
    fn new() -> Self {
        let cfg = load_config();
        let path = resolve_ringtone_path(&cfg);
        let melody_name = if path.exists() {
            path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        } else {
            String::new()
        };
        Self {
            step: 0,
            cfg,
            audio: AudioManager::new(),
            melody_name,
            testing_until: None,
        }
    }

    fn finish(&mut self, ctx: &egui::Context) {
        if !self.cfg.onboarding_completed {
            self.cfg.onboarding_completed = true;
            save_config(&self.cfg);
        }
        self.audio.shutdown();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn pick_melody(&mut self) {
        let start_dir = resolve_ringtone_path(&self.cfg)
            .parent()
            .filter(|p| p.exists())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(get_data_dir);
        if let Some(selected) = rfd::FileDialog::new()
            .set_title("Выберите мелодию звонка (.mp3 / .wav)")
            .set_directory(start_dir)
            .add_filter("Аудиофайлы", &["mp3", "wav", "ogg", "flac"])
            .pick_file()
        {
            self.cfg.ringtone_path = selected.to_string_lossy().to_string();
            save_config(&self.cfg);
            self.melody_name = Path::new(&self.cfg.ringtone_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
        }
    }

    fn test_melody(&mut self) {
        let p = resolve_ringtone_path(&self.cfg);
        if p.exists() {
            self.audio.play_test(p, self.cfg.volume, 3.0);
            self.testing_until = Some(Instant::now() + Duration::from_secs(3));
        }
    }

    fn draw_mini_tray_strip(ui: &egui::Ui, bell_center: Pos2) {
        let painter = ui.painter();
        let strip_rect = Rect::from_min_size(
            Pos2::new(bell_center.x - 70.0, bell_center.y - 19.0),
            Vec2::new(154.0, 38.0),
        );
        painter.rect_filled(strip_rect, CornerRadius::same(8), Color32::from_rgb(17, 24, 39));
        painter.rect_stroke(
            strip_rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, Color32::from_rgb(51, 65, 85)),
            egui::StrokeKind::Inside,
        );

        // Chevron ^
        painter.text(
            Pos2::new(strip_rect.left() + 18.0, bell_center.y),
            Align2::CENTER_CENTER,
            "^",
            FontId::proportional(14.0),
            TEXT_MUTED,
        );

        // Highlight glow ring + blue bell badge
        painter.circle_stroke(bell_center, 15.0, Stroke::new(2.0_f32, ACCENT));
        painter.circle_filled(bell_center, 11.0, Color32::from_rgb(14, 165, 233));

        // White bell silhouette
        painter.circle_filled(Pos2::new(bell_center.x, bell_center.y - 2.0), 4.2, Color32::WHITE);
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(bell_center.x, bell_center.y + 1.5), Vec2::new(8.5, 4.0)),
            CornerRadius::same(1),
            Color32::WHITE,
        );
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(bell_center.x, bell_center.y + 4.0), Vec2::new(11.5, 2.0)),
            CornerRadius::same(1),
            Color32::WHITE,
        );
        painter.circle_filled(Pos2::new(bell_center.x, bell_center.y + 6.2), 1.6, Color32::WHITE);

        // Clock
        painter.text(
            Pos2::new(strip_rect.right() - 12.0, bell_center.y),
            Align2::RIGHT_CENTER,
            "12:00",
            FontId::proportional(12.0),
            TEXT_BODY,
        );
    }

    fn draw_callout(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, card_rect: Rect) {
        let painter = ui.painter();
        // Shadow + dark card
        painter.rect_filled(
            card_rect.translate(Vec2::new(2.0, 3.0)),
            CornerRadius::same(12),
            Color32::from_rgba_unmultiplied(2, 6, 23, 180),
        );
        painter.rect_filled(card_rect, CornerRadius::same(12), BG_DARK);
        painter.rect_stroke(
            card_rect,
            CornerRadius::same(12),
            Stroke::new(2.0_f32, ACCENT),
            egui::StrokeKind::Inside,
        );

        let inner = card_rect.shrink2(Vec2::new(16.0, 14.0));
        #[allow(deprecated)]
        ui.allocate_ui_at_rect(inner, |ui| {
            // Header: dots + 1/5 + Пропустить + ×
            ui.horizontal(|ui| {
                for i in 0..5 {
                    let color = if i == self.step {
                        ACCENT
                    } else {
                        Color32::from_rgb(51, 65, 85)
                    };
                    let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(
                        r.center(),
                        if i == self.step { 4.2 } else { 3.0 },
                        color,
                    );
                }
                ui.label(
                    egui::RichText::new(format!("{}/5", self.step + 1))
                        .small()
                        .strong()
                        .color(TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("✕").color(TEXT_MUTED))
                                .frame(false),
                        )
                        .clicked()
                    {
                        self.finish(ctx);
                    }
                    if self.step < 4 && ui.link(egui::RichText::new("Пропустить").small()).clicked()
                    {
                        self.finish(ctx);
                    }
                });
            });

            ui.add_space(6.0);

            let (title, body) = match self.step {
                0 => (
                    "Иконка в трее возле часов",
                    if cfg!(target_os = "macos") {
                        "Ищите синий колокольчик в строке меню macOS (справа вверху).\nНажмите на него, чтобы открыть управление."
                    } else {
                        "Ищите синий колокольчик справа на панели задач (или под ^).\nПКМ — меню, 2×ЛКМ — настройки."
                    },
                ),
                1 => (
                    "Выберите свою мелодию",
                    "Укажите любой .mp3 или .wav файл вместо стандартного звонка Битрикс24.",
                ),
                2 => (
                    "Громкость и проверка звука",
                    "Настройте громкость прямо из меню и проверьте звучание за 3 секунды.",
                ),
                3 => (
                    "Гибкие настройки",
                    "Отдельная мелодия на исходящие, плавное нарастание (Fade-in) и автозапуск.",
                ),
                _ => (
                    "Быстрый сброс из любого окна",
                    "Приложение работает в фоне для входящих и исходящих. Если мелодия заиграла не вовремя:",
                ),
            };

            ui.label(egui::RichText::new(title).size(15.0).strong().color(TEXT_LIGHT));
            ui.add_space(3.0);
            ui.label(egui::RichText::new(body).size(12.5).color(TEXT_BODY));
            ui.add_space(8.0);

            match self.step {
                1 => {
                    ui.horizontal(|ui| {
                        if self.melody_name.is_empty() {
                            ui.colored_label(Color32::from_rgb(251, 191, 36), "Файл ещё не выбран");
                        } else {
                            let short = if self.melody_name.chars().count() > 24 {
                                let s: String = self.melody_name.chars().take(21).collect();
                                format!("✓ {s}...")
                            } else {
                                format!("✓ {}", self.melody_name)
                            };
                            ui.colored_label(Color32::from_rgb(52, 211, 153), short);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Выбрать...").clicked() {
                                self.pick_melody();
                            }
                        });
                    });
                }
                2 => {
                    ui.horizontal(|ui| {
                        let pct = (self.cfg.volume * 100.0).round() as u32;
                        ui.label(
                            egui::RichText::new(format!("Громкость: {pct}%"))
                                .strong()
                                .color(TEXT_LIGHT),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let lbl = if self.testing_until.is_some() {
                                "♪ Играет..."
                            } else {
                                "▶ Тест (3 сек)"
                            };
                            if ui.button(lbl).clicked() {
                                self.test_melody();
                            }
                        });
                    });
                }
                3 => {
                    if ui.button("⚙ Открыть окно настроек...").clicked() {
                        spawn_ui_mode("settings");
                    }
                }
                4 => {
                    let combo = if cfg!(target_os = "macos") {
                        "[Cmd] + [Alt] + [S]  — сброс звука"
                    } else {
                        "[Ctrl] + [Alt] + [S]  — сброс звука"
                    };
                    ui.label(egui::RichText::new(combo).strong().color(ACCENT));
                }
                _ => {}
            }

            // Bottom navigation
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(self.step > 0, |ui| {
                        if ui.button("‹ Назад").clicked() {
                            self.step -= 1;
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let next_txt = if self.step == 4 { "Готово ✓" } else { "Далее →" };
                        let next_btn = egui::Button::new(
                            egui::RichText::new(next_txt).strong().color(Color32::WHITE),
                        )
                        .fill(PRIMARY_BLUE);
                        if ui.add(next_btn).clicked() {
                            if self.step < 4 {
                                self.step += 1;
                            } else {
                                self.finish(ctx);
                            }
                        }
                    });
                });
            });
        });
    }
}

impl eframe::App for OnboardingApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.finish(ctx);
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::Enter)) {
            if self.step < 4 {
                self.step += 1;
            } else {
                self.finish(ctx);
                return;
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) && self.step > 0 {
            self.step -= 1;
        }

        if let Some(until) = self.testing_until {
            if Instant::now() >= until {
                self.testing_until = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                if self.step == 0 {
                    let bell_center = Pos2::new(CANVAS_W - 88.0, CANVAS_H - 24.0);
                    Self::draw_mini_tray_strip(ui, bell_center);

                    let card_w = 365.0;
                    let card_h = 182.0;
                    let card_rect = Rect::from_min_size(
                        Pos2::new(CANVAS_W - card_w - 12.0, bell_center.y - 38.0 - card_h),
                        Vec2::new(card_w, card_h),
                    );
                    self.draw_callout(ui, ctx, card_rect);

                    // Downward triangle arrow pointing to the blue bell icon
                    let base_y = card_rect.bottom() - 1.0;
                    let tip_y = bell_center.y - 18.0;
                    let pts = vec![
                        Pos2::new(bell_center.x - 10.0, base_y),
                        Pos2::new(bell_center.x + 10.0, base_y),
                        Pos2::new(bell_center.x, tip_y),
                    ];
                    ui.painter().add(egui::Shape::convex_polygon(pts, BG_DARK, Stroke::NONE));
                    ui.painter().line_segment(
                        [Pos2::new(bell_center.x - 10.0, base_y + 1.0), Pos2::new(bell_center.x, tip_y)],
                        Stroke::new(2.0_f32, ACCENT),
                    );
                    ui.painter().line_segment(
                        [Pos2::new(bell_center.x + 10.0, base_y + 1.0), Pos2::new(bell_center.x, tip_y)],
                        Stroke::new(2.0_f32, ACCENT),
                    );
                    return;
                }

                // Steps 2-5: Windows-style white tray menu preview on the right
                let menu_entries: [(&str, &str, bool); 11] = [
                    ("status", "Статус: Активен", false),
                    ("reset", "Сбросить звук (Ctrl+Alt+S)", false),
                    ("settings", "Настройки...", true),
                    ("volume", "Громкость                     ›", false),
                    ("melody", "Выбрать мелодию (.mp3 / .wav)...", false),
                    ("test", "Тест мелодии", false),
                    ("debug", "Режим отладки (Лог событий)", false),
                    ("autostart", platform::autostart_label(), false),
                    ("tutorial", "Обучение...", false),
                    ("coffee", "☕ На кофе", false),
                    ("exit", "Выход", false),
                ];

                let target_keys: &[&str] = match self.step {
                    1 => &["melody"],
                    2 => &["volume", "test"],
                    3 => &["settings"],
                    _ => &["reset"],
                };

                let menu_w = 276.0;
                let row_h = 26.0;
                let pad_y = 8.0;
                let menu_h = pad_y * 2.0 + row_h * menu_entries.len() as f32;
                let menu_rect = Rect::from_min_size(
                    Pos2::new(CANVAS_W - menu_w - 10.0, CANVAS_H - menu_h - 10.0),
                    Vec2::new(menu_w, menu_h),
                );

                ui.painter().rect_filled(
                    menu_rect.translate(Vec2::new(2.0, 3.0)),
                    CornerRadius::same(10),
                    Color32::from_rgba_unmultiplied(2, 6, 23, 180),
                );
                ui.painter().rect_filled(menu_rect, CornerRadius::same(10), Color32::WHITE);
                ui.painter().rect_stroke(
                    menu_rect,
                    CornerRadius::same(10),
                    Stroke::new(1.0_f32, Color32::from_rgb(203, 213, 225)),
                    egui::StrokeKind::Inside,
                );

                let mut target_ys = Vec::new();
                let mut click_action: Option<&str> = None;

                for (idx, (key, label, is_bold)) in menu_entries.iter().enumerate() {
                    let y = menu_rect.top() + pad_y + idx as f32 * row_h;
                    let row_rect = Rect::from_min_size(
                        Pos2::new(menu_rect.left() + 4.0, y + 1.0),
                        Vec2::new(menu_w - 8.0, row_h - 2.0),
                    );
                    let is_target = target_keys.contains(key);
                    if is_target {
                        target_ys.push(row_rect.center().y);
                        let resp = ui.interact(row_rect, ui.id().with(key), egui::Sense::click());
                        let fill = if resp.hovered() {
                            Color32::from_rgb(186, 230, 253)
                        } else {
                            Color32::from_rgb(224, 242, 254)
                        };
                        ui.painter().rect_filled(row_rect, CornerRadius::same(4), fill);
                        ui.painter().rect_stroke(
                            row_rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0_f32, ACCENT),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().rect_filled(
                            Rect::from_min_size(row_rect.min, Vec2::new(4.0, row_rect.height())),
                            CornerRadius::same(2),
                            PRIMARY_BLUE,
                        );
                        if resp.clicked() {
                            click_action = Some(*key);
                        }
                    }

                    let text_color = if is_target {
                        Color32::from_rgb(3, 105, 161)
                    } else {
                        BG_DARK
                    };
                    let font = if is_target || *is_bold {
                        FontId::proportional(12.5)
                    } else {
                        FontId::proportional(12.0)
                    };
                    ui.painter().text(
                        Pos2::new(menu_rect.left() + 16.0, row_rect.center().y),
                        Align2::LEFT_CENTER,
                        *label,
                        font,
                        text_color,
                    );
                }

                if let Some(act) = click_action {
                    match act {
                        "melody" => self.pick_melody(),
                        "test" => self.test_melody(),
                        "settings" => spawn_ui_mode("settings"),
                        _ => {}
                    }
                }

                let anchor_y = if target_ys.is_empty() {
                    menu_rect.center().y
                } else {
                    target_ys.iter().sum::<f32>() / target_ys.len() as f32
                };

                let card_w = 358.0;
                let card_h = 200.0;
                let card_y = (anchor_y - card_h / 2.0).clamp(10.0, CANVAS_H - card_h - 10.0);
                let card_rect = Rect::from_min_size(Pos2::new(10.0, card_y), Vec2::new(card_w, card_h));
                self.draw_callout(ui, ctx, card_rect);

                // Rightward triangle arrow pointing to the highlighted menu row
                let arrow_x_base = card_rect.right() - 1.0;
                let arrow_tip_x = menu_rect.left() - 4.0;
                let arrow_y = anchor_y.clamp(card_rect.top() + 26.0, card_rect.bottom() - 26.0);
                let pts = vec![
                    Pos2::new(arrow_x_base, arrow_y - 10.0),
                    Pos2::new(arrow_tip_x, arrow_y),
                    Pos2::new(arrow_x_base, arrow_y + 10.0),
                ];
                ui.painter().add(egui::Shape::convex_polygon(pts, BG_DARK, Stroke::NONE));
                ui.painter().line_segment(
                    [Pos2::new(arrow_x_base + 1.0, arrow_y - 10.0), Pos2::new(arrow_tip_x, arrow_y)],
                    Stroke::new(2.0_f32, ACCENT),
                );
                ui.painter().line_segment(
                    [Pos2::new(arrow_x_base + 1.0, arrow_y + 10.0), Pos2::new(arrow_tip_x, arrow_y)],
                    Stroke::new(2.0_f32, ACCENT),
                );
            });
    }
}
