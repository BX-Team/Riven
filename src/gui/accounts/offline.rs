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

    /// Signed in to BX ID, the nick is claimed first: one another BX ID holds cannot be added.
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
        let play = crate::gui::play::PlayState::global(cx).read(cx);
        if play.me().is_none() || play.owns(&account.name) {
            return self.add(account, cx);
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let nick = account.name.clone();
        let claimed = runtime::spawn(async move { riven_play::skins::claim(&nick).await });
        cx.spawn(async move |this, cx| {
            let Ok(claimed) = claimed.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match claimed {
                    Err(e @ riven_play::PlayError::Taken(_)) => {
                        this.error = Some(problem::play_error(&e).into());
                        cx.notify();
                    }
                    Ok(_) => this.add(account, cx),
                    // The limit, or BX Team out of reach: the account plays, only without a skin.
                    Err(e) => {
                        moonglass::toast::show(
                            moonglass::toast::ToastKind::Error,
                            problem::play_error(&e),
                            cx,
                        );
                        this.add(account, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn add(&mut self, account: riven_format::Account, cx: &mut Context<Self>) {
        AppState::global(cx).update(cx, |s, cx| s.add_account(account, cx));
        crate::gui::play::PlayState::global(cx).update(cx, |s, cx| s.sync_nicks(cx));
        leave(self.back.as_ref(), cx);
    }
}

impl Render for AddOffline {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = v_flex()
            .gap(px(14.))
            .child(field(
                t!("accounts.player_name"),
                TextField::new(&self.name),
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
    let form = cx.new(|cx| AddOffline::new(back, window, cx));
    open(form.into(), 400., cx);
}
