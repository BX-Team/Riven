use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, div, px};
use moonglass::theme::ActiveTheme as _;
use moonglass::{W_SEMIBOLD, h_flex, v_flex};

use riven_play::{Friend, PlayUser, Status as Visibility};
use rust_i18n::t;

use crate::gui::common::time;
use crate::gui::widgets::tiles;

pub fn status_dot(color: gpui::Hsla, ring: gpui::Hsla) -> gpui::Div {
    div()
        .size(px(10.))
        .flex_none()
        .rounded(px(5.))
        .border_2()
        .border_color(ring)
        .bg(color)
}

/// A player's picture, or their initials, with a status dot in the corner.
pub fn avatar(
    name: &str,
    picture: Option<&str>,
    dot: Option<gpui::Hsla>,
    size: f32,
    cx: &App,
) -> gpui::Div {
    let c = cx.theme().colors;
    div()
        .relative()
        .flex_none()
        .child(tiles::picture_tile(name, picture, size, size / 4., cx).text_color(c.accent))
        .when_some(dot, |d, color| {
            d.child(
                div()
                    .absolute()
                    .right(px(-2.))
                    .bottom(px(-2.))
                    .child(status_dot(color, c.panel).size(px(11.)).rounded(px(6.))),
            )
        })
}

pub fn row() -> gpui::Div {
    h_flex().gap(px(8.)).px(px(6.)).py(px(4.)).rounded(px(6.))
}

/// One person, then buttons the caller adds on the right.
pub fn person_row(
    user: &PlayUser,
    dot: Option<gpui::Hsla>,
    sub: SharedString,
    cx: &App,
) -> gpui::Div {
    row().child(person(user, dot, sub, cx))
}

/// A head, a name and a one-line status, taking the row's free width.
pub fn person(user: &PlayUser, dot: Option<gpui::Hsla>, sub: SharedString, cx: &App) -> gpui::Div {
    let c = cx.theme().colors;
    let sub = div()
        .text_size(px(11.))
        .text_color(c.muted)
        .truncate()
        .child(sub)
        .into_any_element();
    person_with(user, dot, sub, 28., cx)
}

pub fn person_with(
    user: &PlayUser,
    dot: Option<gpui::Hsla>,
    sub: AnyElement,
    size: f32,
    cx: &App,
) -> gpui::Div {
    let c = cx.theme().colors;
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(px(8.))
        .child(avatar(user.shown(), user.image.as_deref(), dot, size, cx))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    h_flex()
                        .min_w_0()
                        .gap(px(5.))
                        .items_baseline()
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(13.))
                                .font_weight(W_SEMIBOLD)
                                .truncate()
                                .child(user.shown().to_owned()),
                        )
                        .when_some(user.handle(), |d, handle| {
                            d.child(
                                div()
                                    .min_w_0()
                                    .text_size(px(11.))
                                    .text_color(c.muted)
                                    .truncate()
                                    .child(handle),
                            )
                        }),
                )
                .child(sub),
        )
}

pub fn visibility_label(v: Visibility) -> SharedString {
    match v {
        Visibility::Online => t!("friends.status.online"),
        Visibility::Busy => t!("friends.status.busy"),
        Visibility::Invisible => t!("friends.status.invisible"),
    }
    .into()
}

pub fn visibility_color(v: Visibility, cx: &App) -> gpui::Hsla {
    let c = cx.theme().colors;
    match v {
        Visibility::Online => c.ok,
        Visibility::Busy => moonglass::theme::danger(),
        Visibility::Invisible => c.muted,
    }
}

pub fn presence_color(p: &riven_play::Presence, cx: &App) -> gpui::Hsla {
    match (p.online, p.status) {
        (false, _) => cx.theme().colors.muted,
        (true, status) => visibility_color(status, cx),
    }
}

fn last_seen(p: &riven_play::Presence) -> Option<String> {
    let secs = riven_launch::parse_rfc3339(p.last_seen.as_deref()?)?;
    Some(time::since(
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs),
    ))
}

pub fn presence_line(friend: &Friend) -> SharedString {
    let p = &friend.presence;
    match (&p.online, &p.activity) {
        (false, _) => match last_seen(p) {
            Some(time) => t!("friends.last_seen", time = time),
            None => t!("friends.offline"),
        },
        (true, Some(a)) => t!("friends.playing", name = a.name, version = a.minecraft),
        (true, None) if p.status == Visibility::Busy => t!("friends.status.busy"),
        (true, None) => t!("friends.online"),
    }
    .into()
}
