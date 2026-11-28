use gpui::{
    AnyElement, App, AppContext as _, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, px, relative,
};
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, IconName, W_SEMIBOLD, h_flex, v_flex};

use riven_play::PlayError;
use riven_play::id::{self, DeviceCode};
use rust_i18n::t;

use crate::gui::common::runtime;
use crate::gui::play::PlayState;
use crate::gui::play::Status;
use crate::gui::widgets::dialog;
use crate::gui::widgets::dialog::{Back, dialog_frame, leave};
use crate::gui::widgets::problem;
use crate::gui::widgets::tiles;

/// The BX ID account page on the site.
const PROFILE: &str = "https://bxteam.org/account";

/// The BX ID card on the Accounts settings page: who is signed in.
pub fn accounts_card(cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    let play = PlayState::global(cx).read(cx);
    let Some(me) = play.me().cloned() else {
        return crate::gui::settings::card(10., vec![], cx)
            .child(
                h_flex()
                    .gap(px(12.))
                    .px(px(18.))
                    .py(px(14.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(W_SEMIBOLD).child("BX ID"))
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .line_height(relative(1.45))
                                    .child(t!("bxid.pitch").to_string()),
                            ),
                    )
                    .child(
                        Button::new("bxid-sign-in")
                            .primary()
                            .label(t!("bxid.sign_in"))
                            .disabled(play.status == Status::Checking)
                            .on_click(|_, _, cx| open_sign_in(None, cx)),
                    ),
            )
            .into_any_element();
    };
    crate::gui::settings::card(10., vec![], cx)
        .child(
            h_flex()
                .gap(px(12.))
                .px(px(18.))
                .py(px(12.))
                .child(
                    tiles::picture_tile(me.shown(), me.image.as_deref(), 36., 18., cx)
                        .text_color(c.accent),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(W_SEMIBOLD).child(me.shown().to_owned()))
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(me.handle().unwrap_or_else(|| me.email.clone())),
                        ),
                )
                .child(
                    div()
                        .id("bxid-profile")
                        .text_color(c.accent)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .on_click(|_, _, cx| cx.open_url(PROFILE))
                        .child(t!("bxid.profile").to_string()),
                )
                .child(
                    Button::new("bxid-sign-out")
                        .outline()
                        .label(t!("bxid.sign_out"))
                        .on_click(|_, _, cx| {
                            PlayState::global(cx).update(cx, |s, cx| s.sign_out(cx))
                        }),
                ),
        )
        .into_any_element()
}

/// "Sign in with BX ID": shows the code, opens bxteam.org, waits for the approval there.
pub struct SignIn {
    code: Option<DeviceCode>,
    error: Option<(SharedString, SharedString)>,
    back: Option<Back>,
    _task: Option<gpui::Task<()>>,
    polling: Option<runtime::Abort>,
}

impl Drop for SignIn {
    // The poll runs on tokio, which outlives this dialog unless told to stop.
    fn drop(&mut self) {
        if let Some(polling) = self.polling.take() {
            polling.abort();
        }
    }
}

impl SignIn {
    fn new(back: Option<Back>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            code: None,
            error: None,
            back,
            _task: None,
            polling: None,
        };
        this.start(cx);
        this
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.code = None;
        self.error = None;
        if let Some(polling) = self.polling.take() {
            polling.abort();
        }
        let (code_tx, code_rx) = tokio::sync::oneshot::channel();
        let code_tx = std::sync::Mutex::new(Some(code_tx));
        let (signed_in, polling) = runtime::spawn_abortable(async move {
            id::sign_in(move |code| {
                if let Some(tx) = code_tx.lock().ok().and_then(|mut t| t.take()) {
                    let _ = tx.send(code);
                }
            })
            .await
        });
        self.polling = Some(polling);
        self._task = Some(cx.spawn(async move |this, cx| {
            if let Ok(code) = code_rx.await {
                let _ = this.update(cx, |this, cx| {
                    cx.open_url(&code.url);
                    this.code = Some(code);
                    cx.notify();
                });
            }
            let result = signed_in.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Ok(me)) => {
                    PlayState::global(cx).update(cx, |s, cx| s.signed_in(me, cx));
                    leave(this.back.as_ref(), cx);
                }
                Ok(Err(e)) => {
                    tracing::warn!("{e}");
                    this.error = Some(bxid_failure(&e));
                    cx.notify();
                }
                Err(_) => {}
            });
        }));
        cx.notify();
    }
}

/// A failed BX ID sign-in in the player's language; anything unforeseen keeps its own text.
fn bxid_failure(e: &PlayError) -> (SharedString, SharedString) {
    let (title, hint) = match e {
        PlayError::Denied => (t!("bxid.failed.denied"), t!("bxid.failed.denied_hint")),
        PlayError::Expired => (t!("bxid.failed.expired"), t!("bxid.failed.expired_hint")),
        PlayError::Network(_) => (t!("bxid.failed.offline"), t!("bxid.failed.offline_hint")),
        e => (t!("bxid.failed.other"), problem::play_error(e).into()),
    };
    (title.into(), hint.into())
}

impl Render for SignIn {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let waiting = |text: String, cx: &mut Context<Self>| {
            h_flex()
                .gap(px(10.))
                .text_color(c.muted)
                .child(moonglass::motion::spinner(
                    "bxid-wait",
                    moonglass::icon(IconName::Loader, c.muted),
                    cx,
                ))
                .child(text)
        };
        let body = match (&self.error, &self.code) {
            (Some(error), _) => problem::card(error, cx),
            (None, None) => waiting(t!("bxid.requesting").to_string(), cx).into_any_element(),
            (None, Some(code)) => {
                let url = code.url.clone();
                v_flex()
                    .gap(px(12.))
                    .child(dialog::device_code("bxid-copy", code.code.clone(), cx))
                    .child(
                        Button::new("bxid-open")
                            .outline()
                            .size(ButtonSize::Md)
                            .label(t!("bxid.open_again"))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .child(waiting(t!("bxid.waiting").to_string(), cx))
                    .into_any_element()
            }
        };
        let retry = Button::new("bxid-retry")
            .primary()
            .size(ButtonSize::Md)
            .label(t!("accounts.ms_retry"))
            .disabled(self.error.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.start(cx)));
        dialog_frame(
            t!("bxid.sign_in"),
            if self.error.is_none() && self.code.is_some() {
                t!("bxid.hint")
            } else {
                t!("bxid.pitch")
            },
            body,
            retry,
            self.back.clone(),
            cx,
        )
    }
}

pub fn open_sign_in(back: Option<Back>, cx: &mut App) {
    let form = cx.new(|cx| SignIn::new(back, cx));
    dialog::open(form.into(), 420., cx);
}
