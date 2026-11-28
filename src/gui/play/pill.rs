use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px, relative,
};
use gpui_base::Popover;
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::ToastKind;
use moonglass::{Button, ButtonSize, IconName, UiText as _, W_SEMIBOLD, h_flex, icon, v_flex};

use riven_play::PlayUser;
use riven_play::lobby::Lobby;
use rust_i18n::t;

use super::{
    Joining, PlayState, confirm_kick, friend_user, guests,
    people::{person, row},
};
use crate::gui::common::assets;
use crate::gui::widgets::dialog;
use crate::gui::widgets::tiles;

/// Who may walk into the world this player opened to LAN.
#[derive(Clone, Copy, PartialEq)]
enum Access {
    /// No lobby: the world stays on this network.
    Me,
    Invited,
    Friends,
}

impl Access {
    const ALL: [Self; 3] = [Self::Me, Self::Invited, Self::Friends];

    fn of(st: &PlayState) -> Self {
        match &st.hosting {
            None => Self::Me,
            Some(h) if h.open => Self::Friends,
            Some(_) => Self::Invited,
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::Me => t!("friends.access.me"),
            Self::Invited => t!("friends.access.invited"),
            Self::Friends => t!("friends.access.friends"),
        }
        .into()
    }

    fn hint(self) -> SharedString {
        match self {
            Self::Me => t!("friends.access.me_hint"),
            Self::Invited => t!("friends.access.invited_hint"),
            Self::Friends => t!("friends.access.friends_hint"),
        }
        .into()
    }

    fn icon(self) -> IconName {
        match self {
            Self::Me => IconName::Lock,
            Self::Invited => assets::MAIL,
            Self::Friends => assets::USERS,
        }
    }

    fn color(self, cx: &App) -> gpui::Hsla {
        let c = cx.theme().colors;
        match self {
            Self::Me => c.text2,
            Self::Invited => c.accent,
            Self::Friends => c.ok,
        }
    }

    fn set(self, cx: &mut App) {
        PlayState::global(cx).update(cx, |s, cx| match self {
            Self::Me => s.stop_hosting(cx),
            Self::Invited => s.set_open(false, cx),
            Self::Friends => s.set_open(true, cx),
        });
    }
}

/// Overlapping pictures of players, their names on hover.
fn heads(id: &str, users: &[PlayUser], size: f32, cx: &App) -> Option<AnyElement> {
    const SHOWN: usize = 3;
    if users.is_empty() {
        return None;
    }
    let c = cx.theme().colors;
    let names: SharedString = users
        .iter()
        .map(|u| u.shown())
        .collect::<Vec<_>>()
        .join(", ")
        .into();
    Some(
        h_flex()
            .id(SharedString::from(id.to_owned()))
            .children(users.iter().take(SHOWN).enumerate().map(|(i, user)| {
                div()
                    .when(i > 0, |d| d.ml(px(-size / 3.)))
                    .rounded(px(size / 4. + 2.))
                    .border_2()
                    .border_color(c.panel)
                    .child(
                        tiles::picture_tile(
                            user.shown(),
                            user.image.as_deref(),
                            size,
                            size / 4.,
                            cx,
                        )
                        .text_size(px(size * 0.45))
                        .text_color(c.accent),
                    )
            }))
            .when(users.len() > SHOWN, |d| {
                d.child(
                    div()
                        .ml(px(4.))
                        .text_size(px(11.))
                        .text_color(c.muted)
                        .child(format!("+{}", users.len() - SHOWN)),
                )
            })
            .tooltip(move |window, cx| moonglass::tooltip(names.clone())(window, cx))
            .into_any_element(),
    )
}

/// The pill in the launch bar: where this player's world or the friend's world stands, and who is in.
fn pill(
    glyph: IconName,
    label: SharedString,
    color: gpui::Hsla,
    players: Option<AnyElement>,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let spins = glyph == IconName::Loader;
    let glyph = icon(glyph, color).size(px(14.));
    let glyph = if spins {
        moonglass::motion::spinner("session-pill-spin", glyph, cx)
    } else {
        glyph.into_any_element()
    };
    h_flex()
        .id("session-pill")
        .flex_none()
        .h(px(32.))
        .pl(px(10.))
        .pr(px(if players.is_some() { 4. } else { 8. }))
        .gap(px(6.))
        .rounded(px(16.))
        .border_1()
        .border_color(color.opacity(0.35))
        .bg(color.opacity(0.1))
        .cursor_pointer()
        .hover(|s| s.bg(color.opacity(0.18)))
        .child(glyph)
        .child(
            div()
                .text_size(px(12.))
                .font_weight(W_SEMIBOLD)
                .text_color(color)
                .whitespace_nowrap()
                .child(label),
        )
        .child(icon(IconName::ChevronDown, color).size(px(12.)))
        .when_some(players, |d, players| {
            d.child(div().w(px(1.)).h(px(16.)).mx(px(2.)).bg(color.opacity(0.3)))
                .child(players)
        })
}

fn menu_frame(cx: &App) -> gpui::Div {
    let c = cx.theme().colors;
    v_flex()
        .ui_text(cx)
        .w(px(280.))
        .p(px(6.))
        .gap(px(1.))
        .rounded(px(12.))
        .border_1()
        .border_color(c.border)
        .bg(c.panel)
        .text_color(c.text)
        .shadow(dialog::popup_shadow(cx))
}

fn menu_caption(text: SharedString, cx: &App) -> gpui::Div {
    div()
        .px(px(8.))
        .pt(px(6.))
        .pb(px(4.))
        .text_size(px(11.))
        .text_color(cx.theme().colors.muted)
        .child(text)
}

fn menu_divider(cx: &App) -> gpui::Div {
    div()
        .h(px(1.))
        .mx(px(4.))
        .my(px(4.))
        .bg(cx.theme().colors.border)
}

/// A row of a session menu; a click closes the menu, then acts.
#[allow(clippy::too_many_arguments)]
fn menu_item(
    id: &'static str,
    glyph: IconName,
    label: SharedString,
    hint: Option<SharedString>,
    color: Option<gpui::Hsla>,
    checked: bool,
    popover: Entity<gpui_base::PopoverState>,
    act: impl Fn(&mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let c = cx.theme().colors;
    h_flex()
        .id(id)
        .gap(px(10.))
        .px(px(8.))
        .py(px(6.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(c.sel.opacity(0.5)))
        .on_click(move |_, window, cx| {
            popover.update(cx, |p, cx| p.dismiss(window, cx));
            act(cx);
        })
        .child(icon(glyph, color.unwrap_or(c.text2)).size(px(15.)))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(color.filter(|_| hint.is_none()).unwrap_or(c.text))
                        .child(label),
                )
                .when_some(hint, |d, hint| {
                    d.child(
                        div()
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .line_height(relative(1.35))
                            .child(hint),
                    )
                }),
        )
        .when(checked, |d| {
            d.child(icon(IconName::Check, c.ok).size(px(14.)))
        })
        .into_any_element()
}

/// Who may join this player's world, and who is in it.
fn access_menu(popover: Entity<gpui_base::PopoverState>, cx: &App) -> gpui::Div {
    let st = PlayState::global(cx).read(cx);
    let current = Access::of(st);
    let players = guests(st);
    let c = cx.theme().colors;
    menu_frame(cx)
        .child(menu_caption(t!("friends.access.title").into(), cx))
        .children(Access::ALL.map(|access| {
            let id = match access {
                Access::Me => "access-me",
                Access::Invited => "access-invited",
                Access::Friends => "access-friends",
            };
            menu_item(
                id,
                access.icon(),
                access.label(),
                Some(access.hint()),
                Some(access.color(cx)),
                access == current,
                popover.clone(),
                move |cx| access.set(cx),
                cx,
            )
        }))
        .when(!players.is_empty(), |d| {
            d.child(menu_divider(cx))
                .child(menu_caption(
                    t!("friends.in_world", n = players.len()).into(),
                    cx,
                ))
                // A lobby takes up to 15 guests; past about five the list scrolls inside the menu.
                .child(
                    v_flex()
                        .id("world-players")
                        .max_h(px(200.))
                        .overflow_y_scroll()
                        .children(players.iter().map(|user| {
                            let (id, name) = (user.id.clone(), user.shown().to_owned());
                            let popover = popover.clone();
                            row()
                                .child(person(
                                    user,
                                    Some(c.ok),
                                    t!("friends.in_your_world").into(),
                                    cx,
                                ))
                                .child(
                                    Button::new(SharedString::from(format!("world-kick-{id}")))
                                        .ghost()
                                        .size(ButtonSize::Xs)
                                        .icon(IconName::Close)
                                        .tooltip(t!("friends.kick"))
                                        .on_click(move |_, window, cx| {
                                            popover.update(cx, |p, cx| p.dismiss(window, cx));
                                            confirm_kick(id.clone(), name.clone(), cx);
                                        }),
                                )
                        })),
                )
        })
}

/// The friend's world this player is in: copying its address and leaving.
fn guest_menu(
    lobby: &Lobby,
    host: Option<PlayUser>,
    address: String,
    popover: Entity<gpui_base::PopoverState>,
    cx: &App,
) -> gpui::Div {
    let sub: SharedString = match &host {
        Some(host) => format!("{} · Minecraft {}", host.shown(), lobby.game.minecraft),
        None => format!("Minecraft {}", lobby.game.minecraft),
    }
    .into();
    let copy = address.clone();
    menu_frame(cx)
        .child(
            v_flex()
                .px(px(8.))
                .pt(px(6.))
                .pb(px(6.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(W_SEMIBOLD)
                        .truncate()
                        .child(lobby.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(cx.theme().colors.muted)
                        .truncate()
                        .child(sub),
                ),
        )
        .child(menu_divider(cx))
        .child(menu_item(
            "session-copy",
            IconName::Copy,
            t!("friends.copy_address").into(),
            Some(t!("friends.copy_address_hint", address = address).into()),
            None,
            false,
            popover.clone(),
            move |cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                moonglass::toast::show(ToastKind::Info, t!("friends.copied").to_string(), cx);
            },
            cx,
        ))
        .child(menu_item(
            "session-leave",
            IconName::Power,
            t!("friends.leave").into(),
            None,
            Some(moonglass::theme::danger()),
            false,
            popover,
            |cx| PlayState::global(cx).update(cx, |s, cx| s.leave(cx)),
            cx,
        ))
}

/// A pill that opens `menu` above it.
fn pill_menu(
    trigger: gpui::Stateful<gpui::Div>,
    menu: impl Fn(Entity<gpui_base::PopoverState>, &App) -> gpui::Div + 'static,
) -> AnyElement {
    // The popover wraps its trigger in a block that fills its parent; a flex row keeps the pill its own size.
    h_flex()
        .justify_center()
        .child(
            Popover::new("session-popover")
                .anchor(Anchor::BottomCenter)
                .offset(px(10.))
                // `trigger` takes only Selectable elements such as Button; the pill is a plain div.
                .trigger_with(move |_, _, _| trigger.into_any_element())
                .content(move |_, window, cx| {
                    let panel = menu(cx.entity(), cx);
                    moonglass::motion::enter("session-in", panel, 10., window, cx)
                }),
        )
        .into_any_element()
}

/// What the launch bar shows in place of the play time while friends are involved:
/// the world this player opened to LAN and who may join it, or the friend's world they are in.
pub fn session_status(instance: &str, cx: &App) -> Option<AnyElement> {
    if !PlayState::enabled(cx) {
        return None;
    }
    let c = cx.theme().colors;
    let st = PlayState::global(cx).read(cx);
    if let Some(joining) = &st.joining {
        return Some(match joining {
            Joining::Connecting(lobby) => h_flex()
                .gap(px(8.))
                .min_w_0()
                .child(moonglass::motion::spinner(
                    "session-connecting",
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .truncate()
                        .child(t!("friends.connecting_to", name = lobby.name).to_string()),
                )
                .into_any_element(),
            Joining::Joined { lobby, guest } => {
                let host = friend_user(st, &lobby.host);
                let players = heads("session-heads", host.as_slice(), 18., cx);
                let trigger = pill(
                    IconName::Globe,
                    lobby.name.clone().into(),
                    c.ok,
                    players,
                    cx,
                );
                let (lobby, address) = (lobby.clone(), format!("127.0.0.1:{}", guest.port));
                pill_menu(trigger, move |popover, cx| {
                    guest_menu(&lobby, host.clone(), address.clone(), popover, cx)
                })
            }
        });
    }
    let hosting = st.hosting.as_ref().filter(|h| h.instance == instance);
    let lan_here = st.lan.as_ref().is_some_and(|(id, _)| id == instance);
    if st.me().is_none() || !(hosting.is_some() || (st.hosting.is_none() && lan_here)) {
        return None;
    }
    let access = Access::of(st);
    let opening = hosting.is_some_and(|h| h.host.is_none());
    let players = heads("session-heads", &guests(st), 18., cx);
    let trigger = pill(
        if opening {
            IconName::Loader
        } else {
            access.icon()
        },
        access.label(),
        access.color(cx),
        players,
        cx,
    )
    .tooltip(|window, cx| moonglass::tooltip(t!("friends.access.title").into())(window, cx));
    Some(pill_menu(trigger, access_menu))
}
