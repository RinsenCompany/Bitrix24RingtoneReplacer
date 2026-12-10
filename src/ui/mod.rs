pub mod onboarding;
pub mod settings;

use eframe::egui;
use std::fs;
use std::process::Command;

pub fn spawn_ui_mode(mode: &str) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).arg(format!("--ui={mode}")).spawn();
    }
}

pub fn install_cyrillic_fonts(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
        ]
    } else {
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial.ttf",
        ]
    };

    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("sys_cyrillic".to_owned(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "sys_cyrillic".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("sys_cyrillic".to_owned());
            ctx.set_fonts(fonts);
            break;
        }
    }
}

pub fn apply_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(15, 23, 42);
    visuals.panel_fill = egui::Color32::from_rgb(15, 23, 42);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(30, 41, 59);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(51, 65, 85);
    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(2, 132, 199);
    visuals.selection.bg_fill = egui::Color32::from_rgb(2, 132, 199);
    ctx.set_visuals(visuals);
}
