use std::time::Duration;

use gpui::{
    Anchor, AnyElement, Context, FontWeight, IntoElement, ParentElement as _, Styled as _, div, px,
    relative,
};
use gpui_base::Popover;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, IconName, W_SEMIBOLD, h_flex, icon, motion, v_flex};

use crate::common::assets;
use crate::data::{INSTANCES, LOG, STEPS};
use crate::instance::quick_play::quick_menu;
use crate::settings::Page;
use crate::shell::app::Demo;
use crate::shell::app::Route;
use crate::shell::app::friends_stack;

#[derive(Clone, PartialEq)]
pub(crate) enum Phase {
    Idle,
    Working { step: usize },
    Running,
}

impl Demo {
    pub(crate) fn phase(&self, ix: usize) -> Phase {
        match &self.launch {
            Some((at, phase)) if *at == ix => phase.clone(),
            _ => Phase::Idle,
        }
    }

    /// Walks through the steps a real launch reports, then "runs" and prints a log.
    pub(crate) fn play(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.launch.is_some() {
            return;
        }
        self.launch = Some((ix, Phase::Working { step: 0 }));
        self.log = Some((ix, Vec::new()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            for step in 1..STEPS.len() {
                cx.background_executor()
                    .timer(Duration::from_millis(650))
                    .await;
                let going = this.update(cx, |this, cx| {
                    let on = matches!(this.launch, Some((at, Phase::Working { .. })) if at == ix);
                    if on {
                        this.launch = Some((ix, Phase::Working { step }));
                        cx.notify();
                    }
                    on
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
            cx.background_executor()
                .timer(Duration::from_millis(650))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.launch = Some((ix, Phase::Running));
                cx.notify();
            });
            for line in LOG {
                cx.background_executor()
                    .timer(Duration::from_millis(180))
                    .await;
                let running = this.update(cx, |this, cx| {
                    let on = matches!(this.launch, Some((at, Phase::Running)) if at == ix);
                    if on && let Some((_, log)) = &mut this.log {
                        log.push(line);
                        cx.notify();
                    }
                    on
                });
                if !matches!(running, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.launch = None;
        cx.notify();
    }

    pub(crate) fn render_bar(&self, ix: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let instance = &INSTANCES[ix];
        let line = |text: String, color| {
            div()
                .text_size(px(12.))
                .text_color(color)
                .truncate()
                .child(text)
        };
        let phase = self.phase(ix);
        let status = match &phase {
            Phase::Idle => match instance.pack {
                Some(version) => line(format!("{version} — the latest release"), c.ok),
                None => line(instance.played.to_owned(), c.muted),
            }
            .into_any_element(),
            Phase::Working { step } => {
                let done = (*step + 1) as f32 / STEPS.len() as f32;
                v_flex()
                    .gap(px(6.))
                    .child(line(STEPS[*step].to_owned(), c.text2))
                    .child(
                        div().h(px(4.)).w_full().rounded(px(2.)).bg(c.row).child(
                            div()
                                .h_full()
                                .w(relative(done))
                                .rounded(px(2.))
                                .bg(c.accent),
                        ),
                    )
                    .into_any_element()
            }
            Phase::Running => {
                line("Running · the log is in the Logs tab".to_owned(), c.ok).into_any_element()
            }
        };
        let button = match phase {
            Phase::Idle => {
                let busy = self.launch.is_some();
                let this = cx.entity();
                let quick = Popover::new("quick-play-popover")
                    .anchor(Anchor::BottomRight)
                    .offset(px(10.))
                    .trigger(
                        Button::new("quick-play")
                            .primary()
                            .size(ButtonSize::Lg)
                            .w(px(34.))
                            .px(px(0.))
                            .rounded_l(px(0.))
                            .icon(IconName::ChevronUp)
                            .tooltip("Open a world or join a server")
                            .disabled(busy),
                    )
                    .content(move |_, window, cx| {
                        let popover = cx.entity();
                        let panel = quick_menu(&this, ix, popover, window, cx);
                        motion::enter("quick-play-in", panel, 10., window, cx)
                    });
                return self
                    .bar_frame(
                        ix,
                        status,
                        h_flex()
                            .flex_none()
                            .child(
                                Button::new("play")
                                    .primary()
                                    .size(ButtonSize::Lg)
                                    .rounded_r(px(0.))
                                    .icon(IconName::Play)
                                    .label("Play")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, _, cx| this.play(ix, cx))),
                            )
                            .child(div().w(px(1.)).h(px(44.)).bg(c.on_accent.opacity(0.25)))
                            .child(quick)
                            .into_any_element(),
                        cx,
                    )
                    .into_any_element();
            }
            Phase::Working { .. } => Button::new("cancel")
                .outline()
                .size(ButtonSize::Lg)
                .icon(IconName::Close)
                .label("Cancel")
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
            Phase::Running => Button::new("stop")
                .outline()
                .size(ButtonSize::Lg)
                .icon(IconName::Stop)
                .label("Stop")
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
        };
        self.bar_frame(ix, status, button.into_any_element(), cx)
            .into_any_element()
    }

    fn bar_frame(
        &self,
        ix: usize,
        status: AnyElement,
        button: AnyElement,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let c = cx.theme().colors;
        let instance = &INSTANCES[ix];
        let loader = match instance.loader {
            Some((name, version)) => format!("{} · {name} {version}", instance.minecraft),
            None => format!("{} · Vanilla", instance.minecraft),
        };
        let mark = if instance.loader.is_some() {
            assets::FABRIC
        } else {
            assets::VANILLA
        };
        h_flex()
            .flex_none()
            .min_h(px(72.))
            .gap(px(20.))
            .px(px(18.))
            .py(px(12.))
            .border_t_1()
            .border_color(c.border)
            .bg(c.panel)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(44.))
                            .flex_none()
                            .rounded(px(9.))
                            .bg(c.sel)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::Custom(mark), c.accent).size(px(22.))),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(W_SEMIBOLD)
                                    .text_size(px(14.))
                                    .truncate()
                                    .child(instance.name),
                            )
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .truncate()
                                    .child(loader),
                            ),
                    ),
            )
            .child(div().flex_1().min_w_0().child(status))
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(10.))
                    .child(friends_stack(cx))
                    .child(
                        Button::new("account")
                            .outline()
                            .h(px(40.))
                            .rounded(px(8.))
                            .gap(px(8.))
                            .child(
                                div()
                                    .size(px(22.))
                                    .rounded(px(5.))
                                    .bg(c.sel)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.accent)
                                    .child("S"),
                            )
                            .child(div().child("Steve"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.navigate(Route::Settings(Page::Accounts), window, cx)
                            })),
                    )
                    .child(button),
            )
    }
}
