use std::time::Duration;

use crate::gui::widgets::markdown::{self};
use crate::gui::widgets::modrinth::{compact, logo};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
    relative,
};
use riven_format::Kind;
use rust_i18n::t;

use super::{AddMods, DETAILS_WIDTH, Job, Page, Shown, copy, support_label};
use crate::gui::common::time;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, IconName, h_flex, icon, motion, v_flex};

/// The project page on the right; a view of its own so hovering the list does not relay it out.
pub(super) struct Details {
    pub(super) add: WeakEntity<AddMods>,
    pub(super) kind: Kind,
    pub(super) shown: Option<Shown>,
    pub(super) height: f32,
}

impl Render for Details {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = self.height;
        let c = cx.theme().colors;
        let panel = v_flex()
            .id("add-mods-details")
            .w(px(DETAILS_WIDTH))
            .flex_none()
            .h(px(height))
            .overflow_y_scroll()
            .pl(px(16.))
            .border_l_1()
            .border_color(c.border);
        let Some(shown) = &self.shown else {
            return panel
                .justify_center()
                .items_center()
                .text_color(c.muted)
                .child(copy(self.kind, "pick_one"))
                .into_any_element();
        };
        let hit = &shown.hit;
        let (installed, installing, selected) = (shown.installed, shown.installing, shown.selected);
        let page = shown.page.as_ref();
        let ready = match page {
            Some(Page::Ready(ready)) => Some(&**ready),
            _ => None,
        };
        let slug = ready
            .map(|p| p.slug.clone())
            .unwrap_or_else(|| hit.slug.clone());
        let project = hit.id.clone();
        let title = hit.title.clone();
        let toggled = hit.clone();
        let action = match (installed, installing) {
            (true, _) => Button::new("details-install")
                .icon(IconName::Check)
                .label(t!("add_mods.installed"))
                .disabled(true),
            (false, true) => Button::new("details-install")
                .label(t!("add_mods.installing"))
                .disabled(true),
            (false, false) => Button::new("details-install")
                .primary()
                .icon(IconName::Plus)
                .label(t!("add_mods.install"))
                .disabled(shown.busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let job = Job::Projects(vec![(project.clone(), title.clone())]);
                    let key = project.clone();
                    let _ = this.add.update(cx, |add, cx| add.run(job, key, window, cx));
                })),
        };
        let stats = match ready {
            Some(page) => {
                let updated = riven_launch::parse_rfc3339(&page.updated)
                    .map(|secs| time::ago(std::time::UNIX_EPOCH + Duration::from_secs(secs)));
                let mut parts = vec![
                    format!("↓ {}", compact(page.downloads)),
                    format!("♥ {}", compact(page.followers)),
                ];
                parts.extend(updated.map(|u| t!("add_mods.updated", when = u).to_string()));
                parts.join(" · ")
            }
            None => format!("↓ {}", compact(hit.downloads)),
        };
        let chip = |text: String| {
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(10.))
                .bg(c.row)
                .text_size(px(11.))
                .text_color(c.text2)
                .child(text)
        };
        let fact = |label: SharedString, value: SharedString| {
            h_flex()
                .gap(px(8.))
                .text_size(px(12.))
                .child(
                    div()
                        .w(px(90.))
                        .flex_none()
                        .text_color(c.muted)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(value))
        };
        panel
            .gap(px(12.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(logo(shown.icon.as_ref(), 56., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(16.))
                                    .line_height(relative(1.3))
                                    .child(hit.title.clone()),
                            )
                            .child(
                                div()
                                    .text_color(c.muted)
                                    .child(t!("add_mods.by", author = hit.author).to_string()),
                            )
                            .child(div().text_size(px(12.)).text_color(c.muted).child(stats)),
                    ),
            )
            .child(
                div()
                    .text_color(c.text2)
                    .line_height(relative(1.5))
                    .child(hit.description.clone()),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(action)
                    .when(!installed, |row| {
                        row.child(
                            Button::new("details-select")
                                .icon(if selected {
                                    IconName::Check
                                } else {
                                    IconName::Plus
                                })
                                .label(if selected {
                                    t!("add_mods.selected")
                                } else {
                                    t!("add_mods.select")
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let _ = this.add.update(cx, |add, cx| add.toggle(&toggled, cx));
                                })),
                        )
                    })
                    .child(
                        Button::new("details-open")
                            .ghost()
                            .icon(IconName::Compass)
                            .tooltip(t!("add_mods.open_page"))
                            .on_click(move |_, _, cx| {
                                cx.open_url(&format!("https://modrinth.com/project/{slug}"))
                            }),
                    ),
            )
            .map(|col| match (page, ready) {
                (_, Some(page)) => {
                    let links = page.links.iter().enumerate().map(|(i, (label, url))| {
                        let url = url.clone();
                        Button::new(("details-link", i))
                            .size(ButtonSize::Xs)
                            .label(match *label {
                                "source" => t!("add_mods.link_source"),
                                "issues" => t!("add_mods.link_issues"),
                                "wiki" => t!("add_mods.link_wiki"),
                                _ => "Discord".into(),
                            })
                            .on_click(move |_, _, cx| cx.open_url(&url))
                    });
                    col.child(
                        h_flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .children(page.categories.iter().map(|c| chip(c.clone()))),
                    )
                    .child(
                        v_flex()
                            .gap(px(4.))
                            .child(fact(
                                t!("add_mods.client").into(),
                                support_label(page.client),
                            ))
                            .child(fact(
                                t!("add_mods.server").into(),
                                support_label(page.server),
                            ))
                            .when_some(page.license.clone(), |col, l| {
                                col.child(fact(t!("add_mods.license").into(), l.into()))
                            }),
                    )
                    .when(!page.links.is_empty(), |col| {
                        col.child(h_flex().flex_wrap().gap(px(6.)).children(links))
                    })
                    .child(div().h(px(1.)).bg(c.border))
                    .children(markdown::view(&page.about, cx))
                }
                (Some(Page::Failed), _) => col.child(
                    div()
                        .text_color(c.muted)
                        .child(t!("add_mods.page_failed").to_string()),
                ),
                _ => col.child(
                    h_flex()
                        .gap(px(8.))
                        .text_color(c.muted)
                        .child(motion::spinner(
                            "page-spinner",
                            icon(IconName::Loader, c.muted).size(px(14.)),
                            cx,
                        ))
                        .child(t!("add_mods.loading_page").to_string()),
                ),
            })
            .child(div().h(px(8.)))
            .into_any_element()
    }
}
