use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, px, relative,
};
use gpui_base::input::{InputEvent, InputState};
use gpui_base::slider::SliderState;
use gpui_base::{Slider, SliderIndicator, SliderTrack};
use riven_format::{GameWindow, JavaChoice, Settings as Prefs};
use rust_i18n::t;

use super::{SettingsView, card, card_title, edge, prefs, write};
use crate::gui::common::labels;
use crate::gui::common::runtime;
use crate::gui::common::session::Session;
use crate::gui::common::state::AppState;
use crate::gui::widgets::java_picker::{self, JavaPicker};
use crate::gui::widgets::memory_slider::amount;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    self, Button, ButtonSize, ContainScroll as _, Dropdown, IconName, MenuItem, Switch, TextArea,
    TextField, W_SEMIBOLD, h_flex, icon, motion, v_flex,
};

/// The Java list shows this many rows, then scrolls inside its card.
const JAVA_ROWS: f32 = 5.;
/// A Java row's height: its 34 px badge and 8 px above and below.
const JAVA_ROW: f32 = 50.;
const JAVA_GAP: f32 = 2.;

/// The labels under the memory bar, each at its own spot: 0, whole-gigabyte ticks, and the total.
fn scale(cap: u32, tick: u32, mono: SharedString, cx: &App) -> impl IntoElement {
    let c = cx.theme().colors;
    let at = |mb: u32, text: String| {
        // A zero-wide box at the value, so the label centers on it.
        div()
            .absolute()
            .top_0()
            .left(relative(mb as f32 / cap as f32))
            .w(px(0.))
            .flex()
            .justify_center()
            .child(div().flex_none().child(text))
    };
    div()
        .relative()
        .h(px(16.))
        .font_family(mono)
        .text_size(px(11.))
        .text_color(c.muted)
        .child(div().absolute().left_0().top_0().child("0"))
        .children(
            (1..=3)
                .map(|i| tick * i)
                .filter(|mb| *mb < cap / 8 * 7)
                .map(|mb| at(mb, amount(mb))),
        )
        .child(
            div()
                .absolute()
                .right_0()
                .top_0()
                .child(t!("settings.memory_ram", amount = amount(cap)).to_string()),
        )
}

/// The memory bar moves in half-gigabyte steps.
pub(crate) const MEMORY_STEP: u32 = 512;

/// The top of the memory bar: the installed memory in whole gigabytes, or more if already set higher.
pub(crate) fn memory_cap(max: u32) -> u32 {
    riven_launch::java::total_memory_mb()
        .map(|t| t / 1024 * 1024)
        .unwrap_or(32 * 1024)
        .max(max)
        .max(MEMORY_STEP * 4)
}

/// The memory bar dragged to set the most memory, its scale, and a warning past half the RAM.
pub(crate) fn memory_bar(
    key: &str,
    slider: &Entity<SliderState>,
    max: u32,
    min: u32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let c = cx.theme().colors;
    let mono = cx.theme().mono.clone();
    let installed = riven_launch::java::total_memory_mb();
    let cap = memory_cap(max);
    let share = |mb: f32| relative(mb / cap as f32);
    // The value moves in steps; the fill glides between them.
    let shown = motion::glide(
        SharedString::from(format!("{key}-fill")),
        max as f32,
        window,
        cx,
    );
    // Ticks at whole gigabytes, a quarter of the bar apart: 8, 16, 24 for 31 GB.
    let tick = (cap / 4 + 512) / 1024 * 1024;
    let bar = Slider::new(slider)
        .w_full()
        .accessibility_label(t!("settings.memory_max").to_string())
        .child(
            SliderTrack::new(slider)
                .w_full()
                .h(px(30.))
                .cursor_ew_resize()
                .child(
                    SliderIndicator::new(slider)
                        .relative()
                        .size_full()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(edge(cx))
                        .bg(c.panel)
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .w(share(shown))
                                .rounded_l(px(7.))
                                .bg(c.accent.opacity(0.22))
                                .border_r_2()
                                .border_color(c.accent),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .w(share(min.min(max) as f32))
                                .rounded_l(px(7.))
                                .bg(c.accent.opacity(0.4)),
                        ),
                ),
        );
    v_flex()
        .gap(px(14.))
        .child(bar)
        .child(scale(cap, tick, mono, cx))
        .when(installed.is_some_and(|t| max > t / 2), |col| {
            col.child(
                h_flex()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(c.warn)
                    .child(icon(IconName::Alert, c.warn).size(px(14.)))
                    .child(t!("settings.memory_warn").to_string()),
            )
        })
        .into_any_element()
}

/// Removes a Java runtime Riven downloaded, by its folder name.
pub(crate) type RemoveJava = Rc<dyn Fn(String, &mut App)>;

pub(crate) fn rescan_button(id: &'static str, scanning: bool) -> Button {
    Button::new(id)
        .outline()
        .size(ButtonSize::Xs)
        .icon(IconName::Refresh)
        .label(if scanning {
            t!("java.scanning_short")
        } else {
            t!("java.rescan")
        })
        .disabled(scanning)
        .on_click(|_, _, cx| java_picker::rescan(cx))
}

/// One Java of the list: its major on a badge, version, vendor and path; Riven's own ones can go.
fn java_row(
    key: &str,
    ix: usize,
    entry: java_picker::Entry,
    picker: &Entity<JavaPicker>,
    own: Option<&riven_launch::java::Downloaded>,
    remove: Option<&RemoveJava>,
    cx: &App,
) -> AnyElement {
    let c = cx.theme().colors;
    let mono = cx.theme().mono.clone();
    let playing = AppState::global(cx)
        .read(cx)
        .sessions
        .values()
        .any(Session::busy);
    let (selected, required) = {
        let p = picker.read(cx);
        (p.choice() == &entry.choice, p.required())
    };
    let fits = match (entry.major, required) {
        (Some(have), Some(need)) => Some(have == need),
        _ => None,
    };
    let weak = picker.downgrade();
    let choice = entry.choice.clone();
    let badge = match (&entry.choice, entry.major) {
        (JavaChoice::Auto, _) => "A".to_string(),
        (_, Some(major)) => major.to_string(),
        (_, None) => "?".to_string(),
    };
    let pick = h_flex()
        .id(SharedString::from(format!("{key}-{ix}")))
        .flex_1()
        .min_w_0()
        .gap(px(12.))
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let choice = choice.clone();
            let _ = weak.update(cx, |p, cx| p.select(choice, cx));
        })
        .child(
            div()
                .size(px(34.))
                .flex_none()
                .rounded(px(8.))
                .border_1()
                .flex()
                .items_center()
                .justify_center()
                .font_family(mono.clone())
                .font_weight(FontWeight::MEDIUM)
                .map(|d| {
                    if selected {
                        d.bg(c.accent.opacity(0.22))
                            .border_color(c.accent)
                            .text_color(c.text)
                    } else {
                        d.bg(c.bg).border_color(edge(cx)).text_color(c.text2)
                    }
                })
                .child(badge),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    h_flex()
                        .items_baseline()
                        .gap(px(8.))
                        .child(div().flex_none().font_weight(W_SEMIBOLD).child(entry.title))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(entry.vendor),
                        ),
                )
                .child(
                    div()
                        .mt(px(3.))
                        .truncate()
                        .font_family(mono)
                        .text_size(px(11.))
                        .text_color(c.muted)
                        .child(entry.detail),
                ),
        );
    h_flex()
        .id(SharedString::from(format!("{key}-row-{ix}")))
        .flex_none()
        .h(px(JAVA_ROW))
        .gap(px(12.))
        .px(px(10.))
        .rounded(px(8.))
        .map(|d| {
            if selected {
                d.bg(c.sel)
            } else {
                d.hover(|d| d.bg(c.row))
            }
        })
        .when(fits == Some(false) && !selected, |d| d.opacity(0.6))
        .child(pick)
        .when_some(fits, |row, fits| {
            let tone = if fits { c.ok } else { c.warn };
            row.child(
                div()
                    .flex_none()
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .bg(tone.opacity(0.15))
                    .text_size(px(11.))
                    .text_color(tone)
                    .child(if fits {
                        t!("java.fits").to_string()
                    } else {
                        t!("java.needs", major = required.unwrap_or_default()).into()
                    }),
            )
        })
        .when_some(own.zip(remove), |row, (own, remove)| {
            let name = own.name.clone();
            let remove = remove.clone();
            row.child(
                div()
                    .flex_none()
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .bg(c.sel)
                    .text_size(px(11.))
                    .text_color(c.text2)
                    .child(
                        t!("settings.java_own", size = labels::human_size(own.size)).to_string(),
                    ),
            )
            .child(
                Button::new(SharedString::from(format!("{key}-remove-{ix}")))
                    .outline()
                    .size(ButtonSize::Xs)
                    .icon(IconName::Trash)
                    .tooltip(t!("settings.remove_java"))
                    .disabled(playing)
                    .on_click(move |_, _, cx| remove(name.clone(), cx)),
            )
        })
        .into_any_element()
}

/// Every Java `picker` offers as a list that scrolls past five rows; `remove` lets Riven's own go.
pub(crate) fn java_list(
    key: &str,
    picker: &Entity<JavaPicker>,
    scroll: &gpui::ScrollHandle,
    own: &[riven_launch::java::Downloaded],
    remove: Option<RemoveJava>,
    cx: &App,
) -> AnyElement {
    let (installs, _) = java_picker::found(cx);
    let entries = picker.read(cx).entries(&installs);
    let rows: Vec<AnyElement> = entries
        .into_iter()
        .enumerate()
        .map(|(i, entry)| {
            let mine = match &entry.choice {
                JavaChoice::Path { path } => own
                    .iter()
                    .find(|r| std::path::Path::new(path).starts_with(&r.path)),
                JavaChoice::Auto => None,
            };
            java_row(key, i, entry, picker, mine, remove.as_ref(), cx)
        })
        .collect();
    div()
        .relative()
        .mx(px(10.))
        .child(
            div()
                .id(SharedString::from(format!("{key}-list")))
                .max_h(px(JAVA_ROWS * JAVA_ROW + (JAVA_ROWS - 1.) * JAVA_GAP))
                .overflow_y_scroll()
                .contain_scroll(scroll)
                .child(v_flex().gap(px(JAVA_GAP)).children(rows)),
        )
        .child(moonglass::scrollbar(scroll))
        .into_any_element()
}

/// Saves a changed game window.
pub(crate) type OnWindow = Rc<dyn Fn(GameWindow, &mut Window, &mut App)>;

/// The pieces of a game window editor, for its card to lay out.
pub(crate) struct WindowParts {
    /// The window drawn to scale on a 1080p screen.
    pub screen: AnyElement,
    /// Ready sizes, then width × height.
    pub size: AnyElement,
    pub fullscreen: AnyElement,
    /// The size or "Full screen", as the card's summary.
    pub label: String,
}

/// A game window editor over the `width` and `height` fields; `game` is what is saved.
pub(crate) fn window_parts(
    key: &str,
    width: &Entity<InputState>,
    height: &Entity<InputState>,
    game: GameWindow,
    on_change: OnWindow,
    window: &mut Window,
    cx: &mut App,
) -> WindowParts {
    let c = cx.theme().colors;
    let number = |field: &Entity<InputState>, fallback: u32| {
        field.read(cx).value().trim().parse().unwrap_or(fallback)
    };
    let (w, h): (u32, u32) = (number(width, game.width), number(height, game.height));
    let preset = WINDOW_SIZES.iter().position(|&size| size == (w, h));
    let mut items: Vec<MenuItem> = WINDOW_SIZES
        .iter()
        .enumerate()
        .map(|(i, (w, h))| MenuItem::new(i.to_string(), format!("{w} × {h}")))
        .collect();
    items.push(MenuItem::new(
        "custom",
        t!("settings.window_custom").to_string(),
    ));
    let (wf, hf, pick) = (width.clone(), height.clone(), on_change.clone());
    let presets = Dropdown::new(
        SharedString::from(format!("{key}-size")),
        items,
        Some(preset.map_or("custom".into(), |i| i.to_string()).into()),
        move |v, window, cx| {
            let Some(&(w, h)) = v.parse::<usize>().ok().and_then(|i| WINDOW_SIZES.get(i)) else {
                return;
            };
            pick(
                GameWindow {
                    width: w,
                    height: h,
                    ..game
                },
                window,
                cx,
            );
            wf.update(cx, |s, cx| s.set_value(w.to_string(), window, cx));
            hf.update(cx, |s, cx| s.set_value(h.to_string(), window, cx));
        },
    )
    .width(px(150.));
    let full = game.fullscreen;
    let (pw, ph) = if full {
        (189., 105.)
    } else {
        (
            (w as f32 / 1920.).min(1.) * 189.,
            (h as f32 / 1080.).min(1.) * 105.,
        )
    };
    let pw = motion::glide(SharedString::from(format!("{key}-pw")), pw, window, cx);
    let ph = motion::glide(SharedString::from(format!("{key}-ph")), ph, window, cx);
    let mono = cx.theme().mono.clone();
    let size_field = |field: &Entity<InputState>| {
        TextField::new(field)
            .w(px(64.))
            .disabled(full)
            .font_family(mono.clone())
    };
    let screen = div()
        .w(px(192.))
        .h(px(108.))
        .flex_none()
        .rounded(px(6.))
        .border_1()
        .border_color(c.muted.opacity(0.5))
        .bg(c.panel)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(pw.max(12.)))
                .h(px(ph.max(8.)))
                .rounded(px(3.))
                .border_1()
                .border_color(c.accent)
                .bg(c.accent.opacity(0.22)),
        )
        .into_any_element();
    let label = if full {
        t!("settings.window_full").to_string()
    } else {
        format!("{w} × {h}")
    };
    let size = h_flex()
        .gap(px(6.))
        .when(full, |row| row.opacity(0.4))
        .child(presets)
        .child(size_field(width))
        .child(div().text_color(c.muted).child("×"))
        .child(size_field(height))
        .into_any_element();
    let fullscreen = h_flex()
        .gap(px(12.))
        .child(
            Switch::new(SharedString::from(format!("{key}-full")), full)
                .large()
                .accessible(t!("settings.window_fullscreen").to_string())
                .on_change(move |v, window, cx| {
                    on_change(
                        GameWindow {
                            fullscreen: v,
                            ..game
                        },
                        window,
                        cx,
                    )
                }),
        )
        .child(
            div()
                .font_weight(W_SEMIBOLD)
                .child(t!("settings.window_fullscreen").to_string()),
        )
        .into_any_element();
    WindowParts {
        screen,
        size,
        fullscreen,
        label,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Text {
    JvmArgs,
    Width,
    Height,
    PreLaunch,
    PostExit,
    Wrapper,
}

pub(super) const FIELDS: [Text; 5] = [
    Text::Width,
    Text::Height,
    Text::PreLaunch,
    Text::Wrapper,
    Text::PostExit,
];

/// Settings that can grow long, edited in multi-line fields.
pub(super) const AREAS: [Text; 1] = [Text::JvmArgs];

/// Window sizes offered before typing one: 480p, 720p, 900p and 1080p at 16:9.
pub(crate) const WINDOW_SIZES: [(u32, u32); 4] =
    [(854, 480), (1280, 720), (1600, 900), (1920, 1080)];

impl Text {
    pub(super) fn read(self, s: &Prefs) -> String {
        let l = &s.launch;
        let opt = |v: &Option<String>| v.clone().unwrap_or_default();
        match self {
            Text::JvmArgs => l.jvm_args.join(" "),
            Text::Width => l.window.width.to_string(),
            Text::Height => l.window.height.to_string(),
            Text::PreLaunch => opt(&l.commands.pre_launch),
            Text::PostExit => opt(&l.commands.post_exit),
            Text::Wrapper => opt(&l.commands.wrapper),
        }
    }

    pub(super) fn write(self, value: &str, s: &mut Prefs) {
        let l = &mut s.launch;
        let number = |fallback: u32| value.parse().unwrap_or(fallback);
        let opt = || (!value.is_empty()).then(|| value.to_owned());
        match self {
            Text::JvmArgs => l.jvm_args = value.split_whitespace().map(str::to_owned).collect(),
            Text::Width => l.window.width = number(l.window.width),
            Text::Height => l.window.height = number(l.window.height),
            Text::PreLaunch => l.commands.pre_launch = opt(),
            Text::PostExit => l.commands.post_exit = opt(),
            Text::Wrapper => l.commands.wrapper = opt(),
        }
    }

    /// An example shown in the empty field.
    pub(super) fn placeholder(self) -> Option<String> {
        match self {
            Text::PreLaunch => Some(t!("settings.pre_launch_example").into()),
            Text::Wrapper => Some(t!("settings.wrapper_example").into()),
            Text::PostExit => Some(t!("settings.post_exit_example").into()),
            _ => None,
        }
    }
}

/// One environment variable: its name and value fields, saved by its owner on blur or Enter.
pub(crate) struct EnvRow {
    name: Entity<InputState>,
    value: Entity<InputState>,
    _subs: [Subscription; 2],
}

impl EnvRow {
    pub(crate) fn new<V: 'static>(
        name: &str,
        value: &str,
        save: fn(&mut V, &mut Context<V>),
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("settings.env_name").to_string())
                .default_value(name.to_owned())
        });
        let value = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("settings.env_value").to_string())
                .default_value(value.to_owned())
        });
        let on_event =
            move |this: &mut V, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<V>| {
                if let InputEvent::Blur | InputEvent::PressEnter { .. } = event {
                    save(this, cx);
                }
            };
        let subs = [
            cx.subscribe(&name, on_event),
            cx.subscribe(&value, on_event),
        ];
        Self {
            name,
            value,
            _subs: subs,
        }
    }
}

/// The variables the rows hold; rows without a usable name are left out.
pub(crate) fn env_of(rows: &[EnvRow], cx: &App) -> BTreeMap<String, String> {
    rows.iter()
        .filter_map(|row| {
            let name = row.name.read(cx).value().trim().to_string();
            let value = row.value.read(cx).value().to_string();
            (!name.is_empty() && !name.contains(char::is_whitespace)).then_some((name, value))
        })
        .collect()
}

/// Removes the environment variable row at an index.
pub(crate) type RemoveEnv = Rc<dyn Fn(usize, &mut App)>;

/// The environment variables' heading with its Add button, then a row per variable.
pub(crate) fn env_block(
    key: &str,
    rows: &[EnvRow],
    on_add: impl Fn(&mut Window, &mut App) + 'static,
    on_remove: RemoveEnv,
    cx: &App,
) -> gpui::Div {
    let c = cx.theme().colors;
    let mono = cx.theme().mono.clone();
    v_flex()
        .gap(px(8.))
        .child(
            h_flex()
                .child(
                    div()
                        .flex_1()
                        .font_weight(W_SEMIBOLD)
                        .child(t!("settings.env").to_string()),
                )
                .child(
                    Button::new(SharedString::from(format!("{key}-add-env")))
                        .outline()
                        .size(ButtonSize::Xs)
                        .label(format!("+ {}", t!("settings.env_add")))
                        .on_click(move |_, window, cx| on_add(window, cx)),
                ),
        )
        .children(rows.iter().enumerate().map(|(i, row)| {
            let remove = on_remove.clone();
            h_flex()
                .gap(px(8.))
                .child(
                    TextField::new(&row.name)
                        .w(px(220.))
                        .font_family(mono.clone()),
                )
                .child(div().text_color(c.muted).child("="))
                .child(
                    TextField::new(&row.value)
                        .flex_1()
                        .font_family(mono.clone()),
                )
                .child(
                    Button::new(SharedString::from(format!("{key}-remove-env-{i}")))
                        .outline()
                        .icon(IconName::Close)
                        .tooltip(t!("settings.env_remove"))
                        .on_click(move |_, _, cx| remove(i, cx)),
                )
        }))
}

impl SettingsView {
    pub(super) fn save_env(&mut self, cx: &mut Context<Self>) {
        let env = env_of(&self.env, cx);
        write(cx, |s| s.launch.commands.env = env);
    }

    pub(super) fn list_runtimes(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let runtimes = runtime::blocking(riven_launch::java::downloaded)
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.runtimes = Some(runtimes);
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_runtime(&mut self, name: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let removed =
                runtime::blocking(move || riven_launch::java::remove_downloaded(&name)).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(Err(e)) = removed {
                    moonglass::toast::show(moonglass::toast::ToastKind::Error, e.to_string(), cx);
                }
                this.list_runtimes(cx);
                java_picker::rescan(cx);
            });
        })
        .detach();
    }

    /// The most memory as a big number over a bar dragged to change it, with the machine's total under it.
    fn memory_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let (max, min) = (self.memory_max, prefs(cx).launch.memory.min);
        let installed = riven_launch::java::total_memory_mb();
        let strong = |text: String| {
            div()
                .text_color(c.text)
                .font_weight(FontWeight::BOLD)
                .child(text)
        };
        v_flex()
            .gap(px(14.))
            .px(px(20.))
            .py(px(18.))
            .rounded(px(12.))
            .border_1()
            .border_color(edge(cx))
            .bg(super::card_bg(cx))
            .child(
                h_flex()
                    .items_end()
                    .gap(px(16.))
                    .child(
                        v_flex()
                            .flex_1()
                            .child(card_title(t!("settings.memory")))
                            .child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(30.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(amount(max)),
                            )
                            .child(
                                div()
                                    .text_color(c.muted)
                                    .child(t!("settings.memory_for_game").to_string()),
                            ),
                    )
                    .child(
                        v_flex()
                            .items_end()
                            .text_color(c.muted)
                            .line_height(relative(1.6))
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .child(t!("settings.memory_min").to_string())
                                    .child(strong(amount(min))),
                            )
                            .when_some(installed, |col, total| {
                                col.child(
                                    h_flex()
                                        .gap(px(4.))
                                        .child(t!("settings.memory_left").to_string())
                                        .child(strong(amount(total.saturating_sub(max)))),
                                )
                            }),
                    ),
            )
            .child(memory_bar(
                "settings-memory",
                &self.memory,
                max,
                min,
                window,
                cx,
            ))
            .into_any_element()
    }

    fn java_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let (installs, scanning) = java_picker::found(cx);
        let view = cx.entity().downgrade();
        let remove: RemoveJava = Rc::new(move |name, cx| {
            let _ = view.update(cx, |this, cx| this.remove_runtime(name, cx));
        });
        let own = self.runtimes.clone().unwrap_or_default();
        let head = h_flex()
            .gap(px(12.))
            .px(px(20.))
            .pt(px(16.))
            .pb(px(12.))
            .child(card_title("Java").flex_1())
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .child(t!("java.found", n = installs.len()).to_string()),
            )
            .child(rescan_button("rescan-java", scanning));
        let args = v_flex()
            .gap(px(8.))
            .px(px(20.))
            .pt(px(14.))
            .pb(px(18.))
            .border_t_1()
            .border_color(c.border)
            .child(
                h_flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(
                        div()
                            .font_weight(W_SEMIBOLD)
                            .child(t!("settings.jvm_args").to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(t!("settings.jvm_args_hint").to_string()),
                    ),
            )
            .child(TextArea::new(self.area(Text::JvmArgs)));
        card(12., vec![], cx)
            .overflow_hidden()
            .child(head)
            .child(java_list(
                "settings-java",
                &self.java,
                &self.java_scroll,
                &own,
                Some(remove),
                cx,
            ))
            .child(
                div()
                    .px(px(20.))
                    .pt(px(12.))
                    .pb(px(16.))
                    .child(self.java.clone()),
            )
            .child(args)
            .into_any_element()
    }

    fn window_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let game = prefs(cx).launch.window;
        let parts = window_parts(
            "settings-window",
            self.field(Text::Width),
            self.field(Text::Height),
            game,
            Rc::new(|w, _, cx| write(cx, |s| s.launch.window = w)),
            window,
            cx,
        );
        h_flex()
            .gap(px(22.))
            .px(px(20.))
            .py(px(18.))
            .rounded(px(12.))
            .border_1()
            .border_color(edge(cx))
            .bg(super::card_bg(cx))
            .child(parts.screen)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .child(
                        v_flex().child(card_title(t!("settings.window"))).child(
                            div()
                                .mt(px(4.))
                                .text_size(px(16.))
                                .font_weight(W_SEMIBOLD)
                                .child(parts.label),
                        ),
                    )
                    .child(parts.size)
                    .child(parts.fullscreen),
            )
            .into_any_element()
    }

    /// The commands around the game as three numbered steps, then its environment variables.
    fn launch_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let launch = prefs(cx).launch.clone();
        let step = |n: u32, current: bool, last: bool, body: AnyElement| {
            h_flex()
                .items_stretch()
                .gap(px(14.))
                .child(
                    v_flex()
                        .w(px(22.))
                        .flex_none()
                        .items_center()
                        .child(
                            div()
                                .size(px(22.))
                                .rounded(px(11.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.))
                                .font_weight(W_SEMIBOLD)
                                .map(|d| {
                                    if current {
                                        d.bg(c.accent.opacity(0.3)).text_color(c.text)
                                    } else {
                                        d.bg(c.sel).text_color(c.text2)
                                    }
                                })
                                .child(n.to_string()),
                        )
                        .when(!last, |col| {
                            col.child(div().flex_1().w(px(2.)).my(px(4.)).bg(edge(cx)))
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(!last, |d| d.pb(px(16.)))
                        .child(body),
                )
        };
        let field = |title: AnyElement, kind: Text| {
            v_flex()
                .gap(px(6.))
                .child(title)
                .child(TextField::new(self.field(kind)).font_family(mono.clone()))
                .into_any_element()
        };
        let title = |text: String| div().font_weight(W_SEMIBOLD).child(text).into_any_element();
        let wrapper = self
            .field(Text::Wrapper)
            .read(cx)
            .value()
            .trim()
            .to_string();
        let command = [
            wrapper,
            format!(
                "java -Xms{}M -Xmx{}M … net.minecraft.client.main.Main",
                launch.memory.min, self.memory_max
            ),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        let game = v_flex()
            .gap(px(8.))
            .child(field(
                h_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_weight(W_SEMIBOLD)
                            .child(t!("settings.step_game").to_string()),
                    )
                    .child(
                        div()
                            .text_color(c.muted)
                            .child(format!("· {}", t!("settings.wrapper").to_lowercase())),
                    )
                    .into_any_element(),
                Text::Wrapper,
            ))
            .child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_dashed()
                    .border_color(edge(cx))
                    .bg(c.panel)
                    .font_family(mono.clone())
                    .text_size(px(11.5))
                    .text_color(c.muted)
                    .truncate()
                    .child(command),
            )
            .into_any_element();
        let view = cx.entity().downgrade();
        let added = view.clone();
        let env = env_block(
            "settings",
            &self.env,
            move |window, cx| {
                let _ = added.update(cx, |this, cx| {
                    this.env
                        .push(EnvRow::new("", "", SettingsView::save_env, window, cx));
                    cx.notify();
                });
            },
            Rc::new(move |i, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.env.remove(i);
                    this.save_env(cx);
                    cx.notify();
                });
            }),
            cx,
        )
        .mt(px(18.))
        .pt(px(14.))
        .border_t_1()
        .border_color(c.border);
        v_flex()
            .gap(px(4.))
            .px(px(20.))
            .py(px(18.))
            .rounded(px(12.))
            .border_1()
            .border_color(edge(cx))
            .bg(super::card_bg(cx))
            .child(card_title(t!("instance_settings.launch")).mb(px(12.)))
            .child(step(
                1,
                false,
                false,
                field(
                    title(t!("instance_settings.pre_launch").into()),
                    Text::PreLaunch,
                ),
            ))
            .child(step(2, true, false, game))
            .child(step(
                3,
                false,
                true,
                field(
                    title(t!("instance_settings.post_exit").into()),
                    Text::PostExit,
                ),
            ))
            .child(env)
            .into_any_element()
    }

    pub(super) fn game(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.mark("memory", self.memory_card(window, cx), cx),
            self.mark("java", self.java_card(cx), cx),
            self.mark("window", self.window_card(window, cx), cx),
            self.mark("launch", self.launch_card(cx), cx),
        ]
    }
}
