use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use riven_format::ThemeMode;
use rust_i18n::t;

use super::{SettingsView, prefs, reapply_theme, write};
use moonglass::theme::{self, ActiveTheme as _};
use moonglass::{
    self, Dropdown, IconName, MenuItem, Section, Switch, W_SEMIBOLD, h_flex, icon, setting_row,
    v_flex,
};

/// One row of theme cards; picking one keeps the mode, which only the mode menu changes.
pub fn theme_picker(
    title: SharedString,
    list: &'static [theme::Spec],
    current: &str,
    dark: bool,
    cx: &App,
) -> AnyElement {
    let c = cx.theme().colors;
    let cards = list.iter().map(|spec| {
        let p = spec.palette();
        let selected = spec.id == current;
        let id = spec.id;
        let bar = |w: f32, h: f32, color| div().w(px(w)).h(px(h)).rounded(px(3.)).bg(color);
        v_flex()
            .id(SharedString::from(format!("theme-{id}")))
            .gap(px(8.))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                write(cx, |s| {
                    if dark {
                        s.appearance.dark = id.into();
                    } else {
                        s.appearance.light = id.into();
                    }
                });
                reapply_theme(cx);
            })
            .child(
                div()
                    .w(px(150.))
                    .h(px(88.))
                    .p(px(2.))
                    .rounded(px(10.))
                    .bg(if selected { c.accent } else { c.border })
                    .child(
                        h_flex()
                            .size_full()
                            .rounded(px(8.))
                            .bg(p.bg)
                            .child(
                                v_flex()
                                    .w(px(46.))
                                    .h_full()
                                    .rounded_l(px(8.))
                                    .bg(p.panel)
                                    .border_r_1()
                                    .border_color(p.border)
                                    .p(px(6.))
                                    .gap(px(4.))
                                    .child(bar(32., 6., p.sel))
                                    .child(bar(24., 6., p.row))
                                    .child(bar(28., 6., p.row)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .h_full()
                                    .p(px(8.))
                                    .gap(px(5.))
                                    .child(bar(60., 7., p.text))
                                    .child(bar(44., 5., p.muted))
                                    .child(div().flex_1())
                                    .child(
                                        h_flex()
                                            .justify_end()
                                            .gap(px(4.))
                                            .child(div().size(px(8.)).rounded(px(4.)).bg(p.ok))
                                            .child(bar(30., 12., p.accent)),
                                    ),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(6.))
                    .text_color(if selected { c.text } else { c.text2 })
                    .when(selected, |r| r.font_weight(W_SEMIBOLD))
                    .child(spec.name)
                    .when(selected, |r| {
                        r.child(icon(IconName::Check, c.accent).size(px(13.)))
                    }),
            )
    });
    v_flex()
        .gap(px(12.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(W_SEMIBOLD)
                .child(title),
        )
        .child(h_flex().flex_wrap().gap(px(14.)).children(cards))
        .into_any_element()
}

impl SettingsView {
    pub(super) fn general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = prefs(cx).clone();
        let system = t!("settings.system").to_string();
        let languages = vec![
            MenuItem::new("system", system.clone()),
            MenuItem::new("en-US", "English"),
            MenuItem::new("ru-RU", "Русский"),
        ];
        let modes = vec![
            MenuItem::new("system", system),
            MenuItem::new("light", t!("settings.theme_light").to_string()),
            MenuItem::new("dark", t!("settings.theme_dark").to_string()),
        ];
        let mode = match s.appearance.mode {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        };
        vec![
            Section::new()
                .row(setting_row(
                    t!("settings.language").to_string(),
                    None,
                    Dropdown::new(
                        "language",
                        languages,
                        Some(s.language.clone().unwrap_or("system".into()).into()),
                        |v, _, cx| {
                            let lang = (v.as_ref() != "system").then(|| v.to_string());
                            crate::gui::set_language(lang.as_deref(), cx);
                            write(cx, |s| s.language = lang);
                            cx.refresh_windows();
                        },
                    ),
                    cx,
                ))
                .row(setting_row(
                    t!("settings.theme_mode").to_string(),
                    Some(t!("settings.theme_mode_hint").into()),
                    Dropdown::new("mode", modes, Some(mode.into()), |v, _, cx| {
                        let mode = match v.as_ref() {
                            "light" => ThemeMode::Light,
                            "dark" => ThemeMode::Dark,
                            _ => ThemeMode::System,
                        };
                        write(cx, |s| s.appearance.mode = mode);
                        reapply_theme(cx);
                    }),
                    cx,
                ))
                .row(setting_row(
                    t!("settings.animations").to_string(),
                    Some(t!("settings.animations_hint").into()),
                    Switch::new("animations", !s.reduce_motion)
                        .large()
                        .accessible(t!("settings.animations").to_string())
                        .on_change(|on, _, cx| {
                            write(cx, |s| s.reduce_motion = !on);
                            cx.set_reduce_motion(!on);
                        }),
                    cx,
                ))
                .into_any_element(),
            theme_picker(
                t!("settings.dark_theme").into(),
                theme::DARK,
                &s.appearance.dark,
                true,
                cx,
            ),
            theme_picker(
                t!("settings.light_theme").into(),
                theme::LIGHT,
                &s.appearance.light,
                false,
                cx,
            ),
        ]
    }
}
