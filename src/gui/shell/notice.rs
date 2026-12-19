use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
    relative,
};
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, IconName, h_flex, icon};
use riven_launch::update;
use riven_play::notice::{self, Notice, Tone};
use rust_i18n::t;

use super::updater;
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::play::PlayState;

const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// What BX Team announces, and the announcement the player closed.
#[derive(Default)]
pub struct Notices {
    current: Option<Notice>,
    closed: Option<Notice>,
}

impl AppState {
    /// Asks BX Team for its notice now and every [`CHECK_EVERY`]; with BX ID off nothing is asked or shown.
    pub fn watch_notices(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(enabled) = this.update(cx, |s, _| !s.settings.bxid_off) else {
                    return;
                };
                let found = if enabled {
                    runtime::spawn(notice::fetch()).await
                } else {
                    Ok(Ok(None))
                };
                match found {
                    Ok(Ok(found)) => {
                        let _ = this.update(cx, |s, cx| {
                            if s.notices.current != found {
                                s.notices.current = found;
                                cx.notify();
                            }
                        });
                    }
                    Ok(Err(e)) => tracing::warn!("notice: {e}"),
                    Err(_) => {}
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        })
        .detach();
    }
}

/// The strips under the title bar: this version is too old, and the announcement.
pub fn strips(cx: &App) -> Vec<AnyElement> {
    let notices = &AppState::global(cx).read(cx).notices;
    let Some(notice) = notices.current.as_ref().filter(|_| PlayState::enabled(cx)) else {
        return Vec::new();
    };
    let mut strips = Vec::new();
    if notice.min_version.as_deref().is_some_and(update::is_newer) {
        let button = Button::new("notice-update")
            .primary()
            .label(t!("notice.update"))
            .on_click(|_, window, cx| updater::check_or_open(window, cx));
        strips.push(strip(
            Tone::Warning,
            t!("notice.unsupported", version = update::CURRENT).into(),
            vec![button],
            cx,
        ));
    }
    if let Some(text) = notice.message(&rust_i18n::locale())
        && notices.closed.as_ref() != Some(notice)
    {
        let mut buttons = Vec::new();
        if let Some(url) = notice.link().map(str::to_owned) {
            buttons.push(
                Button::new("notice-more")
                    .outline()
                    .icon(IconName::ExternalLink)
                    .label(t!("notice.more"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        buttons.push(
            Button::new("notice-close")
                .ghost()
                .icon(IconName::Close)
                .tooltip(t!("common.close"))
                .on_click(|_, _, cx| {
                    AppState::global(cx).update(cx, |s, cx| {
                        s.notices.closed = s.notices.current.clone();
                        cx.notify();
                    })
                }),
        );
        strips.push(strip(notice.tone, text.to_owned().into(), buttons, cx));
    }
    strips
}

fn strip(tone: Tone, text: SharedString, buttons: Vec<Button>, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    let warning = tone == Tone::Warning;
    let (name, color) = if warning {
        (IconName::Alert, c.warn)
    } else {
        (IconName::Info, c.text2)
    };
    h_flex()
        .flex_none()
        .w_full()
        .gap(px(10.))
        .px(px(14.))
        .py(px(7.))
        .bg(c.panel)
        .when(warning, |d| d.bg(c.warn.opacity(0.1)))
        .border_b_1()
        .border_color(c.border)
        .child(icon(name, color).size(px(15.)).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .line_height(relative(1.4))
                .child(text),
        )
        .children(buttons)
        .into_any_element()
}
