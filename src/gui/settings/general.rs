use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use riven_format::{DiscordStatus, ThemeMode, WhilePlaying};
use rust_i18n::t;

use super::{
    SettingsView, card, checkbox, edge, link, prefs, reapply_theme, row, section, segmented, write,
};
use crate::gui::common::state::AppState;
use crate::gui::common::{assets, discord, time};
use crate::gui::shell::updater::{self, Update};
use moonglass::theme::{self, ActiveTheme as _};
use moonglass::{
    self, Button, Dropdown, IconName, MenuItem, Switch, W_SEMIBOLD, h_flex, icon, v_flex,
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

/// One theme as a small picture of the launcher: its sidebar, two lines of text and a button.
fn theme_tile(spec: &'static theme::Spec, dark: bool, picked: bool, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    let p = spec.palette();
    let id = spec.id;
    let bar =
        |w: f32, h: f32, radius: f32, color| div().w(px(w)).h(px(h)).rounded(px(radius)).bg(color);
    v_flex()
        .id(SharedString::from(format!("theme-{id}")))
        .gap(px(6.))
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
            h_flex()
                .w(px(120.))
                .h(px(68.))
                .rounded(px(8.))
                .border_2()
                .border_color(if picked { c.accent } else { edge(cx) })
                .bg(p.bg)
                .overflow_hidden()
                .child(div().w(px(36.)).h_full().bg(p.panel))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .h_full()
                        .child(
                            bar(42., 4., 2., p.text2)
                                .absolute()
                                .left(px(9.))
                                .top(px(9.)),
                        )
                        .child(
                            bar(28., 4., 2., p.text2.opacity(0.5))
                                .absolute()
                                .left(px(9.))
                                .top(px(18.)),
                        )
                        .child(
                            bar(26., 10., 3., p.accent)
                                .absolute()
                                .right(px(6.))
                                .bottom(px(6.)),
                        ),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(if picked { c.text } else { c.muted })
                .when(picked, |d| d.font_weight(W_SEMIBOLD))
                .child(spec.name),
        )
        .into_any_element()
}

/// The dark or light themes in a row, the picked one ringed.
fn theme_row(dark: bool, label: Option<String>, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    let appearance = &prefs(cx).appearance;
    let (list, current) = if dark {
        (theme::DARK, appearance.dark.clone())
    } else {
        (theme::LIGHT, appearance.light.clone())
    };
    v_flex()
        .gap(px(8.))
        .when_some(label, |col, label| {
            col.child(div().text_size(px(12.)).text_color(c.muted).child(label))
        })
        .child(
            h_flex().flex_wrap().gap(px(10.)).children(
                list.iter()
                    .map(|spec| theme_tile(spec, dark, spec.id == current, cx)),
            ),
        )
        .into_any_element()
}

/// Dark, light or the system's: three buttons, each with a swatch of what it shows.
fn mode_buttons(mode: ThemeMode, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    let appearance = &prefs(cx).appearance;
    let find = |list: &'static [theme::Spec], id: &str| {
        list.iter()
            .find(|s| s.id == id)
            .unwrap_or(&list[0])
            .palette()
            .bg
    };
    let (dark_bg, light_bg) = (
        find(theme::DARK, &appearance.dark),
        find(theme::LIGHT, &appearance.light),
    );
    let modes = [
        (ThemeMode::Dark, t!("settings.theme_dark")),
        (ThemeMode::Light, t!("settings.theme_light")),
        (ThemeMode::System, t!("settings.system")),
    ];
    h_flex()
        .gap(px(8.))
        .children(modes.into_iter().map(|(m, label)| {
            let on = m == mode;
            let swatch = div()
                .size(px(14.))
                .flex_none()
                .rounded(px(7.))
                .border_1()
                .border_color(if on { c.text } else { c.muted })
                .overflow_hidden()
                .map(|d| match m {
                    ThemeMode::Dark => d.bg(dark_bg),
                    ThemeMode::Light => d.bg(light_bg),
                    ThemeMode::System => d
                        .flex()
                        // overflow_hidden clips to a square, so each half carries its own rounding.
                        .child(div().flex_1().h_full().rounded_l(px(6.)).bg(dark_bg))
                        .child(div().flex_1().h_full().rounded_r(px(6.)).bg(light_bg)),
                });
            h_flex()
                .id(SharedString::from(format!("mode-{}", m as u8)))
                .flex_1()
                .flex_basis(px(0.))
                .h(px(40.))
                .justify_center()
                .gap(px(8.))
                .rounded(px(8.))
                .border_1()
                .cursor_pointer()
                .map(|d| {
                    if on {
                        d.bg(c.sel)
                            .border_color(c.accent)
                            .text_color(c.text)
                            .font_weight(W_SEMIBOLD)
                    } else {
                        d.bg(c.panel).border_color(edge(cx)).text_color(c.muted)
                    }
                })
                .on_click(move |_, _, cx| {
                    write(cx, |s| s.appearance.mode = m);
                    reapply_theme(cx);
                })
                .child(swatch)
                .child(label.to_string())
        }))
        .into_any_element()
}

/// The installed version, where the update check stands, and the button that runs it.
pub(super) fn updates(cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    let st = AppState::global(cx).read(cx);
    let version = env!("CARGO_PKG_VERSION");
    let neutral = (c.sel, c.text2);
    let (status, button, tile) = match &st.update {
        Update::Checking => (
            Some(t!("update.checking_short").to_string()),
            t!("update.checking_button"),
            neutral,
        ),
        Update::Available(r) | Update::Failed { release: r, .. } => (
            Some(t!("update.available_short", version = r.version).to_string()),
            t!("update.show"),
            (c.accent.opacity(0.15), c.accent),
        ),
        Update::Downloading { .. } => (
            Some(t!("update.installing_short").to_string()),
            t!("update.installing"),
            (c.accent.opacity(0.15), c.accent),
        ),
        Update::Idle => match st.update_checked {
            Some((_, true)) => (
                Some(t!("update.up_to_date").to_string()),
                t!("update.check_button"),
                (c.ok.opacity(0.15), c.ok),
            ),
            Some((when, false)) => (
                Some(t!("update.checked", when = time::since(when)).to_string()),
                t!("update.check_button"),
                neutral,
            ),
            None => (None, t!("update.check_button"), neutral),
        },
    };
    let busy = matches!(st.update, Update::Checking | Update::Downloading { .. });
    let checking = matches!(st.update, Update::Checking);
    let automatic = !st.settings.manual_updates;
    card(12., vec![], cx)
        .child(
            h_flex()
                .gap(px(14.))
                .px(px(18.))
                .py(px(14.))
                .child(
                    div()
                        .size(px(36.))
                        .flex_none()
                        .rounded(px(10.))
                        .bg(tile.0)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child({
                            let refresh = icon(IconName::Refresh, tile.1).size(px(18.));
                            if checking {
                                moonglass::motion::spinner("update-check", refresh, cx)
                            } else {
                                refresh.into_any_element()
                            }
                        }),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(W_SEMIBOLD)
                                        .child(format!("Riven {version}")),
                                )
                                .when_some(status, |line, status| {
                                    line.child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_color(c.muted)
                                            .child(format!("\u{a0}· {status}")),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .mt(px(3.))
                                .gap(px(14.))
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(link(
                                    "whats-new",
                                    t!("update.whats_new", version = version),
                                    |_, cx| updater::open_notes(cx),
                                    cx,
                                ))
                                .child(checkbox(
                                    "auto-update",
                                    automatic,
                                    div().child(t!("update.auto").to_string()),
                                    |on, _, cx| write(cx, |s| s.manual_updates = !on),
                                    cx,
                                )),
                        ),
                )
                .child(
                    Button::new("check-update")
                        .label(button)
                        .disabled(busy)
                        .on_click(|_, _, cx| updater::check_or_open(cx)),
                ),
        )
        .into_any_element()
}

/// The Discord status switch, what it shares, and how friends will see it.
fn discord_card(status: DiscordStatus, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    let main = row(
        t!("settings.discord_show").to_string(),
        Some(t!("settings.discord_show_hint").into()),
        Switch::new("discord", status.on)
            .large()
            .accessible(t!("settings.discord").to_string())
            .on_change(|on, _, cx| write(cx, |s| s.discord.on = on)),
        cx,
    );
    if !status.on {
        return card(12., vec![main.into_any_element()], cx).into_any_element();
    }
    type Flag = fn(&mut DiscordStatus) -> &mut bool;
    let options: [(&str, &str, &str, bool, Flag); 3] = [
        (
            "discord-pack",
            "settings.discord_pack",
            "settings.discord_pack_hint",
            status.pack,
            |d| &mut d.pack,
        ),
        (
            "discord-version",
            "settings.discord_version",
            "settings.discord_version_hint",
            status.version,
            |d| &mut d.version,
        ),
        (
            "discord-place",
            "settings.discord_place",
            "settings.discord_place_hint",
            status.place,
            |d| &mut d.place,
        ),
    ];
    let options = v_flex()
        .flex_1()
        .gap(px(10.))
        .children(options.into_iter().map(|(id, title, hint, on, flag)| {
            checkbox(
                id,
                on,
                v_flex()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(t!(title).to_string()),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(t!(hint).to_string()),
                    ),
                move |on, _, cx| write(cx, |s| *flag(&mut s.discord) = on),
                cx,
            )
        }));
    let st = AppState::global(cx).read(cx);
    let instance = st
        .settings
        .selected_instance
        .as_ref()
        .and_then(|id| st.instances.iter().find(|(i, _)| i == id))
        .or_else(|| st.instances.first())
        .map(|(_, i)| i);
    let place = riven_launch::discord::Place::Server(t!("settings.discord_address").into());
    let [first, second] = match instance {
        Some(instance) => discord::lines(&status, instance, Some(&place)),
        None => discord::example_lines(&status, Some(&place)),
    };
    let text = |line: String| {
        div()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(c.text2)
            .truncate()
            .child(line)
    };
    let activity = v_flex()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(8.))
        .bg(c.panel)
        .child(
            div()
                .text_size(px(12.))
                .font_weight(W_SEMIBOLD)
                .text_color(c.text2)
                .child(t!("settings.discord_playing").to_string()),
        )
        .child(
            h_flex()
                .gap(px(12.))
                .child(
                    gpui::img(assets::LOGO)
                        .size(px(64.))
                        .flex_none()
                        .rounded(px(8.)),
                )
                .child(
                    v_flex()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(18.))
                                .font_weight(W_SEMIBOLD)
                                .truncate()
                                .child("Riven Launcher"),
                        )
                        .child(text(first))
                        .child(text(second))
                        .child(
                            h_flex()
                                .gap(px(4.))
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .font_family(cx.theme().mono.clone())
                                .text_color(c.ok)
                                .child(icon(assets::GAMEPAD, c.ok).size(px(14.)))
                                .child("0:42"),
                        ),
                ),
        );
    let preview = v_flex()
        .w(px(300.))
        .flex_none()
        .gap(px(8.))
        .child(
            div()
                .font_family(cx.theme().mono.clone())
                .text_size(px(10.))
                .text_color(c.muted)
                .child(t!("settings.discord_preview").to_uppercase()),
        )
        .child(activity);
    card(
        12.,
        vec![
            main.into_any_element(),
            h_flex()
                .items_start()
                .gap(px(20.))
                .px(px(18.))
                .pt(px(14.))
                .pb(px(16.))
                .child(options)
                .child(preview)
                .into_any_element(),
        ],
        cx,
    )
    .into_any_element()
}

impl SettingsView {
    pub(super) fn general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let s = prefs(cx).clone();
        let mode = s.appearance.mode;
        let system = mode == ThemeMode::System;
        let appearance = v_flex()
            .gap(px(16.))
            .px(px(18.))
            .py(px(16.))
            .child(mode_buttons(mode, cx))
            .when(mode != ThemeMode::Light, |col| {
                col.child(theme_row(
                    true,
                    system.then(|| t!("settings.dark_theme_hint").to_string()),
                    cx,
                ))
            })
            .when(mode != ThemeMode::Dark, |col| {
                col.child(theme_row(
                    false,
                    system.then(|| t!("settings.light_theme_hint").to_string()),
                    cx,
                ))
            });
        let animations = row(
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
        );
        let languages = vec![
            MenuItem::new("system", t!("settings.system").to_string()),
            MenuItem::new("en-US", "English"),
            MenuItem::new("ru-RU", "Русский"),
        ];
        let language = row(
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
            )
            .width(px(200.)),
            cx,
        );
        let minimized = s.while_playing != WhilePlaying::Keep;
        let while_playing = row(
            t!("settings.while_playing").to_string(),
            Some(t!("settings.launcher_window_hint").into()),
            segmented(
                "while-playing",
                vec![
                    t!("settings.window_keep").into(),
                    t!("settings.window_minimize").into(),
                ],
                usize::from(minimized),
                |i, _, cx| {
                    write(cx, |s| {
                        s.while_playing = match i {
                            0 => WhilePlaying::Keep,
                            _ => WhilePlaying::MinimizeUntilExit,
                        }
                    })
                },
                cx,
            ),
            cx,
        );
        let mut launcher = vec![
            self.mark("language", language, cx),
            self.mark("while_playing", while_playing, cx),
        ];
        if minimized {
            launcher.push(
                self.mark(
                    "restore",
                    row(
                        t!("settings.restore_after_exit").to_string(),
                        None,
                        Switch::new(
                            "restore-after-exit",
                            s.while_playing == WhilePlaying::MinimizeUntilExit,
                        )
                        .large()
                        .accessible(t!("settings.restore_after_exit").to_string())
                        .on_change(|on, _, cx| {
                            write(cx, |s| {
                                s.while_playing = if on {
                                    WhilePlaying::MinimizeUntilExit
                                } else {
                                    WhilePlaying::Minimize
                                }
                            })
                        }),
                        cx,
                    ),
                    cx,
                ),
            );
        }
        let developer = row(
            t!("settings.developer_mode").to_string(),
            Some(t!("settings.developer_mode_hint").into()),
            Switch::new("developer", s.developer_mode)
                .large()
                .accessible(t!("settings.developer_mode").to_string())
                .on_change(|v, _, cx| write(cx, |s| s.developer_mode = v)),
            cx,
        )
        .px_0()
        .pt(px(16.))
        .pb_0()
        .border_t_1()
        .border_color(c.border);
        vec![
            section(
                t!("settings.appearance"),
                card(
                    12.,
                    vec![
                        self.mark("appearance", appearance, cx),
                        self.mark("animations", animations, cx),
                    ],
                    cx,
                ),
                cx,
            ),
            section(t!("settings.launcher"), card(12., launcher, cx), cx),
            self.mark(
                "discord",
                section(t!("settings.discord"), discord_card(s.discord, cx), cx),
                cx,
            ),
            self.mark("developer", developer, cx),
        ]
    }
}
