use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_base::Popover;
use riven_sources::{Category, Sort};
use rust_i18n::t;

use crate::gui::widgets::dialog::popup_shadow;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    Button, Checkbox, Dropdown, IconName, MenuItem, UiText as _, icon, motion, v_flex,
};

/// Width of every filter control when there is room, so a pick never moves its neighbours.
pub const FILTER_WIDTH: f32 = 184.;
/// The narrowest a filter control gets in a small window.
pub const FILTER_MIN: f32 = 112.;

pub fn sort_label(sort: Sort) -> SharedString {
    match sort {
        Sort::Relevance => t!("filters.sort_relevance"),
        Sort::Downloads => t!("filters.sort_downloads"),
        Sort::Follows => t!("filters.sort_follows"),
        Sort::Newest => t!("filters.sort_newest"),
        Sort::Updated => t!("filters.sort_updated"),
    }
    .into()
}

/// The order of search results.
pub fn sort_dropdown(
    id: &'static str,
    sort: Sort,
    width: f32,
    on_pick: impl Fn(Sort, &mut Window, &mut App) + 'static,
) -> Dropdown {
    let value = |s: Sort| SharedString::from(format!("{s:?}"));
    let items = Sort::ALL
        .iter()
        .map(|s| MenuItem::new(value(*s), sort_label(*s)))
        .collect();
    Dropdown::new(id, items, Some(value(sort)), move |picked, window, cx| {
        if let Some(sort) = Sort::ALL.into_iter().find(|s| value(*s) == picked) {
            on_pick(sort, window, cx);
        }
    })
    .width(px(width))
}

/// Modrinth's text for a key that may have no translation, such as a category added later.
fn translated(key: &str) -> Option<SharedString> {
    crate::_rust_i18n_try_translate(&rust_i18n::locale(), key)
        .or_else(|| crate::_rust_i18n_try_translate("en-US", key))
        .map(|text| text.into_owned().into())
}

/// A locale key part for a Modrinth name: `game-mechanics` → `game_mechanics`.
fn key_part(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// A category's name in the app's language; Modrinth's own for unknown ones and resolutions.
pub fn category_label(name: &str) -> SharedString {
    translated(&format!("categories.{}", key_part(name))).unwrap_or_else(|| name.to_owned().into())
}

fn header_label(header: &str) -> SharedString {
    translated(&format!("category_headers.{}", key_part(header)))
        .unwrap_or_else(|| header.to_owned().into())
}

type OnCategories = Rc<dyn Fn(Vec<String>, &mut Window, &mut App)>;

/// A button that opens Modrinth's categories for one project type as check boxes, grouped by header.
pub fn categories_picker(
    id: &'static str,
    all: &[Category],
    picked: &[String],
    width: f32,
    on_change: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let c = cx.theme().colors;
    let mut groups: Vec<(String, Vec<(String, SharedString)>)> = Vec::new();
    for category in all {
        let item = (category.name.clone(), category_label(&category.name));
        match groups.iter_mut().find(|(h, _)| *h == category.header) {
            Some((_, items)) => items.push(item),
            None => groups.push((category.header.clone(), vec![item])),
        }
    }
    for (_, items) in &mut groups {
        items.sort_by(|a, b| a.1.cmp(&b.1));
    }
    let label = match picked.len() {
        0 => t!("filters.categories").to_string(),
        n => t!("filters.categories_n", n = n).to_string(),
    };
    let trigger = Button::new((id, 0usize))
        .outline()
        .w(px(width))
        .justify_between()
        .disabled(groups.is_empty())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(!picked.is_empty(), |d| d.text_color(c.accent))
                .child(label),
        )
        .child(icon(IconName::ChevronDown, c.muted).size(px(12.)));
    let picked: Vec<String> = picked.to_vec();
    let on_change: OnCategories = Rc::new(on_change);
    Popover::new(id)
        .anchor(Anchor::TopLeft)
        .offset(px(4.))
        .trigger(trigger)
        .content(move |_, window, cx| {
            let c = cx.theme().colors;
            let sections = groups.iter().enumerate().map(|(g, (header, items))| {
                let boxes = items.iter().enumerate().map(|(i, (name, label))| {
                    let on = picked.contains(name);
                    let (name, picked, on_change) =
                        (name.clone(), picked.clone(), on_change.clone());
                    div().w(px(132.)).child(
                        Checkbox::new(SharedString::from(format!("{id}-{g}-{i}")), on)
                            .label(label.clone())
                            .on_change(move |checked: &bool, window, cx| {
                                let mut next = picked.clone();
                                next.retain(|n| *n != name);
                                if *checked {
                                    next.push(name.clone());
                                }
                                on_change(next, window, cx);
                            }),
                    )
                });
                v_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .child(header_label(header).to_uppercase()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x(px(8.))
                            .gap_y(px(6.))
                            .children(boxes),
                    )
            });
            let clear = on_change.clone();
            let panel = v_flex()
                .ui_text(cx)
                .w(px(300.))
                .rounded(px(8.))
                .border_1()
                .border_color(c.border)
                .bg(c.panel)
                .shadow(popup_shadow(cx))
                .child(
                    v_flex()
                        .id((id, 1usize))
                        .max_h(px(380.))
                        .overflow_y_scroll()
                        .p(px(12.))
                        .gap(px(14.))
                        .children(sections),
                )
                .when(!picked.is_empty(), |panel| {
                    panel.child(
                        div()
                            .px(px(8.))
                            .py(px(6.))
                            .border_t_1()
                            .border_color(c.border)
                            .child(
                                Button::new((id, 2usize))
                                    .ghost()
                                    .label(t!("filters.reset"))
                                    .on_click(move |_, window, cx| clear(Vec::new(), window, cx)),
                            ),
                    )
                });
            motion::enter("categories-in", panel, -6., window, cx)
        })
        .into_any_element()
}
