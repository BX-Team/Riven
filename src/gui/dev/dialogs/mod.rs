pub mod branch;
pub mod create;
pub mod group;
pub mod new_from;
pub mod path;
pub mod preview;
pub mod pull;

use gpui::{App, WeakEntity, Window};
use riven_format::Kind;
use rust_i18n::t;

use super::DevView;
use crate::gui::common::state::AppState;
use crate::gui::instance::add_mods;
use moonglass::{Button, ButtonSize};

pub(super) fn close(cx: &mut App) {
    AppState::global(cx).update(cx, |s, cx| s.close_modal(cx));
}

pub(super) fn cancel() -> Button {
    Button::new("cancel")
        .outline()
        .size(ButtonSize::Md)
        .label(t!("common.cancel"))
        .on_click(|_, _, cx| close(cx))
}

/// "Add content": the same picker players use, writing to `riven.json`.
pub fn open_add(view: WeakEntity<DevView>, window: &mut Window, cx: &mut App) {
    let kind = view
        .upgrade()
        .and_then(|v| v.read(cx).active_kind())
        .unwrap_or(Kind::Mod);
    add_mods::open_project(view, kind, window, cx);
}
