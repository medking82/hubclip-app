//! How large the window is on the screen it opens on; see "Size on screen" in
//! docs/DEVELOPING.md. All in logical pixels, after the desktop's scaling.
use adw::prelude::*;
use gtk::gdk;

/// GNOME's top bar. Wayland tells a program the screen, not what is left of it.
const BAR: f64 = 32.0;

/// Wayland does not say which screen the window will open on, so the size
/// suits the smallest.
pub fn window() -> (i32, i32) {
    let monitors = gdk::Display::default().map(|d| d.monitors());
    monitors
        .iter()
        .flat_map(|m| m.iter::<gdk::Monitor>())
        .filter_map(|m| Some(m.ok()?.geometry()))
        .map(|g| on(g.width().into(), g.height().into()))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
        .unwrap_or((720, 480))
}

fn on(width: f64, height: f64) -> (i32, i32) {
    let free = height - BAR;
    let high = (0.46 * free).clamp(400.0, 560.0).min(0.7 * free);
    let wide = (0.38 * width).clamp(640.0, 760.0).min(0.9 * width);
    (wide.round() as i32, high.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::on;

    #[test]
    fn leaves_most_of_any_screen_free() {
        assert_eq!(on(1280.0, 720.0), (640, 400));
        assert_eq!(on(1920.0, 1080.0), (730, 482));
        assert_eq!(on(2560.0, 1440.0), (760, 560));
        assert_eq!(on(3840.0, 2160.0), (760, 560));
        // Smaller than any it was drawn for.
        assert_eq!(on(640.0, 480.0), (576, 314));
    }
}
