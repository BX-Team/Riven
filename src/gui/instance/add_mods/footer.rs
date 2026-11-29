use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_base::Popover;
use rust_i18n::t;

use super::{AddMods, kind_word};
use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog::popup_shadow;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    Button, ButtonSize, IconName, Tone, UiText as _, chip, h_flex, icon, motion, v_flex,
};

const QUEUE_WIDTH: f32 = 340.;

impl AddMods {
    /// The queue's button: how many wait, opening the list of them above the footer.
    fn render_queue(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let deps = self.auto_deps();
        let trigger = Button::new("queue-open")
            .outline()
            .size(ButtonSize::Md)
            .child(t!("add_content.queue", n = self.queue.len()).to_string())
            .when(!deps.is_empty(), |b| {
                b.child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.warn)
                        .child(t!("add_content.queue_deps", n = deps.len()).to_string()),
                )
            })
            .child(icon(IconName::ChevronUp, c.muted).size(px(12.)));
        let items = self.queue.clone();
        let deps: Vec<String> = deps.into_iter().map(|n| n.title).collect();
        let add = cx.entity().downgrade();
        Popover::new("queue")
            .anchor(Anchor::BottomRight)
            .offset(px(6.))
            .trigger(trigger)
            .content(move |_, window, cx| {
                let c = cx.theme().colors;
                let rows = items.iter().enumerate().map(|(i, item)| {
                    let key = item.key.clone();
                    let add = add.clone();
                    h_flex()
                        .gap(px(8.))
                        .px(px(8.))
                        .h(px(32.))
                        .rounded(px(6.))
                        .hover(|s| s.bg(c.row))
                        .child(chip(kind_word(Some(item.kind)), Tone::Muted, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(item.title.clone()),
                        )
                        .when(item.version.is_some() || item.link.is_some(), |r| {
                            r.child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(c.muted)
                                    .child(if item.link.is_some() {
                                        t!("add_content.by_link").to_string()
                                    } else {
                                        t!("add_content.pinned").to_string()
                                    }),
                            )
                        })
                        .child(
                            Button::new(("queue-remove", i))
                                .ghost()
                                .size(ButtonSize::Xs)
                                .icon(IconName::Close)
                                .tooltip(t!("add_content.remove"))
                                .on_click(move |_, _, cx| {
                                    let _ = add.update(cx, |add, cx| add.dequeue(&key, cx));
                                }),
                        )
                });
                let clear = add.clone();
                let panel = v_flex()
                    .ui_text(cx)
                    .w(px(QUEUE_WIDTH))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .shadow(popup_shadow(cx))
                    .child(
                        v_flex()
                            .id("queue-list")
                            .max_h(px(320.))
                            .overflow_y_scroll()
                            .p(px(4.))
                            .gap(px(1.))
                            .children(rows),
                    )
                    .when(!deps.is_empty(), |panel| {
                        panel.child(
                            div()
                                .px(px(12.))
                                .py(px(8.))
                                .border_t_1()
                                .border_color(c.border)
                                .text_size(px(12.))
                                .text_color(c.warn)
                                .child(
                                    t!("add_content.queue_with", names = deps.join(", "))
                                        .to_string(),
                                ),
                        )
                    })
                    .child(
                        h_flex()
                            .px(px(8.))
                            .py(px(6.))
                            .border_t_1()
                            .border_color(c.border)
                            .child(
                                Button::new("queue-clear")
                                    .ghost()
                                    .label(t!("add_content.clear_queue"))
                                    .on_click(move |_, window, cx| {
                                        let _ = clear.update(cx, |add, cx| {
                                            add.queue.clear();
                                            cx.notify();
                                        });
                                        window.refresh();
                                    }),
                            ),
                    );
                motion::enter("queue-in", panel, 6., window, cx)
            })
            .into_any_element()
    }

    /// The bar at the bottom: files, what happened, the queue and installing it; always one line high.
    pub(super) fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let middle: AnyElement = match (&self.progress, &self.status) {
            (Some((done, total, title)), _) => h_flex()
                .gap(px(8.))
                .min_w_0()
                .text_color(c.muted)
                .child(motion::spinner(
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(
                    div().min_w_0().truncate().child(
                        t!(
                            "add_mods.progress",
                            done = done + 1,
                            total = total,
                            name = title
                        )
                        .to_string(),
                    ),
                )
                .into_any_element(),
            (None, Some(text)) => {
                let problems: SharedString = self
                    .problems
                    .iter()
                    .map(|p| p.as_ref())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .into();
                div()
                    .id("add-content-status")
                    .min_w_0()
                    .truncate()
                    .text_color(c.ok)
                    .when(!self.problems.is_empty(), |d| {
                        d.tooltip(moonglass::tooltip(problems))
                    })
                    .child(text.clone())
                    .into_any_element()
            }
            _ => div()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(c.muted)
                .child(t!("add_content.drop_hint").to_string())
                .into_any_element(),
        };
        let total = self.queue.len() + self.auto_deps().len();
        h_flex()
            .flex_none()
            .h(px(62.))
            .gap(px(12.))
            .pl(px(24.))
            .pr(px(20.))
            .border_t_1()
            .border_color(c.border)
            .bg(c.panel)
            .child(
                Button::new("from-file")
                    .outline()
                    .size(ButtonSize::Md)
                    .icon(IconName::Folder)
                    .label(t!("add_content.from_file"))
                    .disabled(self.installing)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dropping = true;
                        cx.notify();
                    })),
            )
            .child(div().flex_1().min_w_0().child(middle))
            .map(|row| match (self.abort.clone(), self.queue.is_empty()) {
                (Some(abort), _) => row.child(
                    Button::new("stop-install")
                        .outline()
                        .size(ButtonSize::Md)
                        .label(t!("common.stop"))
                        .on_click(move |_, _, _| abort.abort()),
                ),
                (None, true) => row.child(
                    Button::new("done")
                        .outline()
                        .size(ButtonSize::Md)
                        .label(t!("add_mods.done"))
                        .on_click(|_, _, cx| {
                            AppState::global(cx).update(cx, |s, cx| s.close_modal(cx))
                        }),
                ),
                (None, false) => row.child(self.render_queue(cx)).child(
                    Button::new("install-queue")
                        .primary()
                        .size(ButtonSize::Md)
                        .icon(IconName::Download)
                        .label(t!("add_content.install_n", n = total))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.install_queue(window, cx)),
                        ),
                ),
            })
            .into_any_element()
    }
}
