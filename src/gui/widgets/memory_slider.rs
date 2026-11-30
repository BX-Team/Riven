use gpui_base::ValueMapping;
use gpui_base::slider::SliderState;
use rust_i18n::t;

pub const FLOOR: u32 = 1024;
pub const STEP: u32 = 512;

/// A memory bar from [`FLOOR`] to `cap` on a log scale, so 1, 2, 4 and 8 GB are as easy to hit as 8, 16 and 32.
pub fn scale_state(cap: u32) -> SliderState {
    SliderState::new()
        .min(FLOOR as f32)
        .max(cap.max(FLOOR * 2) as f32)
        .step(STEP as f32)
        .mapping(ValueMapping::Logarithmic)
}

/// Where `mb` sits on a [`scale_state`] bar, from 0 to 1.
pub fn position(mb: f32, cap: u32) -> f32 {
    let top = cap.max(FLOOR * 2) as f32 / FLOOR as f32;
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
