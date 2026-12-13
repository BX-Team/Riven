use gpui::{App, Context, Entity, Window};
use gpui_base::ValueMapping;
use gpui_base::slider::SliderState;
use rust_i18n::t;

pub const FLOOR: u32 = 1024;
pub const STEP: u32 = 512;

/// The top of the bar: the installed memory in whole gigabytes, or more if `mb` is already higher.
fn cap(mb: u32) -> u32 {
    riven_launch::java::total_memory_mb()
        .map(|t| t / 1024 * 1024)
        .unwrap_or(32 * 1024)
        .max(mb)
        .max(FLOOR * 4)
}

/// A memory bar at `mb`, from [`FLOOR`] to [`cap`] on a log scale, so 1, 2, 4 and 8 GB are as easy to hit as 8, 16 and 32.
pub fn state(mb: u32) -> SliderState {
    SliderState::new()
        .min(FLOOR as f32)
        .max(cap(mb) as f32)
        .step(STEP as f32)
        .mapping(ValueMapping::Logarithmic)
        .default_value(mb as f32)
}

/// Moves the bar to `mb` set elsewhere, stretching or shrinking its top to fit.
pub fn show(state: &mut SliderState, mb: u32, window: &mut Window, cx: &mut Context<SliderState>) {
    state.set_max(cap(mb) as f32, window, cx);
    state.set_value(mb as f32, window, cx);
}

/// The bar's top in MB.
pub fn top(state: &Entity<SliderState>, cx: &App) -> u32 {
    state.read(cx).max_value() as u32
}

/// Where `mb` sits on a bar whose top is `top`, from 0 to 1.
pub fn position(mb: f32, top: u32) -> f32 {
    let top = top.max(FLOOR * 2) as f32 / FLOOR as f32;
    (mb.max(FLOOR as f32) / FLOOR as f32).log(top).clamp(0., 1.)
}

/// "2 GB", "2.5 GB", "768 MB".
pub fn amount(mb: u32) -> String {
    if mb < 1024 {
        return t!("memory.mb", n = mb).to_string();
    }
    let gb = mb as f32 / 1024.;
    let text = if (gb - gb.round()).abs() < 0.01 {
        format!("{}", gb.round() as u32)
    } else {
        format!("{gb:.1}")
    };
    t!("memory.gb", n = text).to_string()
}
