use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, IconName, h_flex, v_flex};

use riven_play::PlayUser;
use riven_play::lobby::Lobby;
use rust_i18n::t;

use super::{Joining, PlayState, panel::panel_open, people::avatar};
use crate::gui::widgets::dialog;

/// Height of an invite in the corner; fixed, so the notifications above it know where to start.
const INVITE_HEIGHT: f32 = 92.;

/// Fresh invites in the bottom right corner, framed like the notifications stacked above them,
/// and how much room they take there.
pub fn invite_cards(window: &mut Window, cx: &mut App) -> (Option<AnyElement>, f32) {
    if !PlayState::enabled(cx) || panel_open(cx) {
        return (None, 0.);
    }
    let st = PlayState::global(cx).read(cx);
    let busy = matches!(st.joining, Some(Joining::Connecting(_)));
    let fresh: Vec<(Lobby, PlayUser)> = st
        .invites
        .iter()
        .filter(|(l, _)| st.fresh.contains(&l.id))
        .cloned()
        .collect();
    if fresh.is_empty() {
        return (None, 0.);
    }
    let room = fresh.len() as f32 * (INVITE_HEIGHT + 8.);
    let cards: Vec<AnyElement> = fresh
        .iter()
        .map(|(lobby, from)| {
            let card = invite_toast(lobby, from, busy, cx);
            moonglass::motion::enter(
                SharedString::from(format!("invite-{}", lobby.id)),
                card,
                -6.,
                window,
                cx,
            )
        })
        .collect();
    (
        Some(
            v_flex()
                .gap(px(8.))
                .items_end()
                .children(cards)
                .into_any_element(),
        ),
        room,
    )
}

/// An invite in the frame of a notification: the friend's picture where the icon goes, Join and Decline under the text.
fn invite_toast(lobby: &Lobby, from: &PlayUser, busy: bool, cx: &App) -> gpui::Div {
    let c = cx.theme().colors;
    let (join, decline, hide) = (lobby.clone(), lobby.id.clone(), lobby.id.clone());
    h_flex()
        .w(px(360.))
        .h(px(INVITE_HEIGHT))
        .items_start()
        .gap(px(10.))
        .pl(px(12.))
        .pr(px(6.))
        .py(px(6.))
        .rounded(px(10.))
        .border_1()
        .border_color(c.border)
        .bg(c.panel)
        .shadow(dialog::popup_shadow(cx))
        .child(h_flex().h(px(28.)).flex_none().child(avatar(
            from.shown(),
            from.image.as_deref(),
            None,
            20.,
            cx,
        )))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div().pt(px(4.)).truncate().child(
                        t!(
                            "friends.invites_you",
                            name = from.shown(),
                            world = lobby.name
                        )
                        .to_string(),
                    ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .truncate()
                        .child(format!("Minecraft {}", lobby.game.minecraft)),
                )
                .child(
                    h_flex()
                        .mt(px(8.))
                        .gap(px(6.))
                        .child(
                            Button::new(SharedString::from(format!("corner-join-{}", lobby.id)))
                                .primary()
                                .size(ButtonSize::Xs)
                                .label(t!("friends.join"))
                                .disabled(busy)
                                .on_click(move |_, _, cx| {
                                    let lobby = join.clone();
                                    PlayState::global(cx).update(cx, |s, cx| s.join(lobby, cx));
                                }),
                        )
                        .child(
                            Button::new(SharedString::from(format!("corner-decline-{}", lobby.id)))
                                .ghost()
                                .size(ButtonSize::Xs)
                                .label(t!("friends.decline"))
                                .on_click(move |_, _, cx| {
                                    let id = decline.clone();
                                    PlayState::global(cx)
                                        .update(cx, |s, cx| s.dismiss_invite(&id, cx));
                                }),
                        ),
                ),
        )
        .child(
            Button::new(SharedString::from(format!("corner-hide-{}", lobby.id)))
                .ghost()
                .size(ButtonSize::Xs)
                .icon(IconName::Close)
                .tooltip(t!("friends.hide_invite"))
                .on_click(move |_, _, cx| {
                    let id = hide.clone();
                    PlayState::global(cx).update(cx, |s, cx| {
                        s.fresh.retain(|l| *l != id);
                        cx.notify();
                    });
                }),
        )
}
