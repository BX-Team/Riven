use std::path::PathBuf;
use std::time::Duration;

use crate::gui::widgets::filters::category_label;
use crate::gui::widgets::markdown;
use crate::gui::widgets::modrinth::{compact, logo};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
    relative,
};
use riven_format::{Kind, LoaderKind};
use riven_sources::{Channel, Hit};
use rust_i18n::t;

use super::list::action_label;
use super::{AddMods, Fetched, Fit, Need, Page, State, kind_tab, kind_word, support_label};
use crate::gui::common::time;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    Button, ButtonSize, Dropdown, IconName, MenuItem, Tone, chip, h_flex, icon, motion, v_flex,
};

/// Everything the details panel shows, compared to skip drawing it again.
#[derive(Clone, PartialEq)]
pub(super) struct Shown {
    pub(super) hit: Hit,
    pub(super) icon: Option<PathBuf>,
    pub(super) page: Option<Fetched<Page>>,
    pub(super) fit: Option<Fetched<Fit>>,
    pub(super) state: State,
    pub(super) busy: bool,
    pub(super) version: Option<String>,
    pub(super) needs: Vec<(Need, State)>,
    /// The newer version an update would bring.
    pub(super) newer: Option<String>,
    pub(super) kind: Kind,
    pub(super) loader: Option<LoaderKind>,
    pub(super) minecraft: String,
}

/// The project page on the right; a view of its own so hovering the list does not relay it out.
pub(super) struct Details {
    pub(super) add: WeakEntity<AddMods>,
    pub(super) shown: Option<Shown>,
    pub(super) width: f32,
}

impl Render for Details {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let panel = v_flex()
            .id("add-content-details")
            .w(px(self.width))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .px(px(20.))
            .pt(px(16.))
            .pb(px(20.))
            .gap(px(14.));
        let Some(shown) = &self.shown else {
            return panel
                .justify_center()
                .items_center()
                .text_color(c.muted)
                .child(t!("add_content.pick_one").to_string())
                .into_any_element();
        };
        let hit = &shown.hit;
        let ready = match &shown.page {
            Some(Fetched::Ready(Page(page))) => Some(page.clone()),
            _ => None,
        };
        let slug = ready
            .as_ref()
            .map(|p| p.slug.clone())
            .unwrap_or_else(|| hit.slug.clone());
        let stats = match &ready {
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
        let toggled = hit.clone();
        let kind = shown.kind;
        let (_, glyph) = action_label(shown.state);
        let big: SharedString = match shown.state {
            State::Add => t!("add_content.to_queue").into(),
            State::Queued => t!("add_content.queued_remove").into(),
            State::Update => t!(
                "add_content.update_to",
                version = shown.newer.clone().unwrap_or_default()
            )
            .into(),
            State::Installed => t!("add_content.installed_open", tab = kind_tab(kind)).into(),
            State::Incompatible => match shown.loader {
                Some(loader) if kind == Kind::Mod => t!(
                    "add_content.incompatible_with",
                    target = format!(
                        "{} {}",
                        crate::gui::common::labels::loader_display(loader),
                        shown.minecraft
                    )
                )
                .into(),
                _ => t!("add_content.incompatible_with", target = shown.minecraft).into(),
            },
        };
        let action = Button::new("details-action")
            .size(ButtonSize::Md)
            .icon(glyph)
            .label(big)
            .flex_1()
            .map(|b| match shown.state {
                State::Add | State::Update => b.primary().disabled(shown.busy),
                State::Queued => b.outline().disabled(shown.busy),
                State::Installed => b.outline(),
                State::Incompatible => b.ghost().disabled(true),
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                let toggled = toggled.clone();
                let _ = this.add.update(cx, |add, cx| match add.state_of(&toggled) {
                    State::Installed => add.open_tab(kind, window, cx),
                    _ => add.toggle(&toggled, cx),
                });
            }));
        let fact = |name: SharedString, value: SharedString| {
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(11.)).text_color(c.muted).child(name))
                .child(div().mt(px(3.)).truncate().child(value))
        };
        panel
            .child(
                h_flex()
                    .gap(px(14.))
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
                                    .mt(px(3.))
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .child(format!("{} · {stats}", hit.author)),
                            ),
                    ),
            )
            .child(
                h_flex().gap(px(8.)).child(action).child(
                    Button::new("details-open")
                        .outline()
                        .size(ButtonSize::Md)
                        .icon(IconName::ExternalLink)
                        .tooltip(t!("add_mods.open_page"))
                        .on_click(move |_, _, cx| {
                            cx.open_url(&format!("https://modrinth.com/project/{slug}"))
                        }),
                ),
            )
            .when(
                shown.state != State::Installed && shown.state != State::Incompatible,
                |col| col.child(self.render_versions(shown, cx)),
            )
            .when(!shown.needs.is_empty(), |col| {
                col.child(self.render_needs(shown, cx))
            })
            .when_some(ready.clone(), |col, page| {
                col.child(
                    h_flex()
                        .gap(px(8.))
                        .p(px(12.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(c.border)
                        .bg(c.bg)
                        .child(fact(
                            t!("add_mods.client").into(),
                            support_label(page.client),
                        ))
                        .child(fact(
                            t!("add_mods.server").into(),
                            support_label(page.server),
                        ))
                        .child(fact(
                            t!("add_mods.license").into(),
                            page.license.clone().unwrap_or_else(|| "—".into()).into(),
                        )),
                )
            })
            .child(
                div()
                    .text_color(c.text2)
                    .line_height(relative(1.5))
                    .child(hit.description.clone()),
            )
            .map(|col| match (&shown.page, ready) {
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
                    col.when(!page.categories.is_empty(), |col| {
                        col.child(h_flex().flex_wrap().gap(px(6.)).children(
                            page.categories.iter().map(|cat| {
                                div()
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .bg(c.row)
                                    .text_size(px(11.))
                                    .text_color(c.text2)
                                    .child(category_label(cat))
                            }),
                        ))
                    })
                    .when(!page.links.is_empty(), |col| {
                        col.child(h_flex().flex_wrap().gap(px(6.)).children(links))
                    })
                    .child(div().h(px(1.)).bg(c.border))
                    .children(markdown::view(&page.about, cx))
                }
                (Some(Fetched::Failed), _) => col.child(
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
            .into_any_element()
    }
}

impl Details {
    /// The version to install: the best one for the instance, or one picked from the list.
    fn render_versions(&self, shown: &Shown, cx: &mut Context<Self>) -> gpui::AnyElement {
        let c = cx.theme().colors;
        let label = div()
            .text_size(px(12.))
            .text_color(c.muted)
            .child(t!("add_content.version_for", minecraft = shown.minecraft).to_string());
        let control: gpui::AnyElement = match &shown.fit {
            Some(Fetched::Ready(fit)) if !fit.versions.is_empty() => {
                let best: SharedString = "".into();
                let items = std::iter::once(MenuItem::new(
                    best.clone(),
                    t!("add_content.best_version", minecraft = shown.minecraft),
                ))
                .chain(fit.versions.iter().map(|v| {
                    let mut text = v.number.clone();
                    if v.channel != Channel::Release {
                        text.push_str(&format!(" · {:?}", v.channel).to_lowercase());
                    }
                    MenuItem::new(v.id.clone(), text)
                }))
                .collect();
                let project = shown.hit.id.clone();
                let add = self.add.clone();
                Dropdown::new(
                    "details-version",
                    items,
                    Some(shown.version.clone().map_or(best, SharedString::from)),
                    move |picked, _, cx| {
                        let version = (!picked.is_empty()).then(|| picked.to_string());
                        let _ = add.update(cx, |add, cx| add.pick_version(&project, version, cx));
                    },
                )
                .width(px(self.width - 40.))
                .into_any_element()
            }
            Some(Fetched::Loading) | None => h_flex()
                .gap(px(8.))
                .text_color(c.muted)
                .child(motion::spinner(
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(t!("new_instance.loading_versions").to_string())
                .into_any_element(),
            _ => div()
                .text_color(c.muted)
                .child(t!("add_content.no_versions", minecraft = shown.minecraft).to_string())
                .into_any_element(),
        };
        v_flex()
            .gap(px(6.))
            .child(label)
            .child(control)
            .into_any_element()
    }

    /// What the project requires, and whether each is there, queued or added along with it.
    fn render_needs(&self, shown: &Shown, cx: &mut Context<Self>) -> gpui::AnyElement {
        let c = cx.theme().colors;
        let queued = shown.state == State::Queued;
        let rows = shown.needs.iter().map(|(need, state)| {
            let (text, color) = match state {
                State::Installed => (t!("add_content.need_installed"), c.ok),
                State::Queued => (t!("add_content.need_queued"), c.warn),
                _ if queued => (t!("add_content.need_queued"), c.warn),
                _ => (t!("add_content.need_auto"), c.warn),
            };
            h_flex()
                .gap(px(10.))
                .child(chip(kind_word(need.kind), Tone::Muted, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(need.title.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(color)
                        .child(text.to_string()),
                )
        });
        v_flex()
            .gap(px(8.))
            .px(px(14.))
            .py(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(c.border)
            .bg(c.bg)
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text2)
                    .child(t!("add_content.needs").to_string()),
            )
            .children(rows)
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .line_height(relative(1.45))
                    .child(t!("add_content.needs_about").to_string()),
            )
            .into_any_element()
    }
}
