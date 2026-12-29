use eframe::egui::{Color32, IconData};

pub fn app_icon(ink: Color32, accent: Color32) -> IconData {
    let mut rgba = Vec::new();
    for y in 0..64i32 {
        for x in 0..64i32 {
            let dx = ((x - 32).abs() - 18).max(0);
            let dy = ((y - 32).abs() - 18).max(0);
            let bar = [10, 24, 40, 20, 12]
                .iter()
                .enumerate()
                .any(|(i, h)| (x - 16 - i as i32 * 8).abs() <= 2 && (y - 32).abs() <= h / 2);
            let c = if dx * dx + dy * dy > 180 {
                Color32::TRANSPARENT
            } else if bar {
                ink
            } else {
                accent
            };
            rgba.extend(c.to_array());
        }
    }
    IconData {
        rgba,
        width: 64,
        height: 64,
    }
}
