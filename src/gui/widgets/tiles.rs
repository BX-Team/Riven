use gpui::{AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, div, px};
use riven_format::{Account, AccountKind};

use crate::gui::common::sharp;
use crate::gui::common::state::AppState;
use moonglass::theme::ActiveTheme as _;
use moonglass::tile;

/// Initials for an instance tile: "VideCraft: Create" → "VC".
pub fn initials(name: &str) -> SharedString {
    let letters: String = name
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect();
    letters.to_uppercase().into()
}

/// An account's picture: the head of its skin once fetched, or its initials on a tile.
pub fn account_tile(name: &str, id: Option<&str>, size: f32, radius: f32, cx: &App) -> gpui::Div {
    let skin = id.and_then(|id| AppState::global(cx).read(cx).skins.get(id).cloned());
    match skin {
        Some(path) => div()
            .size(px(size))
            .flex_none()
            .rounded(px(radius))
            .overflow_hidden()
            .child(gpui::img(path).size_full()),
        None => tile(initials(name), size, radius, cx),
    }
}

/// A BX ID's picture as picked on the site, once fetched, or its initials on a tile.
pub fn picture_tile(name: &str, url: Option<&str>, size: f32, radius: f32, cx: &App) -> gpui::Div {
    let picture = url.and_then(|url| AppState::global(cx).read(cx).pictures.get(url).cloned());
    match picture {
        // Rounded on the image itself: a parent's overflow_hidden does not clip an img to its corners.
        Some(path) => div().size(px(size)).flex_none().child(
            gpui::img(sharp::image(path, size))
                .size(px(size))
                .rounded(px(radius)),
        ),
        None => tile(initials(name), size, radius, cx),
    }
}

/// Which head an account shows: a Microsoft one its own, an offline one its nick's skin while this BX ID holds it.
pub fn account_head(account: &Account, cx: &App) -> Option<String> {
    match account.kind {
        AccountKind::Microsoft => Some(account.id.clone()),
        AccountKind::Offline => {
            if !crate::gui::play::PlayState::global(cx)
                .read(cx)
                .owns(&account.name)
            {
                return None;
            }
            let key = format!("nick:{}", account.name.to_ascii_lowercase());
            AppState::global(cx)
                .read(cx)
                .skins
                .contains_key(&key)
                .then_some(key)
        }
    }
}

/// An instance's picture: its icon, or its initials on a tile.
pub fn instance_tile(
    name: &str,
    icon: Option<&std::path::PathBuf>,
    size: f32,
    radius: f32,
    cx: &App,
) -> AnyElement {
    match icon {
        Some(path) => gpui::img(sharp::image(path.clone(), size))
            .size(px(size))
            .flex_none()
            .rounded(px(radius))
            .into_any_element(),
        None => tile(initials(name), size, radius, cx)
            .text_color(cx.theme().colors.accent)
            .text_size(px((size * 0.32).max(11.)))
            .into_any_element(),
    }
}
