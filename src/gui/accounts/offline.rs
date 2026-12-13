use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window, px,
};
use gpui_base::input::{InputEvent, InputState};
use rust_i18n::t;

use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog::{Back, dialog_frame, field, leave, open};
use crate::gui::widgets::problem;
use moonglass::{Button, ButtonSize, TextField, v_flex};

/// The form behind "Add offline account": just a player name.
pub struct AddOffline {
    name: Entity<InputState>,
    error: Option<SharedString>,
    /// Claiming the nick on BX ID before the account is added.
    busy: bool,
    back: Option<Back>,
    _name: Subscription,
}

impl AddOffline {
    fn new(back: Option<Back>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Steve"));
        name.update(cx, |s, cx| s.focus(window, cx));
        let _name = cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.submit(cx);
            }
        });
        Self {
            name,
            error: None,
            busy: false,
            back,
            _name,
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let name = self.name.read(cx).value().trim().to_string();
        let Ok(account) = riven_launch::accounts::offline(&name) else {
            self.error = Some(t!("accounts.bad_name").into());
            cx.notify();
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let this = cx.entity().downgrade();
        add(account, cx, move |error, cx| {
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match error {
                    Some(error) => {
                        this.error = Some(error);
                        cx.notify();
                    }
                    None => leave(this.back.as_ref(), cx),
                }
            });
        });
    }
}

/// Adds an offline account and calls `done` with the error to show, or none once it is added.
/// Signed in to BX ID, the nick is claimed first: one another BX ID holds cannot be added.
pub(crate) fn add(
    account: riven_format::Account,
    cx: &mut App,
    done: impl FnOnce(Option<SharedString>, &mut App) + 'static,
) {
    fn keep(account: riven_format::Account, cx: &mut App) {
        AppState::global(cx).update(cx, |s, cx| s.add_account(account, cx));
        crate::gui::play::PlayState::global(cx).update(cx, |s, cx| s.sync_nicks(cx));
    }
    let play = crate::gui::play::PlayState::global(cx).read(cx);
    if play.me().is_none() || play.owns(&account.name) {
        // Deferred, so `done` never runs inside the caller's own update.
        cx.defer(move |cx| {
            keep(account, cx);
            done(None, cx);
        });
        return;
    }
    let nick = account.name.clone();
    let claimed = runtime::spawn(async move { riven_play::skins::claim(&nick).await });
    cx.spawn(async move |cx| {
        let Ok(claimed) = claimed.await else {
            return;
        };
        cx.update(|cx| match claimed {
            Err(e @ riven_play::PlayError::Taken(_)) => {
                done(Some(problem::play_error(&e).into()), cx)
            }
            Ok(_) => {
                keep(account, cx);
                done(None, cx);
            }
            // The limit, or BX Team out of reach: the account plays, only without a skin.
            Err(e) => {
                moonglass::toast::show(
                    moonglass::toast::ToastKind::Error,
                    problem::play_error(&e),
                    cx,
                );
                keep(account, cx);
                done(None, cx);
            }
        });
    })
    .detach();
}

impl Render for AddOffline {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = v_flex()
            .gap(px(14.))
            .child(field(
                t!("accounts.player_name"),
                TextField::new(&self.name).invalid(self.error.is_some()),
                cx,
            ))
            .when_some(self.error.clone(), |this, error| {
                this.child(problem::inline(error, cx))
            });
        dialog_frame(
            t!("accounts.add_offline"),
            t!("accounts.offline_hint"),
            body,
            Button::new("add")
                .primary()
                .size(ButtonSize::Md)
                .label(t!("accounts.add"))
                .loading(self.busy)
                .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            self.back.clone(),
            cx,
        )
    }
}

pub fn open_add_offline(window: &mut Window, cx: &mut App) {
    open_add_offline_then(None, window, cx);
}

pub fn open_add_offline_then(back: Option<Back>, window: &mut Window, cx: &mut App) {
    let title = t!("accounts.add_offline");
    open(title, 400., window, cx, |window, cx| {
        AddOffline::new(back, window, cx)
    });
}
