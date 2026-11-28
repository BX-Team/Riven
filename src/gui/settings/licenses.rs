use std::sync::OnceLock;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, UniformListScrollHandle, Window, div, px, relative, uniform_list,
};
use gpui_base::input::{InputEvent, InputState};
use rust_i18n::t;

use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, IconName, TextField, Tone, chip, h_flex, scrollbar, v_flex};

const WIDTH: f32 = 860.;
const HEIGHT: f32 = 580.;
const LIST_WIDTH: f32 = 300.;
const ROW_HEIGHT: f32 = 30.;
/// How many license families get a filter of their own next to "All".
const FAMILY_CHIPS: usize = 4;

/// A license text and the components shipped under it, from `scripts/licenses.sh`.
struct License {
    id: String,
    name: String,
    text: String,
}

/// One component and the license it ships under.
struct Component {
    name: SharedString,
    license: usize,
}

struct Catalog {
    licenses: Vec<License>,
    components: Vec<Component>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let raw: serde_json::Value =
            serde_json::from_str(include_str!("../../../assets/licenses.json")).unwrap_or_default();
        let mut licenses = Vec::new();
        let mut components = Vec::new();
        for entry in raw.as_array().into_iter().flatten() {
            let field = |key: &str| entry[key].as_str().unwrap_or_default().to_owned();
            let license = licenses.len();
            for name in entry["crates"].as_array().into_iter().flatten() {
                if let Some(name) = name.as_str() {
                    components.push(Component {
                        name: name.to_owned().into(),
                        license,
                    });
                }
            }
            let text = field("text");
            licenses.push(License {
                id: field("id"),
                name: field("name"),
                text,
            });
        }
        components.sort_by_key(|c| c.name.to_lowercase());
        Catalog {
            licenses,
            components,
        }
    })
}

/// How many different license texts the components ship under.
fn texts() -> usize {
    catalog().licenses.len()
}

/// How many open-source components the build ships with; one under two licenses counts once.
pub fn count() -> usize {
    let names: std::collections::HashSet<&str> = catalog()
        .components
        .iter()
        .map(|c| c.name.as_ref())
        .collect();
    names.len()
}

/// The family a license id belongs to: `Apache-2.0` and `Apache-1.1` are both Apache.
fn family(id: &str) -> &str {
    id.split('-').next().unwrap_or(id)
}

/// The license families most components ship under, most common first.
fn families() -> &'static [SharedString] {
    static FAMILIES: OnceLock<Vec<SharedString>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let c = catalog();
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for comp in &c.components {
            let f = family(&c.licenses[comp.license].id);
            match counts.iter_mut().find(|(name, _)| *name == f) {
                Some((_, n)) => *n += 1,
                None => counts.push((f, 1)),
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        counts
            .into_iter()
            .take(FAMILY_CHIPS)
            .map(|(f, _)| SharedString::from(f.to_owned()))
            .collect()
    })
}

pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| LicensesDialog::new(window, cx));
    dialog::open(view.into(), WIDTH, cx);
}

/// Every component with its license: a searchable list, and the selected one's text.
pub struct LicensesDialog {
    search: Entity<InputState>,
    /// Indexes into the catalog's components that match the search and the family.
    shown: Vec<usize>,
    query: String,
    /// The license family filter; none shows every license.
    family: Option<SharedString>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    text_scroll: gpui::ScrollHandle,
    _search: Subscription,
}

impl LicensesDialog {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("licenses.search").to_string()));
        search.update(cx, |s, cx| s.focus(window, cx));
        let _search = cx.subscribe(&search, |this, input, event, cx| {
            if let InputEvent::Change = event {
                this.query = input.read(cx).value().to_lowercase();
                this.filter();
                cx.notify();
            }
        });
        let mut this = Self {
            search,
            shown: Vec::new(),
            query: String::new(),
            family: None,
            selected: (!catalog().components.is_empty()).then_some(0),
            scroll: UniformListScrollHandle::new(),
            text_scroll: gpui::ScrollHandle::new(),
            _search,
        };
        this.filter();
        this
    }

    fn filter(&mut self) {
        let c = catalog();
        let query = self.query.as_str();
        self.shown = c
            .components
            .iter()
            .enumerate()
            .filter(|(_, comp)| {
                let id = &c.licenses[comp.license].id;
                self.family
                    .as_ref()
                    .is_none_or(|f| family(id) == f.as_ref())
                    && (query.is_empty()
                        || comp.name.to_lowercase().contains(query)
                        || id.to_lowercase().contains(query))
            })
            .map(|(i, _)| i)
            .collect();
    }

    fn render_row(&self, ix: usize, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let c = cx.theme().colors;
        let at = *self.shown.get(ix)?;
        let comp = &catalog().components[at];
        let selected = self.selected == Some(at);
        Some(
            h_flex()
                .id(("component", ix))
                .w_full()
                .h(px(ROW_HEIGHT))
                .px(px(10.))
                .gap(px(8.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(selected, |r| r.bg(c.sel))
                .when(!selected, |r| r.hover(|r| r.bg(c.row)))
                .child(
                    div()
                        .flex_none()
                        .font_family(cx.theme().mono.clone())
                        .text_size(px(12.))
                        .child(comp.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_right()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(c.muted)
                        .child(catalog().licenses[comp.license].id.clone()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = Some(at);
                    this.text_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn render_text(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let c = cx.theme().colors;
        let Some(at) = self.selected else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.muted)
                .child(t!("licenses.pick").to_string())
                .into_any_element();
        };
        let catalog = catalog();
        let comp = &catalog.components[at];
        let license = &catalog.licenses[comp.license];
        let mono = cx.theme().mono.clone();
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .px(px(18.))
                    .py(px(14.))
                    .border_b_1()
                    .border_color(c.border)
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(comp.name.clone()),
                    )
                    .child(chip(license.id.clone(), Tone::Accent, cx))
                    .child(div().text_color(c.muted).child(license.name.clone())),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("license-text")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.text_scroll)
                            .px(px(18.))
                            .py(px(14.))
                            .font_family(mono)
                            .text_size(px(11.5))
                            .line_height(relative(1.6))
                            .text_color(c.text2)
                            .child(license.text.trim().to_owned()),
                    )
                    .child(scrollbar(&self.text_scroll)),
            )
            .into_any_element()
    }
}

impl Render for LicensesDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let filters = std::iter::once((None, SharedString::from(t!("licenses.all"))))
            .chain(families().iter().map(|f| (Some(f.clone()), f.clone())));
        let chips = h_flex()
            .flex_wrap()
            .gap(px(4.))
            .children(filters.enumerate().map(|(i, (family, label))| {
                let on = self.family == family;
                div()
                    .id(("license-family", i))
                    .h(px(24.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .border_1()
                    .text_size(px(11.))
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(c.sel).border_color(super::edge(cx)).text_color(c.text)
                        } else {
                            d.border_color(c.border).text_color(c.muted)
                        }
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.family = family.clone();
                        this.filter();
                        cx.notify();
                    }))
            }));
        let list = v_flex()
            .w(px(LIST_WIDTH))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(c.border)
            .child(
                v_flex()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(c.border)
                    .child(
                        TextField::new(&self.search)
                            .leading(IconName::Search)
                            .clearable(),
                    )
                    .child(chips),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .p(px(6.))
                    .child(
                        uniform_list(
                            "components",
                            self.shown.len(),
                            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .filter_map(|ix| this.render_row(ix, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .size_full()
                        .track_scroll(&self.scroll),
                    )
                    .child(scrollbar(&self.scroll)),
            );
        let header = h_flex()
            .gap(px(12.))
            .px(px(18.))
            .py(px(14.))
            .border_b_1()
            .border_color(c.border)
            .child(
                v_flex()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child(t!("licenses.title").to_string()),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(t!("licenses.counts", n = count(), texts = texts()).to_string()),
                    ),
            )
            .child(
                Button::new("close-licenses")
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip(t!("common.close"))
                    .on_click(|_, _, cx| {
                        AppState::global(cx).update(cx, |s, cx| s.close_modal(cx))
                    }),
            );
        v_flex()
            .h(px(HEIGHT))
            .overflow_hidden()
            .child(header)
            .child(
                h_flex().flex_1().min_h_0().items_start().child(list).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(self.render_text(cx)),
                ),
            )
    }
}
