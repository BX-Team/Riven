mod about;
mod accounts;
pub mod general;
pub mod launch;
mod storage;

pub mod licenses;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Rgba, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, relative,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Animation, AnimationExt as _, canvas};
use gpui_base::input::{InputEvent, InputState, TextareaState};
use gpui_base::slider::{SliderEvent, SliderState};
use riven_format::Settings as Prefs;
use rust_i18n::t;

use crate::gui::common::state::AppState;
use crate::gui::shell::app::{SIDEBAR_WIDTH, nav_row};
use crate::gui::widgets::java_picker::JavaPicker;
use launch::{AREAS, EnvRow, FIELDS, Text};
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, IconName, Tabs, TextField, W_SEMIBOLD, caption, h_flex, icon, v_flex};
use storage::Folder;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Game,
    Accounts,
    BxId,
    Storage,
    About,
}

/// The pages listed at the top of the navigation; About sits apart at its bottom.
const PAGES: [Page; 5] = [
    Page::General,
    Page::Game,
    Page::Accounts,
    Page::BxId,
    Page::Storage,
];

impl Page {
    fn title(self) -> String {
        match self {
            Page::General => t!("settings.general"),
            Page::Game => t!("settings.game"),
            Page::Accounts => t!("settings.accounts"),
            Page::BxId => t!("settings.bxid"),
            Page::Storage => t!("settings.storage"),
            Page::About => t!("settings.about"),
        }
        .into()
    }

    /// The heading over the page; About opens with the logo instead.
    fn heading(self) -> Option<String> {
        match self {
            Page::Accounts => Some(t!("settings.accounts_title").into()),
            Page::About => None,
            page => Some(page.title()),
        }
    }

    fn description(self) -> Option<String> {
        match self {
            Page::Game => Some(t!("settings.game_description").into()),
            Page::Accounts => Some(t!("settings.accounts_description").into()),
            Page::BxId => Some(t!("settings.bxid_description").into()),
            _ => None,
        }
    }

    fn gap(self) -> f32 {
        match self {
            Page::General => 22.,
            Page::Game | Page::Storage => 16.,
            Page::Accounts | Page::BxId | Page::About => 18.,
        }
    }
}

/// A setting the navigation's search finds: its title key, page, group heading key,
/// and the anchor of the block that holds it, which opening it scrolls to and flashes.
struct Found {
    title: &'static str,
    page: Page,
    group: Option<&'static str>,
    anchor: &'static str,
}

const fn found(
    title: &'static str,
    page: Page,
    group: Option<&'static str>,
    anchor: &'static str,
) -> Found {
    Found {
        title,
        page,
        group,
        anchor,
    }
}

/// The block a search hit opened, flashed once.
#[derive(Clone, Copy)]
struct Flash {
    anchor: &'static str,
    serial: usize,
}

const APPEARANCE: Option<&str> = Some("settings.appearance");
const LAUNCHER: Option<&str> = Some("settings.launcher");
const DISCORD: Option<&str> = Some("settings.discord");
const MEMORY: Option<&str> = Some("settings.memory");
const JAVA: Option<&str> = Some("instance_settings.java");
const WINDOW: Option<&str> = Some("settings.window");
const LAUNCH: Option<&str> = Some("instance_settings.launch");

/// Every setting the search knows, in page order.
const INDEX: &[Found] = &[
    found("settings.language", Page::General, LAUNCHER, "language"),
    found(
        "settings.theme_mode",
        Page::General,
        APPEARANCE,
        "appearance",
    ),
    found(
        "settings.theme_names",
        Page::General,
        APPEARANCE,
        "appearance",
    ),
    found(
        "settings.animations",
        Page::General,
        APPEARANCE,
        "animations",
    ),
    found(
        "settings.launcher_window",
        Page::General,
        LAUNCHER,
        "while_playing",
    ),
    found(
        "settings.restore_after_exit",
        Page::General,
        LAUNCHER,
        "restore",
    ),
    found("settings.developer_mode", Page::General, None, "developer"),
    found("settings.discord_search", Page::General, DISCORD, "discord"),
    found("settings.memory_search", Page::Game, MEMORY, "memory"),
    found("settings.java_path", Page::Game, JAVA, "java"),
    found("settings.java_custom_search", Page::Game, JAVA, "java"),
    found("settings.downloaded_java_search", Page::Game, JAVA, "java"),
    found("java.rescan", Page::Game, JAVA, "java"),
    found("settings.jvm_args", Page::Game, JAVA, "java"),
    found("settings.window_size", Page::Game, WINDOW, "window"),
    found("settings.window_fullscreen", Page::Game, WINDOW, "window"),
    found("settings.tools_search", Page::Game, LAUNCH, "launch"),
    found("instance_settings.pre_launch", Page::Game, LAUNCH, "launch"),
    found("settings.wrapper_search", Page::Game, LAUNCH, "launch"),
    found("instance_settings.post_exit", Page::Game, LAUNCH, "launch"),
    found("settings.env", Page::Game, LAUNCH, "launch"),
    found("accounts.add_microsoft", Page::Accounts, None, "accounts"),
    found("accounts.add_offline", Page::Accounts, None, "accounts"),
    found("bxid.enabled", Page::BxId, None, "bxid"),
    found("bxid.skins", Page::BxId, None, "skins"),
    found("bxid.sound", Page::BxId, None, "sound"),
    found("settings.data_folder", Page::Storage, None, "used"),
    found(
        "settings.clear_cache_search",
        Page::Storage,
        None,
        "folders",
    ),
    found("settings.clear_logs_search", Page::Storage, None, "folders"),
    found("folders.sweep_unused", Page::Storage, None, "sweep"),
    found("folders.backups", Page::Storage, None, "backups"),
    found("update.check", Page::About, None, "updates"),
    found("update.auto", Page::About, None, "updates"),
    found("settings.whats_new", Page::About, None, "updates"),
    found("about.licenses_search", Page::About, None, "licenses"),
    found("about.copy", Page::About, None, "copy"),
    found("about.version", Page::About, None, "info"),
];

/// The launcher settings screen: its own page list on the left, cards on the right.
pub struct SettingsView {
    page: Page,
    search: Entity<InputState>,
    fields: Vec<(Text, Entity<InputState>)>,
    areas: Vec<(Text, Entity<TextareaState>)>,
    env: Vec<EnvRow>,
    java: Entity<JavaPicker>,
    /// The game's most memory in MB, on a bar dragged like a slider.
    memory: Entity<SliderState>,
    /// The bar's value while it is dragged, saved on release.
    memory_max: u32,
    sizes: Option<Vec<(Folder, u64)>>,
    /// Java runtimes Riven downloaded, once listed for the Game page.
    runtimes: Option<Vec<riven_launch::java::Downloaded>>,
    scroll: gpui::ScrollHandle,
    java_scroll: gpui::ScrollHandle,
    flash: Option<Flash>,
    flashes: usize,
    /// Set when a hit is opened; the flashed block scrolls into view on its next paint.
    reveal: Rc<Cell<bool>>,
    _subs: Vec<Subscription>,
}

pub(super) fn prefs(cx: &App) -> &Prefs {
    &AppState::global(cx).read(cx).settings
}

pub(super) fn write(cx: &mut App, edit: impl FnOnce(&mut Prefs)) {
    AppState::global(cx).update(cx, |state, cx| state.update_settings(edit, cx));
}

pub(super) fn reapply_theme(cx: &mut App) {
    let appearance = prefs(cx).appearance.clone();
    super::apply_theme(&appearance, None, cx);
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut fields = Vec::new();
        let mut subs = Vec::new();
        // On Linux the desktop's light or dark mode arrives from the portal after startup.
        subs.push(cx.observe_window_appearance(window, |_, _, cx| reapply_theme(cx)));
        subs.push(
            cx.observe(&crate::gui::play::PlayState::global(cx), |_, _, cx| {
                cx.notify()
            }),
        );
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("settings.search").to_string()));
        subs.push(cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        }));
        for kind in FIELDS {
            let value = kind.read(prefs(cx));
            let input = cx.new(|cx| {
                let state = InputState::new(window, cx).default_value(value);
                match kind.placeholder() {
                    Some(hint) => state.placeholder(hint),
                    None => state,
                }
            });
            subs.push(
                cx.subscribe(&input, move |_, input, event, cx| match event {
                    InputEvent::Blur | InputEvent::PressEnter { .. } => {
                        let value = input.read(cx).value().trim().to_string();
                        write(cx, |s| kind.write(&value, s));
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }),
            );
            fields.push((kind, input));
        }
        let mut areas = Vec::new();
        for kind in AREAS {
            let area = moonglass::textarea(kind.read(prefs(cx)), (2, 8), window, cx);
            subs.push(cx.subscribe(&area, move |_, area, event, cx| {
                if let InputEvent::Blur = event {
                    let value = area.read(cx).value().trim().to_string();
                    write(cx, |s| kind.write(&value, s));
                }
            }));
            areas.push((kind, area));
        }
        let env = prefs(cx)
            .launch
            .commands
            .env
            .clone()
            .into_iter()
            .map(|(name, value)| EnvRow::new(&name, &value, Self::save_env, window, cx))
            .collect();
        subs.push(
            cx.observe_in(&AppState::global(cx), window, |this, _, window, cx| {
                this.follow(window, cx);
                cx.notify();
            }),
        );
        let java = JavaPicker::new(
            "settings-java",
            prefs(cx).launch.java.clone(),
            None,
            |choice, cx| write(cx, |s| s.launch.java = choice),
            cx,
        );
        java.update(cx, |j, _| j.set_compact());
        let memory_max = prefs(cx).launch.memory.max;
        let memory = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(launch::memory_cap(memory_max) as f32)
                .step(launch::MEMORY_STEP as f32)
                .default_value(memory_max as f32)
        });
        subs.push(cx.subscribe(&memory, |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
            let max = (v.end().round() as u32).max(launch::MEMORY_STEP);
            this.memory_max = max;
            if let SliderEvent::Release(_) = event {
                write(cx, |s| {
                    s.launch.memory.max = max;
                    s.launch.memory.min = s.launch.memory.min.min(max);
                });
            }
            cx.notify();
        }));
        Self {
            page: Page::General,
            search,
            fields,
            areas,
            env,
            java,
            memory,
            memory_max,
            sizes: None,
            runtimes: None,
            scroll: gpui::ScrollHandle::new(),
            java_scroll: gpui::ScrollHandle::new(),
            flash: None,
            flashes: 0,
            reveal: Rc::default(),
            _subs: subs,
        }
    }

    fn area(&self, kind: Text) -> &Entity<TextareaState> {
        &self
            .areas
            .iter()
            .find(|(k, _)| *k == kind)
            .expect("every long setting has an area")
            .1
    }

    fn field(&self, kind: Text) -> &Entity<InputState> {
        &self
            .fields
            .iter()
            .find(|(k, _)| *k == kind)
            .expect("every text setting has a field")
            .1
    }

    /// Shows what other views, such as the first-run setup, changed meanwhile.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let launch = prefs(cx).launch.clone();
        if self.memory_max != launch.memory.max {
            self.memory_max = launch.memory.max;
            self.memory.update(cx, |m, cx| {
                m.set_value(launch.memory.max as f32, window, cx)
            });
        }
        self.java.update(cx, |j, cx| j.show(launch.java, cx));
    }

    /// Back to the first page, for each visit to the settings.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.open(Page::General, cx);
    }

    /// Opens the Game page, where an instance's inherited launch settings come from.
    pub fn open_game(&mut self, cx: &mut Context<Self>) {
        self.open(Page::Game, cx);
    }

    fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
        self.page = page;
        self.flash = None;
        match page {
            Page::Storage => self.measure(cx),
            Page::Game => self.list_runtimes(cx),
            _ => {}
        }
        cx.notify();
    }

    /// `el` as the block `anchor` names: when a search hit opened it, scrolled into view and flashed.
    fn mark(&self, anchor: &'static str, el: impl IntoElement, cx: &App) -> AnyElement {
        let Some(flash) = self.flash.filter(|f| f.anchor == anchor) else {
            return el.into_any_element();
        };
        let accent = cx.theme().colors.accent;
        let (scroll, reveal) = (self.scroll.clone(), self.reveal.clone());
        div()
            .relative()
            .child(el)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(10.))
                    .border_1()
                    .with_animation(
                        ("settings-flash", flash.serial),
                        Animation::new(Duration::from_millis(1800)),
                        move |d, t| {
                            let left = ((1. - t) / 0.7).min(1.);
                            d.bg(accent.opacity(0.22 * left))
                                .border_color(accent.opacity(0.9 * left))
                        },
                    ),
            )
            .child(
                canvas(
                    move |bounds, window, _| {
                        if !reveal.replace(false) {
                            return;
                        }
                        let view = scroll.bounds();
                        let offset = scroll.offset();
                        let y = (offset.y - (bounds.top() - view.top()) + px(24.))
                            .min(px(0.))
                            .max(-scroll.max_offset().y);
                        scroll.set_offset(gpui::point(offset.x, y));
                        window.refresh();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    /// What a page's navigation row says on its right: the account count, or that BX ID is off.
    fn nav_hint(page: Page, cx: &App) -> Option<String> {
        match page {
            Page::Accounts => {
                let n = AppState::global(cx).read(cx).accounts.accounts.len();
                (n > 0).then(|| n.to_string())
            }
            Page::BxId if !crate::gui::play::PlayState::enabled(cx) => {
                Some(t!("settings.off").into())
            }
            _ => None,
        }
    }

    /// The settings whose title or group holds the search text.
    fn hits(&self, cx: &App) -> Option<Vec<&'static Found>> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        if query.is_empty() {
            return None;
        }
        Some(
            INDEX
                .iter()
                .filter(|f| {
                    let group = f.group.map(|g| t!(g).to_string()).unwrap_or_default();
                    format!("{} {group}", t!(f.title))
                        .to_lowercase()
                        .contains(&query)
                })
                .collect(),
        )
    }

    fn render_hits(
        &self,
        hits: Vec<&'static Found>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let count = hits.len();
        v_flex()
            .gap(px(2.))
            .child(caption(t!("settings.found", n = count), cx))
            .children(hits.into_iter().enumerate().map(|(i, f)| {
                let place = match f.group {
                    Some(group) => format!("{} → {}", f.page.title(), t!(group)),
                    None => f.page.title(),
                };
                let (page, anchor) = (f.page, f.anchor);
                nav_row(("search-hit", i), false, window, cx)
                    .h_auto()
                    .py(px(7.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .text_color(c.text)
                                    .child(t!(f.title).to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(c.muted)
                                    .truncate()
                                    .child(place),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.search.update(cx, |s, cx| s.set_value("", window, cx));
                        this.open(page, cx);
                        this.flashes += 1;
                        this.flash = Some(Flash {
                            anchor,
                            serial: this.flashes,
                        });
                        this.reveal.set(true);
                    }))
            }))
            .when(count == 0, |col| {
                col.child(
                    div()
                        .px(px(8.))
                        .py(px(6.))
                        .text_color(c.muted)
                        .child(t!("settings.nothing_found").to_string()),
                )
            })
            .into_any_element()
    }

    fn render_pages(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let pages: Vec<_> = PAGES
            .iter()
            .map(|&page| {
                let active = page == self.page;
                nav_row(
                    SharedString::from(format!("page-{}", page as u8)),
                    active,
                    window,
                    cx,
                )
                .child(div().flex_1().child(page.title()))
                .when_some(Self::nav_hint(page, cx), |row, hint| {
                    row.child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(c.muted)
                            .child(hint),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| this.open(page, cx)))
                .into_any_element()
            })
            .collect();
        let selected = PAGES.iter().position(|p| *p == self.page);
        v_flex()
            .gap(px(2.))
            .child(caption(t!("sidebar.settings"), cx))
            .child(moonglass::motion::highlighted(
                "settings-nav",
                v_flex().gap(px(2.)),
                pages,
                selected,
                |d| d.rounded(px(6.)).bg(c.sel),
                window,
                cx,
            ))
            .into_any_element()
    }

    fn render_nav(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let back = nav_row("settings-back", false, window, cx)
            .text_color(c.text2)
            .child(icon(IconName::ArrowLeft, c.text2).size(px(14.)))
            .child(t!("settings.back").to_string())
            .on_click(|_, _, cx| {
                AppState::global(cx).update(cx, |s, cx| {
                    let home = s.home();
                    s.navigate(home, cx)
                });
            });
        let list = match self.hits(cx) {
            Some(hits) => self.render_hits(hits, window, cx),
            None => self.render_pages(window, cx),
        };
        let on_about = self.page == Page::About;
        let about = nav_row("settings-about", on_about, window, cx)
            .when(on_about, |row| row.bg(c.sel))
            .child(Page::About.title())
            .on_click(cx.listener(|this, _, _, cx| this.open(Page::About, cx)));
        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .bg(c.panel)
            .border_r_1()
            .border_color(c.border)
            .px(px(10.))
            .pt(px(14.))
            .pb(px(12.))
            .gap(px(2.))
            .child(back)
            .child(
                div().py(px(10.)).child(
                    TextField::new(&self.search)
                        .leading(IconName::Search)
                        .clearable(),
                ),
            )
            .child(list)
            .child(div().flex_1())
            .child(about)
            .child(
                div()
                    .px(px(8.))
                    .pt(px(8.))
                    .font_family(cx.theme().mono.clone())
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .child(format!(
                        "Riven {} · {}",
                        env!("CARGO_PKG_VERSION"),
                        env!("RIVEN_REV")
                    )),
            )
    }
}

fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let l = |x: f32, y: f32| x + (y - x) * t;
    Hsla::from(Rgba {
        r: l(a.r, b.r),
        g: l(a.g, b.g),
        b: l(a.b, b.b),
        a: l(a.a, b.a),
    })
}

/// A card's fill: a step off the page, toward the hovered row's color.
pub(crate) fn card_bg(cx: &App) -> Hsla {
    let c = cx.theme().colors;
    mix(c.bg, c.row, 0.5)
}

/// The edge of cards, fields and sunken controls, a little stronger than hairlines.
pub(crate) fn edge(cx: &App) -> Hsla {
    let c = cx.theme().colors;
    mix(c.border, c.sel, 0.8)
}

/// A bordered card; `rows` are split by hairlines.
pub(crate) fn card(radius: f32, rows: Vec<AnyElement>, cx: &App) -> Div {
    let c = cx.theme().colors;
    v_flex()
        .rounded(px(radius))
        .border_1()
        .border_color(edge(cx))
        .bg(card_bg(cx))
        .children(rows.into_iter().enumerate().map(|(i, row)| {
            div()
                .when(i > 0, |d| d.border_t_1().border_color(c.border))
                .child(row)
        }))
}

/// A setting: its title, an optional explanation under it, and its control on the right.
pub(crate) fn row(
    title: impl Into<SharedString>,
    hint: Option<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let c = cx.theme().colors;
    h_flex()
        .gap(px(16.))
        .px(px(18.))
        .py(px(14.))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(W_SEMIBOLD).child(title.into()))
                .when_some(hint, |col, hint| {
                    col.child(div().mt(px(3.)).text_color(c.muted).child(hint))
                }),
        )
        .child(div().flex_none().child(control))
}

/// A titled group of settings: its heading over its card.
pub(crate) fn section(
    title: impl Into<SharedString>,
    card: impl IntoElement,
    cx: &App,
) -> AnyElement {
    v_flex()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(W_SEMIBOLD)
                .text_color(cx.theme().colors.text2)
                .child(title.into()),
        )
        .child(card)
        .into_any_element()
}

/// The bold title inside a card that has no heading over it.
pub(crate) fn card_title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(W_SEMIBOLD)
        .child(text.into())
}

/// A few mutually exclusive choices side by side, in a sunken frame.
pub(crate) fn segmented(
    id: impl Into<gpui::ElementId>,
    labels: Vec<SharedString>,
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let c = cx.theme().colors;
    div()
        .p(px(2.))
        .rounded(px(8.))
        .border_1()
        .border_color(edge(cx))
        .bg(c.panel)
        .child(Tabs::new(id, labels, selected, on_select))
}

/// A checkbox with its label, all of it clickable.
pub(crate) fn checkbox(
    id: impl Into<gpui::ElementId>,
    checked: bool,
    label: impl IntoElement,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let c = cx.theme().colors;
    gpui_base::Checkbox::new(id)
        .checked(checked)
        .cursor_pointer()
        .on_change(move |state, _, window, cx| {
            on_change(state == gpui_base::CheckboxState::Checked, window, cx)
        })
        .child(
            h_flex()
                .items_start()
                .gap(px(8.))
                .child(
                    div()
                        .mt(px(2.))
                        .size(px(14.))
                        .flex_none()
                        .rounded(px(3.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|d| {
                            if checked {
                                d.bg(c.accent)
                                    .child(icon(IconName::Check, c.on_accent).size(px(11.)))
                            } else {
                                d.border_1().border_color(c.muted).bg(c.panel)
                            }
                        }),
                )
                .child(label),
        )
}

/// Text that acts as a link: accent-colored, opens what `on_click` does.
pub(crate) fn link(
    id: impl Into<gpui::ElementId>,
    text: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let c = cx.theme().colors;
    div()
        .id(id.into())
        .text_color(c.accent)
        .cursor_pointer()
        .hover(|d| d.underline())
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(text.into())
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blocks = match self.page {
            Page::General => self.general(cx),
            Page::Game => self.game(window, cx),
            Page::Accounts => self.accounts(cx),
            Page::BxId => self.bxid(cx),
            Page::Storage => self.storage(cx),
            Page::About => self.about(window, cx),
        };
        let c = cx.theme().colors;
        let page_id = self.page as usize;
        let head = self.page.heading().map(|heading| {
            v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .child(heading),
                )
                .when_some(self.page.description(), |col, text| {
                    col.child(
                        div()
                            .text_color(c.muted)
                            .line_height(relative(1.5))
                            .child(text),
                    )
                })
        });
        let mut items = Vec::new();
        if let Some(head) = head {
            items.push(moonglass::motion::enter_nth(
                ("settings-title", page_id),
                head,
                6.,
                0,
                window,
                cx,
            ));
        }
        for (i, block) in blocks.into_iter().enumerate() {
            items.push(moonglass::motion::enter_nth(
                ("settings-card", page_id * 100 + i),
                div().child(block),
                10.,
                i + 1,
                window,
                cx,
            ));
        }
        h_flex()
            .size_full()
            .items_start()
            .child(self.render_nav(window, cx))
            .child(
                div()
                    .id("settings-page")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div().px(px(36.)).pt(px(28.)).pb(px(40.)).child(
                            v_flex()
                                .w_full()
                                .max_w(px(760.))
                                .gap(px(self.page.gap()))
                                .children(items),
                        ),
                    ),
            )
    }
}
