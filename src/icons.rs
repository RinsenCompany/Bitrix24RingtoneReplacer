use tray_icon::Icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconState {
    Active,
    Ringing,
    Paused,
}

pub fn create_tray_icon(state: IconState) -> Icon {
    let size: u32 = 32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];

    let (bg, fg): ([u8; 4], [u8; 4]) = match state {
        IconState::Ringing => ([234, 88, 12, 255], [255, 237, 213, 255]),
        IconState::Paused => ([100, 116, 139, 255], [226, 232, 240, 255]),
        IconState::Active => ([14, 165, 233, 255], [255, 255, 255, 255]),
    };

    let set_px = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x >= 0 && y >= 0 && x < size as i32 && y < size as i32 {
            let idx = ((y as u32 * size + x as u32) * 4) as usize;
            buf[idx..idx + 4].copy_from_slice(&c);
        }
    };

    // Draw circular badge
    let cx = 15.5f32;
    let cy = 15.5f32;
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx * dx + dy * dy <= 14.5 * 14.5 {
                set_px(&mut rgba, x, y, bg);
            }
        }
    }

    // Draw bell silhouette
    for y in 6..=25 {
        for x in 6..=25 {
            let dx = x as f32 - cx;
            let in_top_knob = (x - 15_i32).abs() <= 1 && (5..=7).contains(&y);
            let in_dome = y >= 8 && y <= 15 && dx.abs() <= (5.5 * ((y - 7) as f32 / 8.0).sqrt());
            let in_body = (15..=19).contains(&y) && dx.abs() <= 5.5;
            let in_flare = (20..=21).contains(&y) && dx.abs() <= 8.0;
            let in_clapper = (23..=25).contains(&y) && dx.abs() <= 2.2;
            if in_top_knob || in_dome || in_body || in_flare || in_clapper {
                set_px(&mut rgba, x, y, fg);
            }
        }
    }

    // Diagonal red pause slash
    if state == IconState::Paused {
        for i in 7..25 {
            for w in -1..=1 {
                set_px(&mut rgba, i, 31 - i + w, [239, 68, 68, 255]);
            }
        }
    }

    Icon::from_rgba(rgba, size, size).expect("valid RGBA icon")
}
