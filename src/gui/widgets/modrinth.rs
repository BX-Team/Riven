use std::path::PathBuf;
use std::time::Duration;

use gpui::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, div, img, px};
use riven_sources::{Cache, Modrinth};

use crate::gui::common::sharp;
use crate::gui::instance::mods;
use moonglass::theme::ActiveTheme as _;
use moonglass::{IconName, icon};

/// Results asked for per search page.
pub const RESULTS: u32 = 40;
/// Typing pause before a search is sent.
pub const SEARCH_DELAY: Duration = Duration::from_millis(250);
/// Icons fetched at once while results come in.
pub const PARALLEL_ICONS: usize = 8;
/// Height of one search result row.
pub const HIT_HEIGHT: f32 = 58.;

/// A Modrinth client whose API answers are kept on disk for `fresh`.
pub fn client(fresh: Duration) -> Modrinth {
    let modrinth = Modrinth::new(riven_sources::client());
    match mods::cache_dir() {
        Some(dir) => modrinth.with_cache(Cache::new(dir.join("api"), fresh)),
        None => modrinth,
    }
}

/// A download or follower count shortened for a result row: 1234 → "1.2K".
pub fn compact(n: u64) -> String {
    let short = |v: f64, unit: &str| {
        let text = format!("{v:.1}");
        format!("{}{unit}", text.trim_end_matches(".0"))
    };
    match n {
        1_000_000.. => short(n as f64 / 1e6, "M"),
        1_000.. => short(n as f64 / 1e3, "K"),
        _ => n.to_string(),
    }
}

/// A project's icon, or a package glyph while it has none.
pub fn logo(file: Option<&PathBuf>, size: f32, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    match file {
        Some(path) => img(sharp::image(path.clone(), size))
            .size(px(size))
            .flex_none()
            .rounded(px(size / 5.))
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .rounded(px(size / 5.))
            .bg(c.sel)
            .flex()
            .items_center()
            .justify_center()
            .child(icon(IconName::Package, c.muted))
            .into_any_element(),
    }
}
