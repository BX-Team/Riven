pub mod bxid;
pub mod microsoft;
pub mod offline;
pub mod skin;

use gpui::{App, Window};
use rust_i18n::t;

use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog::confirm;

/// An offline account takes its nick off BX ID with it; the nick stays this player's for a few days.
pub fn confirm_remove_account(id: String, name: String, window: &mut Window, cx: &mut App) {
    let offline = AppState::global(cx)
        .read(cx)
        .accounts
        .accounts
        .iter()
        .any(|a| a.id == id && a.kind == riven_format::AccountKind::Offline);
    let nick = offline && crate::gui::play::PlayState::global(cx).read(cx).owns(&name);
    let body = if nick {
        t!("confirm.remove_offline_body", name = name.clone())
    } else {
        t!("confirm.remove_account_body")
    };
    confirm(
        t!("confirm.remove_account_title", name = name.clone()),
        body,
        t!("accounts.remove"),
        move |_, cx| {
            let id = id.clone();
            AppState::global(cx).update(cx, |s, cx| s.remove_account(&id, cx));
            if nick {
                let name = name.clone();
                crate::gui::play::PlayState::global(cx)
                    .update(cx, |s, cx| s.release_nick(name, cx));
            }
        },
        window,
        cx,
    );
}
