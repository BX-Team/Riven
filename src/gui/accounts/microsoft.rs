use gpui::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window, px,
};
use rust_i18n::t;

use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog::{Back, device_code, dialog_frame, leave, open};
use crate::gui::widgets::problem;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, h_flex, v_flex};

/// "Sign in with Microsoft": shows the device code, waits for the player to enter it.
pub struct AddMicrosoft {
    code: Option<riven_launch::accounts::DeviceCode>,
    error: Option<Failure>,
    back: Option<Back>,
    _task: Option<gpui::Task<()>>,
}

impl AddMicrosoft {
    fn new(back: Option<Back>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            code: None,
            error: None,
            back,
            _task: None,
        };
        this.start(cx);
        this
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.code = None;
        self.error = None;
        self._task = Some(sign_in(
            "ms-copy",
            cx,
            |this, code, cx| {
                this.code = Some(code);
                cx.notify();
            },
            |this, result, cx| match result {
                Ok(()) => leave(this.back.as_ref(), cx),
                Err(error) => {
                    this.error = Some(error);
                    cx.notify();
                }
            },
        ));
        cx.notify();
    }
}

/// A failed sign-in's title and what to do about it.
pub(crate) type Failure = (SharedString, SharedString);

/// Signs in with Microsoft: `code` gets the device code, copied for button `copy_id` and opened in
/// the browser; `done` hears the account or why not. Dropping the task stops listening.
pub(crate) fn sign_in<V: 'static>(
    copy_id: &'static str,
    cx: &mut Context<V>,
    code: impl FnOnce(&mut V, riven_launch::accounts::DeviceCode, &mut Context<V>) + 'static,
    done: impl FnOnce(&mut V, Result<(), Failure>, &mut Context<V>) + 'static,
) -> gpui::Task<()> {
    let (code_tx, code_rx) = tokio::sync::oneshot::channel();
    let code_tx = std::sync::Mutex::new(Some(code_tx));
    let signed_in = runtime::spawn(async move {
        riven_launch::accounts::sign_in(move |code| {
            if let Some(tx) = code_tx.lock().ok().and_then(|mut t| t.take()) {
                let _ = tx.send(code);
            }
        })
        .await
    });
    cx.spawn(async move |this, cx| {
        if let Ok(device) = code_rx.await {
            let _ = this.update(cx, |this, cx| {
                let view = cx.entity_id();
                moonglass::copy::copy(copy_id.into(), device.code.clone(), view, cx);
                cx.open_url(&device.url);
                code(this, device, cx);
            });
        }
        let result = signed_in.await;
        let _ = this.update(cx, |this, cx| match result {
            Ok(Ok(account)) => {
                AppState::global(cx).update(cx, |s, cx| s.add_account(account, cx));
                done(this, Ok(()), cx);
            }
            Ok(Err(e)) => {
                tracing::warn!("{e}");
                done(this, Err(ms_failure(&e)), cx);
            }
            Err(_) => {}
        });
    })
}

/// A failed Microsoft sign-in in the player's language; anything unforeseen keeps its own text.
fn ms_failure(e: &riven_launch::LaunchError) -> Failure {
    use riven_launch::LaunchError;
    use riven_launch::accounts::Refusal;
    let (title, hint) = match e {
        LaunchError::SignInRefused(Refusal::Declined) => (
            t!("accounts.ms_failed.declined"),
            t!("accounts.ms_failed.declined_hint"),
        ),
        LaunchError::SignInRefused(Refusal::Expired) => (
            t!("accounts.ms_failed.expired"),
            t!("accounts.ms_failed.expired_hint"),
        ),
        LaunchError::SignInRefused(Refusal::NoXbox) => (
            t!("accounts.ms_failed.no_xbox"),
            t!("accounts.ms_failed.no_xbox_hint"),
        ),
        LaunchError::SignInRefused(Refusal::Region) => (
            t!("accounts.ms_failed.region"),
            t!("accounts.ms_failed.region_hint"),
        ),
        LaunchError::SignInRefused(Refusal::Adult) => (
            t!("accounts.ms_failed.adult"),
            t!("accounts.ms_failed.adult_hint"),
        ),
        LaunchError::SignInRefused(Refusal::Child) => (
            t!("accounts.ms_failed.child"),
            t!("accounts.ms_failed.child_hint"),
        ),
        LaunchError::SignInRefused(Refusal::NotApproved) => (
            t!("accounts.ms_failed.not_approved"),
            t!("accounts.ms_failed.not_approved_hint"),
        ),
        LaunchError::SignInRefused(Refusal::NoMinecraft) => (
            t!("accounts.ms_failed.no_minecraft"),
            t!("accounts.ms_failed.no_minecraft_hint"),
        ),
        LaunchError::SignInOffline(_) => (
            t!("accounts.ms_failed.offline"),
            t!("accounts.ms_failed.offline_hint"),
        ),
        e => (t!("accounts.ms_failed.other"), e.to_string().into()),
    };
    (title.into(), hint.into())
}

impl Render for AddMicrosoft {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let body = match (&self.error, &self.code) {
            (Some(error), _) => problem::card(error, cx),
            (None, None) => h_flex()
                .gap(px(10.))
                .text_color(c.muted)
                .child(moonglass::motion::spinner(
                    "ms-wait",
                    moonglass::icon(moonglass::IconName::Loader, c.muted),
                    cx,
                ))
                .child(t!("accounts.ms_requesting").to_string())
                .into_any_element(),
            (None, Some(code)) => {
                let url = code.url.clone();
                v_flex()
                    .gap(px(12.))
                    .child(device_code("ms-copy", code.code.clone(), cx))
                    .child(
                        Button::new("ms-open")
                            .outline()
                            .size(ButtonSize::Md)
                            .label(t!("accounts.ms_open"))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .text_color(c.muted)
                            .child(moonglass::motion::spinner(
                                "ms-wait",
                                moonglass::icon(moonglass::IconName::Loader, c.muted),
                                cx,
                            ))
                            .child(t!("accounts.ms_waiting").to_string()),
                    )
                    .into_any_element()
            }
        };
        let retry = Button::new("ms-retry")
            .primary()
            .size(ButtonSize::Md)
            .label(t!("accounts.ms_retry"))
            .disabled(self.error.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.start(cx)));
        // "Already copied" only holds while a code is on screen.
        let description = match (&self.error, &self.code) {
            (None, Some(_)) => t!("accounts.ms_hint"),
            _ => t!("accounts.ms_about"),
        };
        dialog_frame(
            t!("accounts.add_microsoft"),
            description,
            body,
            retry,
            self.back.clone(),
            cx,
        )
    }
}

pub fn open_add_microsoft(cx: &mut App) {
    open_add_microsoft_then(None, cx);
}

pub fn open_add_microsoft_then(back: Option<Back>, cx: &mut App) {
    let form = cx.new(|cx| AddMicrosoft::new(back, cx));
    open(form.into(), 420., cx);
}
