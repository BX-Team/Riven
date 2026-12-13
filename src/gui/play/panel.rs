use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, Global, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px, relative,
};
use gpui_base::Popover;
use gpui_base::input::{InputEvent, InputState};
use moonglass::theme::{ActiveTheme as _, Elevation};
use moonglass::{
    Button, ButtonSize, IconName, TextField, UiText as _, W_SEMIBOLD, h_flex, icon, v_flex,
};

use riven_play::friends::{self, AddStatus};
use riven_play::id::Me;
use riven_play::{Activity, Friend, Friends, PlayUser, Status as Visibility};
use rust_i18n::t;

use super::{
    Joining, PlayState, Status, confirm_kick, confirm_remove,
    people::{
        avatar, person_row, person_with, presence_color, presence_line, row, status_dot,
        visibility_color, visibility_label,
    },
};
use crate::gui::accounts::bxid::open_sign_in;
use crate::gui::common::assets;
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::widgets::problem;

struct GlobalFriends(Entity<FriendsStack>);

impl Global for GlobalFriends {}

/// Whether the friends panel is open, where requests and invites already show.
pub fn panel_open(cx: &App) -> bool {
    cx.try_global::<GlobalFriends>()
        .and_then(|g| g.0.read(cx).panel.read(cx).popover.as_ref()?.upgrade())
        .is_some_and(|p| p.read(cx).is_open())
}

/// The friends list that opens above the faces in the launch bar; one per window,
/// so the add field keeps its text while it is closed.
pub struct FriendsPanel {
    /// A BX ID username; Enter or the check button sends a friend request.
    username: Entity<InputState>,
    note: Option<(bool, SharedString)>,
    adding: bool,
    add_open: bool,
    status_open: bool,
    offline_open: bool,
    sent_open: bool,
    /// The popover the panel shows in, once it has been opened.
    popover: Option<gpui::WeakEntity<gpui_base::PopoverState>>,
    _username: Subscription,
    _play: Subscription,
}

const PANEL_WIDTH: f32 = 360.;

const FOOTER_HEIGHT: f32 = 56.;

impl FriendsPanel {
    pub fn init(window: &mut Window, cx: &mut App) {
        let panel = cx.new(|cx| Self::new(window, cx));
        let stack = cx.new(|cx| FriendsStack {
            panel,
            _play: cx.observe(&PlayState::global(cx), |_, _, cx| cx.notify()),
            _app: cx.observe(&AppState::global(cx), |_, _, cx| cx.notify()),
        });
        cx.set_global(GlobalFriends(stack));
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let username =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("friends.add_placeholder")));
        let _username = cx.subscribe_in(&username, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.add(window, cx);
            }
        });
        Self {
            username,
            note: None,
            adding: false,
            add_open: false,
            status_open: false,
            offline_open: false,
            sent_open: false,
            popover: None,
            _username,
            _play: cx.observe(&PlayState::global(cx), |_, _, cx| cx.notify()),
        }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.username.read(cx).value().trim().to_string();
        if name.is_empty() || self.adding {
            return;
        }
        self.adding = true;
        self.note = None;
        let added = runtime::spawn(async move { friends::add(&name).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = added.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.adding = false;
                if matches!(result, Ok(Ok(_))) {
                    this.username
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
                // A request that went through shows as a row in the list, so the field just closes.
                match result {
                    Ok(Ok(added)) => match added.status {
                        AddStatus::Requested | AddStatus::Accepted => {
                            this.add_open = false;
                            this.sent_open |= added.status == AddStatus::Requested;
                        }
                        AddStatus::Exists => {
                            let name = added.user.shown().to_owned();
                            this.note = Some((false, t!("friends.already", name = name).into()));
                        }
                    },
                    Ok(Err(e)) => this.note = Some((true, problem::play_error(&e).into())),
                    Err(_) => return,
                }
                PlayState::global(cx).update(cx, |s, cx| s.refresh(cx));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn header(&self, cx: &mut Context<Self>) -> gpui::Div {
        let c = cx.theme().colors;
        h_flex()
            .px(px(14.))
            .h(px(46.))
            .border_b_1()
            .border_color(c.border)
            .font_weight(W_SEMIBOLD)
            .child(t!("friends.title").to_string())
    }

    fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_open = !self.add_open;
        self.status_open = false;
        self.note = None;
        if self.add_open {
            self.username
                .update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn close_add(&mut self, cx: &mut Context<Self>) {
        self.add_open = false;
        self.note = None;
        cx.notify();
    }

    /// The friend code field above the footer, where this player's own code is; its answer under it.
    /// Over an empty list it floats, so the centered hint does not move when it opens.
    fn add_row(&self, floating: bool, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.add_open {
            return None;
        }
        let c = cx.theme().colors;
        Some(
            v_flex()
                .flex_none()
                .when(floating, |d| d.absolute().bottom_0().left_0().right_0())
                .bg(c.panel)
                .border_t_1()
                .border_color(c.border)
                .children(self.add_note(cx))
                .child(
                    h_flex()
                        .gap(px(4.))
                        .pl(px(8.))
                        .pr(px(10.))
                        .h(px(46.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                // Escape closes the field instead of the whole popover.
                                .on_action(cx.listener(
                                    |this, _: &gpui_base::actions::Cancel, _, cx| {
                                        this.close_add(cx)
                                    },
                                ))
                                .child(
                                    TextField::new(&self.username)
                                        .invalid(matches!(self.note, Some((true, _)))),
                                ),
                        )
                        .child(
                            Button::new("friends-add")
                                .primary()
                                .size(ButtonSize::Xs)
                                .icon(IconName::Check)
                                .loading(self.adding)
                                .tooltip(t!("friends.add"))
                                .disabled(self.adding)
                                .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                        )
                        .child(
                            Button::new("friends-add-close")
                                .ghost()
                                .size(ButtonSize::Xs)
                                .icon(IconName::Close)
                                .tooltip(t!("common.cancel"))
                                .on_click(cx.listener(|this, _, _, cx| this.close_add(cx))),
                        ),
                ),
        )
    }

    /// A clear layer under the status menu: a click anywhere else, in the panel or outside it, closes the menu.
    fn status_dismiss(&self, cx: &mut Context<Self>) -> gpui::Div {
        let close =
            |this: &mut Self, _: &gpui::MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.status_open = false;
                cx.notify();
            };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(close))
            .on_mouse_down_out(cx.listener(close))
    }

    /// The three statuses, floating above the footer; a popover inside the popover would close it.
    fn status_menu(&self, cx: &mut Context<Self>) -> gpui::Div {
        let c = cx.theme().colors;
        let current = PlayState::global(cx).read(cx).visibility;
        v_flex()
            .absolute()
            // Without this, clicks and hovers fall through to the rows under the menu.
            .occlude()
            .left(px(8.))
            .bottom(px(FOOTER_HEIGHT + 4.))
            .w(px(200.))
            .p(px(4.))
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .shadow(cx.theme().shadow(Elevation::Popover))
            .children(
                [Visibility::Online, Visibility::Busy, Visibility::Invisible].map(|v| {
                    row()
                        .id(SharedString::from(format!("status-{v:?}")))
                        .cursor_pointer()
                        .hover(|s| s.bg(c.sel.opacity(0.5)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.status_open = false;
                            PlayState::global(cx).update(cx, |s, cx| s.set_visibility(v, cx));
                            cx.notify();
                        }))
                        .child(status_dot(visibility_color(v, cx), c.panel))
                        .child(div().flex_1().text_size(px(13.)).child(visibility_label(v)))
                        .when(v == current, |r| {
                            r.child(icon(IconName::Check, c.ok).size(px(13.)))
                        })
                }),
            )
    }

    /// Why the last friend request did not go through, above the field so the field stays put.
    fn add_note(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let c = cx.theme().colors;
        let (bad, note) = self.note.clone()?;
        Some(div().px(px(8.)).pt(px(8.)).map(|d| {
            if bad {
                d.child(problem::inline(note, cx))
            } else {
                d.px(px(14.))
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .line_height(relative(1.4))
                    .child(note)
            }
        }))
    }

    /// This player: head, name and status, which opens the status menu, and the ID a friend types to add them.
    fn footer(&self, me: &Me, cx: &mut Context<Self>) -> gpui::Div {
        let c = cx.theme().colors;
        let st = PlayState::global(cx).read(cx);
        let shown = if st.connected {
            st.visibility
        } else {
            Visibility::Invisible
        };
        let name = me.shown().to_owned();
        let status = if st.connected {
            visibility_label(st.visibility)
        } else {
            t!("friends.connecting").into()
        };
        let row = h_flex()
            .gap(px(8.))
            .px(px(10.))
            .h(px(FOOTER_HEIGHT))
            .border_t_1()
            .border_color(c.border)
            .child(
                h_flex()
                    .id("my-status")
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .px(px(4.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c.sel.opacity(0.5)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.status_open = !this.status_open;
                        cx.notify();
                    }))
                    .child(avatar(
                        &name,
                        me.image.as_deref(),
                        Some(visibility_color(shown, cx)),
                        32.,
                        cx,
                    ))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(W_SEMIBOLD)
                                    .truncate()
                                    .child(name.clone()),
                            )
                            .child(
                                h_flex()
                                    .gap(px(3.))
                                    .text_size(px(11.))
                                    .text_color(visibility_color(shown, cx))
                                    .child(status)
                                    .child(
                                        icon(
                                            if self.status_open {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronUp
                                            },
                                            visibility_color(shown, cx),
                                        )
                                        .size(px(11.)),
                                    ),
                            ),
                    ),
            );
        match me.shown_code() {
            Some(id) => row.child({
                let label = t!("friends.your_id", code = id).to_string();
                let view = cx.entity_id();
                let copied = moonglass::copy::copied("friends-my-id", cx);
                h_flex()
                    .id("friends-my-id")
                    .flex_none()
                    .gap(px(5.))
                    .px(px(4.))
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .cursor_pointer()
                    .hover(|s| s.text_color(c.text))
                    .tooltip(|window, cx| {
                        moonglass::tooltip(t!("friends.copy_id").into())(window, cx)
                    })
                    .on_click(move |_, _, cx| {
                        moonglass::copy::copy("friends-my-id".into(), id.clone(), view, cx);
                    })
                    .child(label)
                    .child(if copied {
                        icon(IconName::Check, c.ok).size(px(11.))
                    } else {
                        icon(IconName::Copy, c.muted).size(px(11.))
                    })
            }),
            None => row,
        }
        .child(
            Button::new("friends-add-toggle")
                .ghost()
                .size(ButtonSize::Xs)
                .icon(assets::USER_PLUS)
                .tooltip(t!("friends.add"))
                .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx))),
        )
    }

    fn signed_out(&self, checking: bool, cx: &mut Context<Self>) -> gpui::Div {
        let c = cx.theme().colors;
        v_flex()
            .gap(px(10.))
            .p(px(14.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(t!("friends.signed_out_hint").to_string()),
            )
            .child(
                Button::new("friends-sign-in")
                    .primary()
                    .size(ButtonSize::Md)
                    .w_full()
                    .label(t!("bxid.sign_in"))
                    .disabled(checking)
                    .on_click(|_, window, cx| open_sign_in(None, window, cx)),
            )
    }

    /// Friend requests and invites to answer, as slim bars above the list.
    fn banners(&self, friends: &Friends, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let st = PlayState::global(cx).read(cx);
        let busy = matches!(st.joining, Some(Joining::Connecting(_)));
        let mut bars: Vec<AnyElement> = friends
            .incoming
            .iter()
            .map(|user| {
                let (accept, decline) = (user.id.clone(), user.id.clone());
                banner(
                    user,
                    t!("friends.asks_you", name = user.shown()).into(),
                    vec![
                        Button::new(SharedString::from(format!("accept-{}", user.id)))
                            .ghost()
                            .size(ButtonSize::Xs)
                            .icon(IconName::Check)
                            .tooltip(t!("friends.accept"))
                            .on_click(move |_, _, cx| {
                                let id = accept.clone();
                                PlayState::global(cx).update(cx, |s, cx| s.accept(id, cx));
                            })
                            .into_any_element(),
                        Button::new(SharedString::from(format!("decline-{}", user.id)))
                            .ghost()
                            .size(ButtonSize::Xs)
                            .icon(IconName::Close)
                            .tooltip(t!("friends.decline"))
                            .on_click(move |_, _, cx| {
                                let id = decline.clone();
                                PlayState::global(cx).update(cx, |s, cx| s.remove(id, cx));
                            })
                            .into_any_element(),
                    ],
                    cx,
                )
            })
            .collect();
        for (lobby, from) in &st.invites {
            let (join, dismiss) = (lobby.clone(), lobby.id.clone());
            bars.push(banner(
                from,
                t!(
                    "friends.invites_you",
                    name = from.shown(),
                    world = lobby.name
                )
                .into(),
                vec![
                    Button::new(SharedString::from(format!("panel-join-{}", lobby.id)))
                        .primary()
                        .size(ButtonSize::Xs)
                        .label(t!("friends.join"))
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            let lobby = join.clone();
                            PlayState::global(cx).update(cx, |s, cx| s.join(lobby, cx));
                        })
                        .into_any_element(),
                    Button::new(SharedString::from(format!("panel-decline-{}", lobby.id)))
                        .ghost()
                        .size(ButtonSize::Xs)
                        .icon(IconName::Close)
                        .tooltip(t!("friends.decline"))
                        .on_click(move |_, _, cx| {
                            let id = dismiss.clone();
                            PlayState::global(cx).update(cx, |s, cx| s.dismiss_invite(&id, cx));
                        })
                        .into_any_element(),
                ],
                cx,
            ));
        }
        bars
    }

    /// The empty list: what friends give and the way to the friend code field.
    fn no_friends(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .px(px(24.))
            .py(px(24.))
            .child(icon(assets::USER_PLUS, c.text2).size(px(28.)))
            .child(
                v_flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_weight(W_SEMIBOLD)
                            .child(t!("friends.none").to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(c.muted)
                            .text_center()
                            .line_height(relative(1.5))
                            .child(t!("friends.none_hint").to_string()),
                    ),
            )
            // Hidden rather than removed, so the text above keeps its place.
            .child(
                div().when(self.add_open, |d| d.invisible()).child(
                    Button::new("friends-empty-add")
                        .primary()
                        .size(ButtonSize::Sm)
                        .icon(assets::USER_PLUS)
                        .label(t!("friends.add_friend"))
                        .disabled(self.add_open)
                        .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx))),
                ),
            )
            .into_any_element()
    }

    /// Friends grouped by what one can do with them: join those playing, call those in the launcher.
    fn lists(&self, friends: &Friends, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut sorted = friends.friends.clone();
        sorted.sort_by_key(|f| f.user.shown().to_lowercase());
        let (playing, rest): (Vec<_>, Vec<_>) = sorted
            .into_iter()
            .partition(|f| f.presence.online && f.presence.activity.is_some());
        let (online, offline): (Vec<_>, Vec<_>) = rest.into_iter().partition(|f| f.presence.online);
        let mut rows = Vec::new();
        if friends.friends.is_empty() {
            rows.push(self.no_friends(cx));
        }
        if !playing.is_empty() {
            rows.push(group_caption(
                t!("friends.group_playing", n = playing.len()).into(),
                cx,
            ));
            for friend in &playing {
                rows.push(self.friend_row(friend, true, cx));
            }
        }
        if !online.is_empty() {
            rows.push(group_caption(
                t!("friends.group_launcher", n = online.len()).into(),
                cx,
            ));
            for friend in &online {
                rows.push(self.friend_row(friend, false, cx));
            }
        }
        if !offline.is_empty() {
            let open = self.offline_open;
            rows.push(
                fold_heading(
                    "friends-offline",
                    t!("friends.group_offline", n = offline.len()).into(),
                    open,
                    cx,
                )
                .pt(px(10.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.offline_open = !this.offline_open;
                    cx.notify();
                }))
                .into_any_element(),
            );
            if open {
                for friend in &offline {
                    rows.push(self.friend_row(friend, false, cx));
                }
            }
        }
        if !friends.outgoing.is_empty() {
            let open = self.sent_open;
            rows.push(
                fold_heading(
                    "friends-sent",
                    t!("friends.sent_n", n = friends.outgoing.len()).into(),
                    open,
                    cx,
                )
                .pt(px(10.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sent_open = !this.sent_open;
                    cx.notify();
                }))
                .into_any_element(),
            );
            if open {
                for (i, user) in friends.outgoing.iter().enumerate() {
                    let id = user.id.clone();
                    rows.push(
                        person_row(user, None, t!("friends.waiting").into(), cx)
                            .child(
                                Button::new(SharedString::from(format!("cancel-{i}")))
                                    .ghost()
                                    .size(ButtonSize::Xs)
                                    .icon(IconName::Close)
                                    .tooltip(t!("friends.cancel"))
                                    .on_click(move |_, _, cx| {
                                        let id = id.clone();
                                        PlayState::global(cx).update(cx, |s, cx| s.remove(id, cx));
                                    }),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        rows
    }

    /// A friend: head, name and what they do, with Join or Invite and, on hover, Remove.
    /// For one `playing` the line under the name is their world; Invite shows only on hover until sent.
    fn friend_row(&self, friend: &Friend, playing: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let st = PlayState::global(cx).read(cx);
        let id = friend.user.id.clone();
        let group = SharedString::from(format!("friend-row-{id}"));
        let on_hover = |d: gpui::Div| d.invisible().group_hover(group.clone(), |s| s.visible());
        let action = friend_action(friend, st)
            .map(|(button, always)| div().flex_none().when(!always, on_hover).child(button));
        let (remove_id, name) = (id.clone(), friend.user.shown().to_owned());
        let remove = on_hover(div().flex_none()).child(
            Button::new(SharedString::from(format!("remove-{id}")))
                .ghost()
                .size(ButtonSize::Xs)
                .icon(IconName::Trash)
                .tooltip(t!("friends.remove"))
                .on_click(move |_, window, cx| {
                    confirm_remove(remove_id.clone(), name.clone(), window, cx)
                }),
        );
        let sub = match friend.presence.activity.as_ref().filter(|_| playing) {
            Some(_) if st.in_world_of(friend) => div()
                .text_size(px(11.))
                .text_color(c.ok)
                .truncate()
                .child(t!("friends.in_their_world").to_string())
                .into_any_element(),
            Some(a) => world_line(a, cx),
            None => div()
                .text_size(px(11.))
                .text_color(c.muted)
                .truncate()
                .child(presence_line(friend))
                .into_any_element(),
        };
        row()
            .group(group)
            .min_h(px(48.))
            .rounded(px(8.))
            .hover(|s| s.bg(c.sel.opacity(0.5)))
            .child(person_with(
                &friend.user,
                Some(presence_color(&friend.presence, cx)),
                sub,
                32.,
                cx,
            ))
            .children(action)
            .child(remove)
            .into_any_element()
    }
}

impl Render for FriendsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let st = PlayState::global(cx).read(cx);
        let me = st.me().cloned();
        let checking = st.status == Status::Checking;
        let friends = st.friends.clone().unwrap_or_default();
        let error = st.error.clone();
        // The launch bar and the window chrome take about this much; the body gets the rest.
        // A fixed height keeps the popover still when a group folds or a request comes in.
        let body = (f32::from(window.viewport_size().height) - 300.).clamp(200., 420.);

        v_flex()
            .ui_text(cx)
            .w(px(PANEL_WIDTH))
            .rounded(px(12.))
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .text_color(c.text)
            .relative()
            .shadow(cx.theme().shadow(Elevation::Popover))
            .child(self.header(cx))
            .map(|d| match &me {
                None => d.child(self.signed_out(checking, cx)),
                Some(me) => {
                    let banners = self.banners(&friends, cx);
                    let rows = self.lists(&friends, cx);
                    let floating = friends.friends.is_empty();
                    d.child(
                        v_flex()
                            .relative()
                            .h(px(body))
                            .child(
                                v_flex()
                                    .id("friends-list")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .when(!banners.is_empty(), |d| {
                                        d.child(
                                            v_flex()
                                                .gap(px(4.))
                                                .px(px(8.))
                                                .pt(px(8.))
                                                .children(banners),
                                        )
                                    })
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .px(px(6.))
                                            .pb(px(6.))
                                            .gap(px(1.))
                                            .children(rows),
                                    ),
                            )
                            .children(self.add_row(floating, cx)),
                    )
                    .child(self.footer(me, cx))
                    .when(self.status_open, |d| {
                        d.child(self.status_dismiss(cx)).child(self.status_menu(cx))
                    })
                }
            })
            .when_some(error, |d, error| {
                d.child(
                    div()
                        .p(px(8.))
                        .border_t_1()
                        .border_color(c.border)
                        .child(problem::inline(error, cx)),
                )
            })
    }
}

/// The friends button in the launch bar with the online count; a view of its own so it updates on presence.
pub struct FriendsStack {
    panel: Entity<FriendsPanel>,
    _play: Subscription,
    _app: Subscription,
}

/// The friends in the launch bar, while BX ID is on.
pub fn friends_stack(cx: &App) -> Option<Entity<FriendsStack>> {
    PlayState::enabled(cx).then(|| cx.global::<GlobalFriends>().0.clone())
}

impl Render for FriendsStack {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let st = PlayState::global(cx).read(cx);
        let online = st
            .friends
            .iter()
            .flat_map(|f| &f.friends)
            .filter(|f| f.presence.online)
            .count();
        let news = st.invites.len() + st.friends.as_ref().map_or(0, |f| f.incoming.len());
        let open_world = st.friends.iter().flat_map(|f| &f.friends).any(|f| {
            f.presence
                .activity
                .as_ref()
                .is_some_and(|a| a.lobby.is_some())
                && !st.in_world_of(f)
        });
        let trigger = h_flex()
            .id("friends-stack")
            .h(px(40.))
            .px(px(12.))
            .gap(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(c.border)
            .cursor_pointer()
            .hover(|s| s.bg(c.row))
            .child(
                div()
                    .relative()
                    .child(icon(assets::USERS, c.text2).size(px(16.)))
                    .when(open_world, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-3.))
                                .right(px(-4.))
                                .child(status_dot(c.ok, c.panel).size(px(9.))),
                        )
                    }),
            )
            .when(online > 0, |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .font_weight(W_SEMIBOLD)
                        .text_color(c.ok)
                        .child(online.to_string()),
                )
            })
            .when(news > 0, |d| {
                d.child(
                    div()
                        .min_w(px(16.))
                        .h(px(16.))
                        .px(px(4.))
                        .rounded(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(c.accent)
                        .text_color(c.on_accent)
                        .text_size(px(10.))
                        .font_weight(W_SEMIBOLD)
                        .child(news.to_string()),
                )
            })
            .tooltip(move |window, cx| {
                let text = if open_world {
                    t!("friends.world_to_join")
                } else {
                    t!("friends.title")
                };
                moonglass::tooltip(text.into())(window, cx)
            });
        let panel = self.panel.clone();
        Popover::new("friends-popover")
            .anchor(Anchor::BottomRight)
            .offset(px(10.))
            // `trigger` takes only Selectable elements such as Button; the stack is a plain div.
            .trigger_with(move |_, _, _| trigger.into_any_element())
            .content(move |_, window, cx| {
                let popover = cx.entity().downgrade();
                panel.update(cx, |p, _| p.popover = Some(popover));
                // A dialog opened from the panel paints under it, so the panel steps aside.
                if moonglass::dialog::is_open(window, cx) {
                    cx.defer_in(window, |popover, window, cx| popover.dismiss(window, cx));
                }
                moonglass::motion::enter("friends-in", div().child(panel.clone()), 10., window, cx)
            })
    }
}

/// Join when the friend opened their world, Invite when this player's world is open to LAN;
/// the flag tells whether the button stays shown or waits for a hover.
fn friend_action(friend: &Friend, st: &PlayState) -> Option<(Button, bool)> {
    let id = friend.user.id.clone();
    let joinable = friend
        .presence
        .activity
        .as_ref()
        .is_some_and(|a| a.lobby.is_some());
    if joinable && st.in_world_of(friend) {
        return Some((
            Button::new(SharedString::from(format!("leave-{id}")))
                .ghost()
                .size(ButtonSize::Xs)
                .label(t!("friends.leave"))
                .on_click(|_, _, cx| PlayState::global(cx).update(cx, |s, cx| s.leave(cx))),
            true,
        ));
    }
    if joinable {
        let target = friend.clone();
        return Some((
            Button::new(SharedString::from(format!("join-{id}")))
                .outline()
                .size(ButtonSize::Xs)
                .label(t!("friends.join"))
                .disabled(matches!(st.joining, Some(Joining::Connecting(_))))
                .on_click(move |_, _, cx| {
                    let target = target.clone();
                    PlayState::global(cx).update(cx, |s, cx| s.join_friend(&target, cx));
                }),
            true,
        ));
    }
    let (invited, joined) = st.hosting.as_ref().map_or((false, false), |h| {
        (h.invited.contains(&id), h.joined.contains(&id))
    });
    if joined {
        let name = friend.user.shown().to_owned();
        return Some((
            Button::new(SharedString::from(format!("kick-{id}")))
                .ghost()
                .size(ButtonSize::Xs)
                .label(t!("friends.kick_short"))
                .tooltip(t!("friends.kick"))
                .on_click(move |_, window, cx| confirm_kick(id.clone(), name.clone(), window, cx)),
            false,
        ));
    }
    if st.lan.is_none() || !friend.presence.online {
        return None;
    }
    Some((
        Button::new(SharedString::from(format!("invite-{id}")))
            .ghost()
            .size(ButtonSize::Xs)
            .label(if invited {
                t!("friends.invited")
            } else {
                t!("friends.invite")
            })
            .disabled(invited)
            .on_click(move |_, _, cx| {
                let id = id.clone();
                PlayState::global(cx).update(cx, |s, cx| s.invite(id, cx));
            }),
        invited,
    ))
}

/// The world a friend plays: its name and version, and how many are in when it is open.
fn world_line(activity: &Activity, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    h_flex()
        .min_w_0()
        .gap(px(4.))
        .text_size(px(11.))
        .text_color(c.muted)
        .child(div().min_w_0().truncate().child(
            // An instance is often named after its version, "Minecraft 26.3"; say the version once.
            if activity.name.contains(&activity.minecraft) {
                activity.name.clone()
            } else {
                format!("{} · {}", activity.name, activity.minecraft)
            },
        ))
        .when(activity.players > 0, |d| {
            d.child("·")
                .child(icon(assets::USERS, c.muted).size(px(11.)))
                .child(activity.players.to_string())
        })
        .into_any_element()
}

/// A muted title over a group of friends.
fn group_caption(text: SharedString, cx: &App) -> AnyElement {
    div()
        .px(px(6.))
        .pt(px(10.))
        .pb(px(2.))
        .text_size(px(11.))
        .text_color(cx.theme().colors.muted)
        .child(text)
        .into_any_element()
}

/// A slim bar above the friends: who asks what, and the answers.
fn banner(user: &PlayUser, text: SharedString, actions: Vec<AnyElement>, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    h_flex()
        .gap(px(8.))
        .pl(px(8.))
        .pr(px(4.))
        .py(px(4.))
        .rounded(px(8.))
        .border_1()
        .border_color(c.accent.opacity(0.25))
        .bg(c.accent.opacity(0.1))
        .child(avatar(user.shown(), user.image.as_deref(), None, 22., cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .truncate()
                .child(text),
        )
        .children(actions)
        .into_any_element()
}

/// A muted group title that folds the rows under it.
fn fold_heading(
    id: &'static str,
    text: SharedString,
    open: bool,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let c = cx.theme().colors;
    h_flex()
        .id(id)
        .gap(px(4.))
        .px(px(6.))
        .pt(px(6.))
        .pb(px(2.))
        .cursor_pointer()
        .text_size(px(11.))
        .text_color(c.muted)
        .child(text)
        .child(
            icon(
                if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                c.muted,
            )
            .size(px(11.)),
        )
}
