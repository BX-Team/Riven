use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Rgba, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, WindowAppearance, div, img, px, relative,
    rgb,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Animation, AnimationExt as _, canvas};
use gpui_base::input::{InputState, TextareaState};
use gpui_base::slider::SliderState;
use gpui_base::{Slider, SliderIndicator, SliderTrack};
use moonglass::theme::{self, ActiveTheme as _, ThemeMode};
use moonglass::toast::ToastKind;
use moonglass::{
    Button, ButtonSize, ContainScroll as _, Dropdown, IconName, MenuItem, Switch, Tabs, TextArea,
    TextField, W_SEMIBOLD, caption, h_flex, icon, motion, nav_row, v_flex,
};

use crate::common::assets;
use crate::data::INSTANCES;
use crate::shell::app::{DOWNLOAD_URL, Demo, Route, SIDEBAR_WIDTH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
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
    fn title(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Game => "Game",
            Page::Accounts => "Accounts",
            Page::BxId => "BX ID",
            Page::Storage => "Storage",
            Page::About => "About",
        }
    }

    /// The heading over the page; About opens with the logo instead.
    fn heading(self) -> Option<&'static str> {
        match self {
            Page::Accounts => Some("Minecraft accounts"),
            Page::About => None,
            page => Some(page.title()),
        }
    }

    fn description(self) -> Option<&'static str> {
        match self {
            Page::Game => Some(
                "Defaults for every instance. An instance can override any group in its own settings.",
            ),
            Page::Accounts => {
                Some("Which account the game starts with. BX ID and friends are on the next page.")
            }
            Page::BxId => Some("Friends, playing together and skins."),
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

/// What the navigation's search finds: a setting, its page, its group,
/// and the anchor of the block that holds it, which opening it scrolls to and flashes.
const INDEX: &[(&str, Page, &str, &str)] = &[
    ("Language", Page::General, "Launcher", "language"),
    ("Appearance", Page::General, "Appearance", "appearance"),
    (
        "Theme: Graphite, Night, Moss, Ember, Day, Paper",
        Page::General,
        "Appearance",
        "appearance",
    ),
    ("Animations", Page::General, "Appearance", "animations"),
    (
        "Launcher window",
        Page::General,
        "Launcher",
        "while_playing",
    ),
    (
        "Bring back after the game exits",
        Page::General,
        "Launcher",
        "restore",
    ),
    ("Developer mode", Page::General, "", "developer"),
    (
        "Discord status (Rich Presence)",
        Page::General,
        "Discord status",
        "discord",
    ),
    ("Memory (RAM)", Page::Game, "Memory", "memory"),
    ("Java version", Page::Game, "Java", "java"),
    ("Path to Java", Page::Game, "Java", "java"),
    ("Downloaded Java (remove)", Page::Game, "Java", "java"),
    ("Search again", Page::Game, "Java", "java"),
    ("JVM arguments", Page::Game, "Java", "java"),
    ("Window size", Page::Game, "Game window", "window"),
    ("Fullscreen", Page::Game, "Game window", "window"),
    (
        "MangoHud, GameMode — through the wrapper",
        Page::Game,
        "Launch",
        "launch",
    ),
    ("Before launch", Page::Game, "Launch", "launch"),
    ("Wrapper (prime-run)", Page::Game, "Launch", "launch"),
    ("After exit", Page::Game, "Launch", "launch"),
    ("Environment variables", Page::Game, "Launch", "launch"),
    ("Sign in with Microsoft", Page::Accounts, "", "accounts"),
    ("Add an offline account", Page::Accounts, "", "accounts"),
    ("Friends and playing together", Page::BxId, "", "bxid"),
    ("BX ID skins in the game", Page::BxId, "", "skins"),
    ("Invite sound", Page::BxId, "", "sound"),
    ("Riven data folder", Page::Storage, "", "used"),
    ("Clear the cache", Page::Storage, "", "folders"),
    ("Clear the logs", Page::Storage, "", "folders"),
    ("Clean up unused", Page::Storage, "", "sweep"),
    ("World backups", Page::Storage, "", "backups"),
    ("Check for updates", Page::About, "", "updates"),
    ("Check at startup", Page::About, "", "updates"),
    ("What's new", Page::About, "", "updates"),
    ("Open-source licenses", Page::About, "", "licenses"),
    ("Copy for a bug report", Page::About, "", "copy"),
    ("Version", Page::About, "", "info"),
];

/// Made-up folders of the Storage page: name, what it holds, size in MB, whether it can be cleared and opened.
const FOLDERS: [(&str, &str, f32, bool, bool); 6] = [
    ("Instances", "Mods, worlds, configs", 6350., false, true),
    (
        "Java and game files",
        "Java, libraries, assets",
        1950.,
        false,
        true,
    ),
    ("File store", "Pack files", 2870., false, true),
    ("Cache", "Modrinth answers, icons", 84., true, true),
    ("Logs", "All but latest.log", 37., true, false),
    ("Settings", "Settings and accounts", 0.05, false, true),
];

/// Made-up Java runtimes: badge, name, vendor, path, and the size of the ones Riven downloaded.
const JAVAS: [(&str, &str, &str, &str, Option<&str>); 4] = [
    (
        "A",
        "Automatic",
        "",
        "Riven downloads the Java this Minecraft version needs",
        None,
    ),
    (
        "25",
        "Java 25.0.1",
        "Eclipse Adoptium · amd64",
        "~/.local/share/riven/java/temurin-25-x64/jdk-25.0.1+8-jre/bin/java",
        Some("204 MB"),
    ),
    (
        "21",
        "Java 21.0.9",
        "Eclipse Adoptium · amd64",
        "~/.local/share/riven/java/temurin-21-x64/jdk-21.0.9+10-jre/bin/java",
        Some("196 MB"),
    ),
    (
        "17",
        "Java 17.0.17",
        "OpenJDK · amd64",
        "/usr/lib/jvm/java-17-openjdk/bin/java",
        None,
    ),
];

/// The Java list shows this many rows, then scrolls inside its card.
const JAVA_ROWS: f32 = 5.;
/// A Java row's height: its 34 px badge and 8 px above and below.
const JAVA_ROW: f32 = 50.;
const JAVA_GAP: f32 = 2.;

/// The made-up machine's memory, in MB.
const RAM: u32 = 16 * 1024;
const MEMORY_MIN: u32 = 2048;

/// Window sizes offered before typing one.
const WINDOW_SIZES: [(u32, u32); 4] = [(854, 480), (1280, 720), (1600, 900), (1920, 1080)];

/// What Discord is told while a game runs.
#[derive(Clone, Copy)]
struct Discord {
    on: bool,
    pack: bool,
    version: bool,
    place: bool,
}

/// The launcher settings the demo keeps while the page is open.
pub struct Prefs {
    mode: ThemeMode,
    dark: &'static str,
    light: &'static str,
    language: SharedString,
    java: usize,
    fullscreen: bool,
    minimize: bool,
    restore: bool,
    auto_updates: bool,
    checked: bool,
    developer: bool,
    backup_worlds: bool,
    backup_copies: u32,
    bxid: bool,
    skins: bool,
    alert_sound: bool,
    discord: Discord,
    pub(crate) search: Entity<InputState>,
    /// The game's most memory in MB, on a bar dragged like a slider.
    pub(crate) memory: Entity<SliderState>,
    window_size: SharedString,
    width: Entity<InputState>,
    height: Entity<InputState>,
    jvm_args: Entity<TextareaState>,
    java_path: Entity<InputState>,
    pre_launch: Entity<InputState>,
    pub(crate) wrapper: Entity<InputState>,
    post_exit: Entity<InputState>,
    env: Vec<(Entity<InputState>, Entity<InputState>)>,
    java_scroll: gpui::ScrollHandle,
    page_scroll: gpui::ScrollHandle,
    /// The block a search hit opened, flashed once, and how many hits were opened.
    flash: Option<(&'static str, usize)>,
    flashes: usize,
    /// Set when a hit is opened; the flashed block scrolls into view on its next paint.
    reveal: Rc<Cell<bool>>,
}

fn field(value: &str, hint: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let (value, hint) = (value.to_owned(), hint.to_owned());
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(hint)
            .default_value(value)
    })
}

impl Prefs {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let env = vec![(
            field("__GL_THREADED_OPTIMIZATIONS", "NAME", window, cx),
            field("1", "value", window, cx),
        )];
        Self {
            mode: ThemeMode::Dark,
            dark: theme::DARK[0].id,
            light: theme::LIGHT[0].id,
            language: "en-US".into(),
            java: 0,
            fullscreen: false,
            minimize: false,
            restore: true,
            auto_updates: true,
            checked: false,
            developer: false,
            backup_worlds: false,
            backup_copies: 3,
            bxid: true,
            skins: true,
            alert_sound: true,
            discord: Discord {
                on: true,
                pack: true,
                version: true,
                place: false,
            },
            search: field("", "Search settings", window, cx),
            memory: cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(RAM as f32)
                    .step(512.)
                    .default_value(6144.)
            }),
            window_size: "1".into(),
            width: field("1280", "", window, cx),
            height: field("720", "", window, cx),
            jvm_args: moonglass::textarea(
                "-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200".into(),
                (2, 6),
                window,
                cx,
            ),
            java_path: field(
                "",
                "Your own Java: path to java or a JDK folder",
                window,
                cx,
            ),
            pre_launch: field("", "e.g. ./sync-config.sh", window, cx),
            wrapper: field("", "e.g. mangohud gamemoderun", window, cx),
            post_exit: field("", "e.g. ./backup.sh", window, cx),
            env,
            java_scroll: gpui::ScrollHandle::new(),
            page_scroll: gpui::ScrollHandle::new(),
            flash: None,
            flashes: 0,
            reveal: Rc::default(),
        }
    }

    fn memory_max(&self, cx: &App) -> u32 {
        (self.memory.read(cx).value().end().round() as u32).max(512)
    }
}

/// Switches palettes at once: moonglass fades through `Instant`, which the browser build lacks.
fn apply_theme(prefs: &Prefs, window: &Window, cx: &mut App) {
    let dark = match prefs.mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    let theme = cx.global_mut::<theme::Theme>();
    let (list, id) = if dark {
        (&theme.dark_themes, prefs.dark)
    } else {
        (&theme.light_themes, prefs.light)
    };
    let colors = list
        .iter()
        .find(|s| s.id == id)
        .unwrap_or(&list[0])
        .palette();
    theme.colors = colors;
    theme.dark = dark;
    gpui_base::Theme::global_mut(cx).appearance = if dark {
        gpui_base::ThemeAppearance::Dark
    } else {
        gpui_base::ThemeAppearance::Light
    };
    cx.refresh_windows();
}

fn toast(text: &'static str, cx: &mut App) {
    moonglass::toast::show(ToastKind::Info, text, cx);
}

/// "2 GB", "2.5 GB", "768 MB".
fn amount(mb: u32) -> String {
    if mb < 1024 {
        return format!("{mb} MB");
    }
    let gb = mb as f32 / 1024.;
    if (gb - gb.round()).abs() < 0.01 {
        format!("{} GB", gb.round() as u32)
    } else {
        format!("{gb:.1} GB")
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
fn card_bg(cx: &App) -> Hsla {
    let c = cx.theme().colors;
    mix(c.bg, c.row, 0.5)
}

/// The edge of cards, fields and sunken controls, a little stronger than hairlines.
fn edge(cx: &App) -> Hsla {
    let c = cx.theme().colors;
    mix(c.border, c.sel, 0.8)
}

/// A bordered card; `rows` are split by hairlines.
fn card(radius: f32, rows: Vec<AnyElement>, cx: &App) -> Div {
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
fn row(
    title: impl Into<SharedString>,
    hint: Option<&'static str>,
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
fn section(title: &'static str, card: impl IntoElement, cx: &App) -> AnyElement {
    v_flex()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(W_SEMIBOLD)
                .text_color(cx.theme().colors.text2)
                .child(title),
        )
        .child(card)
        .into_any_element()
}

/// The bold title inside a card that has no heading over it.
fn card_title(text: &'static str) -> Div {
    div().text_size(px(14.)).font_weight(W_SEMIBOLD).child(text)
}

/// A card of the Game and Storage pages, padded on its own.
fn panel(cx: &App) -> Div {
    div()
        .px(px(20.))
        .py(px(18.))
        .rounded(px(12.))
        .border_1()
        .border_color(edge(cx))
        .bg(card_bg(cx))
}

/// A few mutually exclusive choices side by side, in a sunken frame.
fn segmented(
    id: &'static str,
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
fn checkbox(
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

impl Demo {
    /// `el` as the block `anchor` names: when a search hit opened it, scrolled into view and flashed.
    fn mark(&self, anchor: &'static str, el: impl IntoElement, cx: &App) -> AnyElement {
        let Some((_, serial)) = self.prefs.flash.filter(|(a, _)| *a == anchor) else {
            return el.into_any_element();
        };
        let accent = cx.theme().colors.accent;
        let (scroll, reveal) = (self.prefs.page_scroll.clone(), self.prefs.reveal.clone());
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
                        ("settings-flash", serial),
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

    fn set(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Prefs)) {
        edit(&mut self.prefs);
        cx.notify();
    }

    fn hits(
        &self,
        cx: &App,
    ) -> Option<Vec<&'static (&'static str, Page, &'static str, &'static str)>> {
        let query = self.prefs.search.read(cx).value().trim().to_lowercase();
        if query.is_empty() {
            return None;
        }
        Some(
            INDEX
                .iter()
                .filter(|(title, _, group, _)| {
                    format!("{title} {group}").to_lowercase().contains(&query)
                })
                .collect(),
        )
    }

    pub fn render_settings_nav(
        &self,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let back = nav_row("settings-back", false, window, cx)
            .text_color(c.text2)
            .child(icon(IconName::ArrowLeft, c.text2).size(px(14.)))
            .child("Library")
            .on_click(cx.listener(|this, _, window, cx| {
                let home = Route::Instance(this.last_instance);
                this.navigate(home, window, cx)
            }));
        let list = match self.hits(cx) {
            Some(hits) => {
                let count = hits.len();
                v_flex()
                    .gap(px(2.))
                    .child(caption(format!("Found: {count}"), cx))
                    .children(hits.into_iter().enumerate().map(
                        |(i, &(title, to, group, anchor))| {
                            let place = if group.is_empty() {
                                to.title().to_owned()
                            } else {
                                format!("{} → {group}", to.title())
                            };
                            nav_row(("search-hit", i), false, window, cx)
                                .h_auto()
                                .py(px(7.))
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .gap(px(2.))
                                        .child(div().truncate().text_color(c.text).child(title))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(c.muted)
                                                .truncate()
                                                .child(place),
                                        ),
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.prefs
                                        .search
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                    this.navigate(Route::Settings(to), window, cx);
                                    this.prefs.flashes += 1;
                                    this.prefs.flash = Some((anchor, this.prefs.flashes));
                                    this.prefs.reveal.set(true);
                                }))
                        },
                    ))
                    .when(count == 0, |col| {
                        col.child(
                            div()
                                .px(px(8.))
                                .py(px(6.))
                                .text_color(c.muted)
                                .child("Nothing found"),
                        )
                    })
                    .into_any_element()
            }
            None => {
                let rows: Vec<AnyElement> = PAGES
                    .iter()
                    .map(|&p| {
                        let hint = match p {
                            Page::Accounts => Some("2"),
                            Page::BxId if !self.prefs.bxid => Some("off"),
                            _ => None,
                        };
                        nav_row(("page", p as usize), p == page, window, cx)
                            .child(div().flex_1().child(p.title()))
                            .when_some(hint, |row, hint| {
                                row.child(
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(c.muted)
                                        .child(hint),
                                )
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.prefs.flash = None;
                                this.navigate(Route::Settings(p), window, cx)
                            }))
                            .into_any_element()
                    })
                    .collect();
                let selected = PAGES.iter().position(|p| *p == page);
                v_flex()
                    .gap(px(2.))
                    .child(caption("SETTINGS", cx))
                    .child(motion::highlighted(
                        "settings-nav",
                        v_flex().gap(px(2.)),
                        rows,
                        selected,
                        |d| d.rounded(px(6.)).bg(c.sel),
                        window,
                        cx,
                    ))
                    .into_any_element()
            }
        };
        let on_about = page == Page::About;
        let about = nav_row("settings-about", on_about, window, cx)
            .when(on_about, |row| row.bg(c.sel))
            .child("About")
            .on_click(cx.listener(|this, _, window, cx| {
                this.prefs.flash = None;
                this.navigate(Route::Settings(Page::About), window, cx)
            }));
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
                    TextField::new(&self.prefs.search)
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
                    .child(format!("Riven {} · demo", env!("CARGO_PKG_VERSION"))),
            )
    }

    pub fn render_settings(
        &self,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let blocks = match page {
            Page::General => self.general(cx),
            Page::Game => self.game(window, cx),
            Page::Accounts => self.accounts(cx),
            Page::BxId => self.bxid(cx),
            Page::Storage => self.storage(cx),
            Page::About => self.about(cx),
        };
        let c = cx.theme().colors;
        let id = page as usize;
        let mut items = Vec::new();
        if let Some(heading) = page.heading() {
            let head = v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .child(heading),
                )
                .when_some(page.description(), |col, text| {
                    col.child(
                        div()
                            .text_color(c.muted)
                            .line_height(relative(1.5))
                            .child(text),
                    )
                });
            items.push(motion::enter_nth(
                ("settings-title", id),
                head,
                6.,
                0,
                window,
                cx,
            ));
        }
        for (i, block) in blocks.into_iter().enumerate() {
            items.push(motion::enter_nth(
                ("settings-card", id * 100 + i),
                div().child(block),
                10.,
                i + 1,
                window,
                cx,
            ));
        }
        div()
            .id(("settings-page", id))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.prefs.page_scroll)
            .child(
                div().px(px(36.)).pt(px(28.)).pb(px(40.)).child(
                    v_flex()
                        .w_full()
                        .max_w(px(760.))
                        .gap(px(page.gap()))
                        .children(items),
                ),
            )
    }

    /// The dark or light themes in a row, the picked one ringed.
    fn theme_row(
        &self,
        dark: bool,
        label: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let (list, current) = if dark {
            (theme::DARK, self.prefs.dark)
        } else {
            (theme::LIGHT, self.prefs.light)
        };
        let tiles = list.iter().map(|spec| {
            let p = spec.palette();
            let id = spec.id;
            let picked = id == current;
            let bar = |w: f32, h: f32, radius: f32, color| {
                div().w(px(w)).h(px(h)).rounded(px(radius)).bg(color)
            };
            v_flex()
                .id(SharedString::from(format!("theme-{id}")))
                .gap(px(6.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    if dark {
                        this.prefs.dark = id;
                    } else {
                        this.prefs.light = id;
                    }
                    apply_theme(&this.prefs, window, cx);
                }))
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
        });
        v_flex()
            .gap(px(8.))
            .when_some(label, |col, label| {
                col.child(div().text_size(px(12.)).text_color(c.muted).child(label))
            })
            .child(h_flex().flex_wrap().gap(px(10.)).children(tiles))
            .into_any_element()
    }

    /// Dark, light or the system's: three buttons, each with a swatch of what it shows.
    fn mode_buttons(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let find = |list: &'static [theme::Spec], id: &str| {
            list.iter()
                .find(|s| s.id == id)
                .unwrap_or(&list[0])
                .palette()
                .bg
        };
        let (dark_bg, light_bg) = (
            find(theme::DARK, self.prefs.dark),
            find(theme::LIGHT, self.prefs.light),
        );
        let modes = [
            (ThemeMode::Dark, "Dark"),
            (ThemeMode::Light, "Light"),
            (ThemeMode::System, "System"),
        ];
        h_flex()
            .gap(px(8.))
            .children(modes.into_iter().enumerate().map(|(i, (m, label))| {
                let on = m == self.prefs.mode;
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
                    .id(("mode", i))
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
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.prefs.mode = m;
                        apply_theme(&this.prefs, window, cx);
                    }))
                    .child(swatch)
                    .child(label)
            }))
            .into_any_element()
    }

    fn updates(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let version = env!("CARGO_PKG_VERSION");
        let (status, tile) = if self.prefs.checked {
            ("this is the latest version", (c.ok.opacity(0.15), c.ok))
        } else {
            ("last checked 5 min ago", (c.sel, c.text2))
        };
        let view = cx.entity().downgrade();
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
                            .child(icon(IconName::Refresh, tile.1).size(px(18.))),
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
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_color(c.muted)
                                            .child(format!("\u{a0}· {status}")),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .mt(px(3.))
                                    .gap(px(14.))
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .child(
                                        div()
                                            .id("whats-new")
                                            .text_color(c.accent)
                                            .cursor_pointer()
                                            .hover(|d| d.underline())
                                            .child(format!("What's new in {version}"))
                                            .on_click(|_, _, cx| {
                                                toast(
                                                    "The app shows the release notes of its version.",
                                                    cx,
                                                )
                                            }),
                                    )
                                    .child(checkbox(
                                        "auto-update",
                                        self.prefs.auto_updates,
                                        div().child("Check at startup"),
                                        move |on, _, cx| {
                                            let _ = view.update(cx, |this, cx| {
                                                this.set(cx, |p| p.auto_updates = on)
                                            });
                                        },
                                        cx,
                                    )),
                            ),
                    )
                    .child(
                        Button::new("check-update")
                            .label("Check")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set(cx, |p| p.checked = true)
                            })),
                    ),
            )
            .into_any_element()
    }

    fn discord_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let d = self.prefs.discord;
        let view = cx.entity().downgrade();
        let main_view = view.clone();
        let main = row(
            "Show what I'm playing",
            Some("Needs Discord running on this computer"),
            Switch::new("discord", d.on)
                .large()
                .accessible("Discord status")
                .on_change(move |on, _, cx| {
                    let _ = main_view.update(cx, |this, cx| this.set(cx, |p| p.discord.on = on));
                }),
            cx,
        );
        if !d.on {
            return card(12., vec![main.into_any_element()], cx).into_any_element();
        }
        type Flag = fn(&mut Discord) -> &mut bool;
        let options: [(&str, &str, &str, bool, Flag); 3] = [
            (
                "discord-pack",
                "Pack name",
                "Instead of just “Minecraft”",
                d.pack,
                |d| &mut d.pack,
            ),
            (
                "discord-version",
                "Version and loader",
                "Such as 1.21.4 · Fabric",
                d.version,
                |d| &mut d.version,
            ),
            (
                "discord-place",
                "Where I play",
                "A singleplayer world or the server address",
                d.place,
                |d| &mut d.place,
            ),
        ];
        let options = v_flex()
            .flex_1()
            .gap(px(10.))
            .children(options.into_iter().map(|(id, title, hint, on, flag)| {
                let view = view.clone();
                checkbox(
                    id,
                    on,
                    v_flex()
                        .child(div().font_weight(FontWeight::MEDIUM).child(title))
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(hint),
                        ),
                    move |on, _, cx| {
                        let _ = view
                            .update(cx, |this, cx| this.set(cx, |p| *flag(&mut p.discord) = on));
                    },
                    cx,
                )
            }));
        let instance = &INSTANCES[self.last_instance];
        let mut first = vec![if d.pack {
            instance.name.to_owned()
        } else {
            "Playing through Riven".to_owned()
        }];
        if d.version {
            first.push(instance.minecraft.to_owned());
            first.push(
                instance
                    .loader
                    .map_or("Vanilla", |(name, _)| name)
                    .to_owned(),
            );
        }
        let second = if d.place {
            "On [address]"
        } else {
            "Riven Launcher"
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
                    .child("Playing"),
            )
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(img(assets::LOGO).size(px(64.)).flex_none().rounded(px(8.)))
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
                            .child(text(first.join(" · ")))
                            .child(text(second.to_owned()))
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_family(cx.theme().mono.clone())
                                    .text_color(c.ok)
                                    .child(
                                        icon(IconName::Custom(assets::GAMEPAD), c.ok).size(px(14.)),
                                    )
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
                    .child("WHAT FRIENDS SEE"),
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

    fn general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let view = cx.entity().downgrade();
        let toggle = |id: &'static str, on: bool, set: fn(&mut Prefs, bool)| {
            let view = view.clone();
            Switch::new(id, on).large().on_change(move |on, _, cx| {
                let _ = view.update(cx, |this, cx| this.set(cx, |p| set(p, on)));
            })
        };
        let mode = self.prefs.mode;
        let system = mode == ThemeMode::System;
        let appearance = v_flex()
            .gap(px(16.))
            .px(px(18.))
            .py(px(16.))
            .child(self.mode_buttons(cx))
            .when(mode != ThemeMode::Light, |col| {
                col.child(self.theme_row(
                    true,
                    system.then_some("Dark theme — when the system is in dark mode"),
                    cx,
                ))
            })
            .when(mode != ThemeMode::Dark, |col| {
                col.child(self.theme_row(
                    false,
                    system.then_some("Light theme — when the system is in light mode"),
                    cx,
                ))
            });
        let animations = row(
            "Animations",
            Some("Smooth hover, switches and opening panels"),
            Switch::new("animations", !cx.reduce_motion())
                .large()
                .accessible("Animations")
                .on_change(|on, _, cx| cx.set_reduce_motion(!on)),
            cx,
        );
        let lang_view = view.clone();
        let language = row(
            "Language",
            None,
            Dropdown::new(
                "language",
                vec![
                    MenuItem::new("en-US", "English"),
                    MenuItem::new("ru-RU", "Русский"),
                ],
                Some(self.prefs.language.clone()),
                move |v, _, cx| {
                    if v.as_ref() != "en-US" {
                        toast("The demo is in English; the app also speaks Russian.", cx);
                    }
                    let _ = lang_view.update(cx, |this, cx| this.set(cx, |p| p.language = v));
                },
            )
            .width(px(200.)),
            cx,
        );
        let minimize = self.prefs.minimize;
        let seg_view = view.clone();
        let while_playing = row(
            "While playing",
            Some("Comes back by itself if the game crashes"),
            segmented(
                "while-playing",
                vec!["Keep".into(), "Minimize".into()],
                usize::from(minimize),
                move |i, _, cx| {
                    let _ = seg_view.update(cx, |this, cx| this.set(cx, |p| p.minimize = i == 1));
                },
                cx,
            ),
            cx,
        );
        let mut launcher = vec![
            self.mark("language", language, cx),
            self.mark("while_playing", while_playing, cx),
        ];
        if minimize {
            launcher.push(
                self.mark(
                    "restore",
                    row(
                        "Bring back after the game exits",
                        None,
                        toggle("restore", self.prefs.restore, |p, on| p.restore = on)
                            .accessible("Bring back after the game exits"),
                        cx,
                    ),
                    cx,
                ),
            );
        }
        let developer = row(
            "Developer mode",
            Some("Pack projects, releases and Git"),
            toggle("developer", self.prefs.developer, |p, on| p.developer = on)
                .accessible("Developer mode"),
            cx,
        )
        .px_0()
        .pt(px(16.))
        .pb_0()
        .border_t_1()
        .border_color(c.border);
        vec![
            section(
                "Appearance",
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
            section("Launcher", card(12., launcher, cx), cx),
            self.mark(
                "discord",
                section("Discord status", self.discord_card(cx), cx),
                cx,
            ),
            self.mark("developer", developer, cx),
        ]
    }

    fn memory_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let max = self.prefs.memory_max(cx);
        let share = |mb: f32| relative(mb / RAM as f32);
        // The value moves in steps; the fill glides between them.
        let shown = motion::glide("settings-memory-fill", max as f32, window, cx);
        let strong = |text: String| {
            div()
                .text_color(c.text)
                .font_weight(FontWeight::BOLD)
                .child(text)
        };
        let memory = &self.prefs.memory;
        let bar = Slider::new(memory)
            .w_full()
            .accessibility_label("Maximum")
            .child(
                SliderTrack::new(memory)
                    .w_full()
                    .h(px(30.))
                    .cursor_ew_resize()
                    .child(
                        SliderIndicator::new(memory)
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
                                    .w(share(MEMORY_MIN.min(max) as f32))
                                    .rounded_l(px(7.))
                                    .bg(c.accent.opacity(0.4)),
                            ),
                    ),
            );
        panel(cx)
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                h_flex()
                    .items_end()
                    .gap(px(16.))
                    .child(
                        v_flex()
                            .flex_1()
                            .child(card_title("Memory"))
                            .child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(30.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(amount(max)),
                            )
                            .child(div().text_color(c.muted).child("most the game gets")),
                    )
                    .child(
                        v_flex()
                            .items_end()
                            .text_color(c.muted)
                            .line_height(relative(1.6))
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .child("Minimum")
                                    .child(strong(amount(MEMORY_MIN))),
                            )
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .child("Left for the system")
                                    .child(strong(amount(RAM.saturating_sub(max)))),
                            ),
                    ),
            )
            .child(bar)
            .child(scale(cx))
            .when(max > RAM / 2, |col| {
                col.child(
                    h_flex()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .text_color(c.warn)
                        .child(icon(IconName::Alert, c.warn).size(px(14.)))
                        .child("Over half the RAM: the system and browser may run short"),
                )
            })
            .into_any_element()
    }

    fn java_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let rows = JAVAS
            .iter()
            .enumerate()
            .map(|(i, &(badge, name, vendor, path, own))| {
                let selected = self.prefs.java == i;
                let pick = h_flex()
                    .id(("java", i))
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.set(cx, |p| p.java = i)))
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
                                    .child(div().flex_none().font_weight(W_SEMIBOLD).child(name))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(c.muted)
                                            .child(vendor),
                                    ),
                            )
                            .child(
                                div()
                                    .mt(px(3.))
                                    .truncate()
                                    .font_family(mono.clone())
                                    .text_size(px(11.))
                                    .text_color(c.muted)
                                    .child(path),
                            ),
                    );
                h_flex()
                    .id(("java-row", i))
                    .flex_none()
                    .h(px(JAVA_ROW))
                    .gap(px(12.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .map(|d| if selected { d.bg(c.sel) } else { d.hover(|d| d.bg(c.row)) })
                    .child(pick)
                    .when_some(own, |row, size| {
                        row.child(
                            div()
                                .flex_none()
                                .px(px(7.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .bg(c.sel)
                                .text_size(px(11.))
                                .text_color(c.text2)
                                .child(format!("Downloaded by Riven · {size}")),
                        )
                        .child(
                            Button::new(("remove-java", i))
                                .outline()
                                .size(ButtonSize::Xs)
                                .icon(IconName::Trash)
                                .tooltip("Remove")
                                .on_click(|_, _, cx| {
                                    toast(
                                        "In the app this frees the space; Riven downloads it again when needed.",
                                        cx,
                                    )
                                }),
                        )
                    })
            });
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
                    .child(format!("Found: {}", JAVAS.len() - 1)),
            )
            .child(
                Button::new("rescan-java")
                    .outline()
                    .size(ButtonSize::Xs)
                    .icon(IconName::Refresh)
                    .label("Search again")
                    .on_click(|_, _, cx| toast("The app looks for Java on the machine again.", cx)),
            );
        let path = h_flex()
            .gap(px(8.))
            .px(px(20.))
            .pt(px(12.))
            .pb(px(16.))
            .child(
                TextField::new(&self.prefs.java_path)
                    .flex_1()
                    .font_family(mono.clone()),
            )
            .child(
                Button::new("java-browse")
                    .label("Browse…")
                    .on_click(|_, _, cx| toast("The app opens a file picker here.", cx)),
            )
            .child(Button::new("java-add").label("Add").on_click(|_, _, cx| {
                toast("The app runs the Java once to learn its version.", cx)
            }));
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
                    .child(div().font_weight(W_SEMIBOLD).child("JVM arguments"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child("separated by spaces"),
                    ),
            )
            .child(TextArea::new(&self.prefs.jvm_args));
        card(12., vec![], cx)
            .overflow_hidden()
            .child(head)
            .child(
                div()
                    .relative()
                    .mx(px(10.))
                    .child(
                        div()
                            .id("java-list")
                            .max_h(px(JAVA_ROWS * JAVA_ROW + (JAVA_ROWS - 1.) * JAVA_GAP))
                            .overflow_y_scroll()
                            .contain_scroll(&self.prefs.java_scroll)
                            .child(v_flex().gap(px(JAVA_GAP)).children(rows)),
                    )
                    .child(moonglass::scrollbar(&self.prefs.java_scroll)),
            )
            .child(path)
            .child(args)
            .into_any_element()
    }

    fn window_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let number = |input: &Entity<InputState>, fallback: u32| {
            input.read(cx).value().trim().parse().unwrap_or(fallback)
        };
        let (w, h): (u32, u32) = (
            number(&self.prefs.width, 1280),
            number(&self.prefs.height, 720),
        );
        let full = self.prefs.fullscreen;
        let mut sizes: Vec<MenuItem> = WINDOW_SIZES
            .iter()
            .enumerate()
            .map(|(i, (w, h))| MenuItem::new(i.to_string(), format!("{w} × {h}")))
            .collect();
        sizes.push(MenuItem::new("custom", "Custom"));
        let (width, height) = (self.prefs.width.clone(), self.prefs.height.clone());
        let view = cx.entity().downgrade();
        let size_view = view.clone();
        let presets = Dropdown::new(
            "window-size",
            sizes,
            Some(self.prefs.window_size.clone()),
            move |v, window, cx| {
                if let Some(&(w, h)) = v.parse::<usize>().ok().and_then(|i| WINDOW_SIZES.get(i)) {
                    width.update(cx, |s, cx| s.set_value(w.to_string(), window, cx));
                    height.update(cx, |s, cx| s.set_value(h.to_string(), window, cx));
                }
                let _ = size_view.update(cx, |this, cx| this.set(cx, |p| p.window_size = v));
            },
        )
        .width(px(150.));
        let (pw, ph) = if full {
            (189., 105.)
        } else {
            (
                (w as f32 / 1920.).min(1.) * 189.,
                (h as f32 / 1080.).min(1.) * 105.,
            )
        };
        let pw = motion::glide("settings-window-pw", pw, window, cx);
        let ph = motion::glide("settings-window-ph", ph, window, cx);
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
            );
        let size = h_flex()
            .gap(px(6.))
            .when(full, |row| row.opacity(0.4))
            .child(presets)
            .child(
                TextField::new(&self.prefs.width)
                    .w(px(64.))
                    .disabled(full)
                    .font_family(mono.clone()),
            )
            .child(div().text_color(c.muted).child("×"))
            .child(
                TextField::new(&self.prefs.height)
                    .w(px(64.))
                    .disabled(full)
                    .font_family(mono),
            );
        let fullscreen = h_flex()
            .gap(px(12.))
            .child(
                Switch::new("fullscreen", full)
                    .large()
                    .accessible("Fullscreen")
                    .on_change(move |on, _, cx| {
                        let _ = view.update(cx, |this, cx| this.set(cx, |p| p.fullscreen = on));
                    }),
            )
            .child(div().font_weight(W_SEMIBOLD).child("Fullscreen"));
        panel(cx)
            .flex()
            .items_center()
            .gap(px(22.))
            .child(screen)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .child(
                        v_flex().child(card_title("Game window")).child(
                            div()
                                .mt(px(4.))
                                .text_size(px(16.))
                                .font_weight(W_SEMIBOLD)
                                .child(if full {
                                    "Full screen".to_owned()
                                } else {
                                    format!("{w} × {h}")
                                }),
                        ),
                    )
                    .child(size)
                    .child(fullscreen),
            )
            .into_any_element()
    }

    fn launch_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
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
        let labeled = |title: AnyElement, input: &Entity<InputState>| {
            v_flex()
                .gap(px(6.))
                .child(title)
                .child(TextField::new(input).font_family(mono.clone()))
                .into_any_element()
        };
        let title =
            |text: &'static str| div().font_weight(W_SEMIBOLD).child(text).into_any_element();
        let wrapper = self.prefs.wrapper.read(cx).value().trim().to_string();
        let command = [
            wrapper,
            format!(
                "java -Xms{MEMORY_MIN}M -Xmx{}M … net.minecraft.client.main.Main",
                self.prefs.memory_max(cx)
            ),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        let game = v_flex()
            .gap(px(8.))
            .child(labeled(
                h_flex()
                    .gap(px(4.))
                    .child(div().font_weight(W_SEMIBOLD).child("Game"))
                    .child(div().text_color(c.muted).child("· wrapper"))
                    .into_any_element(),
                &self.prefs.wrapper,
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
        let env = v_flex()
            .gap(px(8.))
            .mt(px(18.))
            .pt(px(14.))
            .border_t_1()
            .border_color(c.border)
            .child(
                h_flex()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(W_SEMIBOLD)
                            .child("Environment variables"),
                    )
                    .child(
                        Button::new("add-env")
                            .outline()
                            .size(ButtonSize::Xs)
                            .label("+ Add")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let name = field("", "NAME", window, cx);
                                let value = field("", "value", window, cx);
                                this.set(cx, |p| p.env.push((name, value)));
                            })),
                    ),
            )
            .children(self.prefs.env.iter().enumerate().map(|(i, (name, value))| {
                h_flex()
                    .gap(px(8.))
                    .child(TextField::new(name).w(px(260.)).font_family(mono.clone()))
                    .child(div().text_color(c.muted).child("="))
                    .child(TextField::new(value).flex_1().font_family(mono.clone()))
                    .child(
                        Button::new(("remove-env", i))
                            .outline()
                            .icon(IconName::Close)
                            .tooltip("Remove")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set(cx, |p| {
                                    p.env.remove(i);
                                })
                            })),
                    )
            }));
        panel(cx)
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(card_title("Launch").mb(px(12.)))
            .child(step(
                1,
                false,
                false,
                labeled(title("Before launch"), &self.prefs.pre_launch),
            ))
            .child(step(2, true, false, game))
            .child(step(
                3,
                false,
                true,
                labeled(title("After exit"), &self.prefs.post_exit),
            ))
            .child(env)
            .into_any_element()
    }

    fn game(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.mark("memory", self.memory_card(window, cx), cx),
            self.mark("java", self.java_card(cx), cx),
            self.mark("window", self.window_card(window, cx), cx),
            self.mark("launch", self.launch_card(cx), cx),
        ]
    }

    fn storage(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let total: f32 = FOLDERS.iter().map(|f| f.2).sum();
        let size = |mb: f32| {
            if mb >= 1024. {
                format!("{:.1} GB", mb / 1024.)
            } else if mb >= 1. {
                format!("{mb:.0} MB")
            } else {
                format!("{:.0} KB", mb * 1024.)
            }
        };
        let colors: [Hsla; 6] = [
            c.accent,
            c.ok,
            c.warn,
            rgb(0xf08c6a).into(),
            rgb(0xc39af0).into(),
            c.muted,
        ];
        let used = panel(cx)
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                h_flex()
                    .items_end()
                    .gap(px(16.))
                    .child(
                        v_flex().flex_none().child(card_title("Used")).child(
                            div()
                                .mt(px(4.))
                                .text_size(px(30.))
                                .font_weight(FontWeight::BOLD)
                                .child(size(total)),
                        ),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(mono.clone())
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .child("~/.local/share/riven"),
                            )
                            .child(
                                Button::new("open-data")
                                    .icon(IconName::Folder)
                                    .label("Open")
                                    .on_click(|_, _, cx| {
                                        toast("The app opens the folder here.", cx)
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .h(px(14.))
                    .gap(px(2.))
                    .rounded(px(7.))
                    .overflow_hidden()
                    .bg(c.panel)
                    .children(FOLDERS.iter().zip(colors).map(|(f, color)| {
                        div()
                            .h_full()
                            .flex_none()
                            .w(relative(f.2 / total))
                            .min_w(px(3.))
                            .bg(color)
                    })),
            );
        let tiles = FOLDERS.iter().zip(colors).enumerate().map(
            |(i, (&(name, hint, mb, clear, open), color))| {
                v_flex()
                    .gap(px(4.))
                    .px(px(16.))
                    .py(px(14.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(edge(cx))
                    .bg(card_bg(cx))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(div().size(px(8.)).flex_none().rounded(px(4.)).bg(color))
                            .child(div().font_weight(W_SEMIBOLD).truncate().child(name)),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .font_family(mono.clone())
                            .text_size(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(size(mb)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .truncate()
                            .child(hint),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .mt(px(10.))
                            .when(open, |row| {
                                row.child(
                                    Button::new(("open-folder", i))
                                        .outline()
                                        .size(ButtonSize::Xs)
                                        .label("Open")
                                        .on_click(|_, _, cx| {
                                            toast("The app opens the folder here.", cx)
                                        }),
                                )
                            })
                            .when(clear, |row| {
                                row.child(
                                    Button::new(("clear-folder", i))
                                        .outline()
                                        .size(ButtonSize::Xs)
                                        .label("Clear")
                                        .on_click(|_, _, cx| {
                                            toast("The demo has no files to clear.", cx)
                                        }),
                                )
                            }),
                    )
            },
        );
        let grid = div().grid().grid_cols(3).gap(px(12.)).children(tiles);
        let view = cx.entity().downgrade();
        let copies_view = view.clone();
        let mut maintenance = vec![
            self.mark(
                "sweep",
                row(
                    "Unused files",
                    Some("Pack files no instance needs"),
                    Button::new("sweep-store")
                        .label("Clean up…")
                        .on_click(|_, _, cx| toast("The demo has no files to clean up.", cx)),
                    cx,
                ),
                cx,
            ),
            self.mark(
                "backups",
                row(
                    "Back up worlds before a pack update",
                    Some("To roll back if an update breaks a save"),
                    Switch::new("backup-worlds", self.prefs.backup_worlds)
                        .large()
                        .accessible("Back up worlds before a pack update")
                        .on_change(move |on, _, cx| {
                            let _ =
                                view.update(cx, |this, cx| this.set(cx, |p| p.backup_worlds = on));
                        }),
                    cx,
                ),
                cx,
            ),
        ];
        if self.prefs.backup_worlds {
            const KEEP: [u32; 3] = [3, 5, 10];
            maintenance.push(
                row(
                    "Copies kept per instance",
                    None,
                    segmented(
                        "backup-copies",
                        KEEP.iter()
                            .map(|n| SharedString::from(n.to_string()))
                            .collect(),
                        KEEP.iter()
                            .position(|n| *n == self.prefs.backup_copies)
                            .unwrap_or(0),
                        move |i, _, cx| {
                            let _ = copies_view
                                .update(cx, |this, cx| this.set(cx, |p| p.backup_copies = KEEP[i]));
                        },
                        cx,
                    ),
                    cx,
                )
                .into_any_element(),
            );
        }
        vec![
            self.mark("used", used, cx),
            self.mark("folders", grid, cx),
            card(12., maintenance, cx).into_any_element(),
        ]
    }

    fn accounts(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let account = |name: &'static str, kind: &'static str, active: bool, i: usize| {
            h_flex()
                .gap(px(12.))
                .px(px(18.))
                .py(px(12.))
                .child(
                    div()
                        .size(px(36.))
                        .flex_none()
                        .rounded(px(4.))
                        .bg(c.sel)
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.accent)
                        .child(&name[..1]),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(W_SEMIBOLD).child(name))
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(kind),
                        ),
                )
                .map(|row| {
                    if active {
                        row.child(
                            h_flex()
                                .gap(px(6.))
                                .text_color(c.ok)
                                .font_weight(FontWeight::MEDIUM)
                                .child(icon(IconName::Check, c.ok).size(px(14.)))
                                .child("Active"),
                        )
                    } else {
                        row.child(Button::new(("use-account", i)).label("Use").on_click(
                            |_, _, cx| {
                                toast("The app starts the game with the account picked here.", cx)
                            },
                        ))
                    }
                })
                .child(
                    Button::new(("remove-account", i))
                        .ghost()
                        .icon(IconName::Trash)
                        .tooltip("Remove the account")
                        .on_click(|_, _, cx| toast("The app asks before removing an account.", cx)),
                )
                .into_any_element()
        };
        vec![
            self.mark(
                "accounts",
                card(
                    10.,
                    vec![
                        account("Steve", "Microsoft", true, 0),
                        account("Alex", "Offline", false, 1),
                    ],
                    cx,
                ),
                cx,
            ),
            h_flex()
                .gap(px(8.))
                .child(
                    Button::new("add-microsoft")
                        .primary()
                        .size(ButtonSize::Md)
                        .label("Sign in with Microsoft")
                        .on_click(|_, _, cx| {
                            toast(
                                "Signing in with Microsoft happens in the app; tokens stay in your system keychain.",
                                cx,
                            )
                        }),
                )
                .child(
                    Button::new("add-offline")
                        .size(ButtonSize::Md)
                        .label("Add an offline account")
                        .on_click(|_, _, cx| {
                            toast(
                                "Offline accounts are for playing without a license, in the app.",
                                cx,
                            )
                        }),
                )
                .into_any_element(),
        ]
    }

    fn bxid(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let view = cx.entity();
        let toggle = |id: &'static str, on: bool, set: fn(&mut Prefs, bool)| {
            let view = view.clone();
            Switch::new(id, on).large().on_change(move |on, _, cx| {
                view.update(cx, |this, cx| this.set(cx, |p| set(p, on)))
            })
        };
        let main = h_flex()
            .gap(px(16.))
            .px(px(18.))
            .py(px(16.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(W_SEMIBOLD)
                            .child("Friends and playing together"),
                    )
                    .child(
                        div()
                            .mt(px(3.))
                            .text_color(c.muted)
                            .line_height(relative(1.45))
                            .child(
                                "BX ID sign-in, online status and shared worlds. Off, Riven only starts the game",
                            ),
                    ),
            )
            .child(
                toggle("bxid-enabled", self.prefs.bxid, |p, on| p.bxid = on)
                    .accessible("Friends and playing together"),
            );
        let main = card(10., vec![main.into_any_element()], cx).into_any_element();
        if !self.prefs.bxid {
            return vec![
                main,
                div()
                    .px(px(18.))
                    .py(px(16.))
                    .rounded(px(10.))
                    .border_1()
                    .border_dashed()
                    .border_color(edge(cx))
                    .bg(card_bg(cx))
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(
                        "BX ID is off: sign-in, friends, skins and invites are hidden. Minecraft accounts work as usual.",
                    )
                    .into_any_element(),
            ];
        }
        let sign_in = h_flex()
            .gap(px(12.))
            .px(px(18.))
            .py(px(14.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(W_SEMIBOLD).child("BX ID"))
                    .child(
                        div()
                            .mt(px(2.))
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(
                                "One account for friends, playing together and bxteam.org. No password needed.",
                            ),
                    ),
            )
            .child(
                Button::new("bxid-sign-in")
                    .primary()
                    .label("Sign in with BX ID")
                    .on_click(|_, _, cx| {
                        toast(
                            "Signing in with BX ID happens in the app, with a code you approve on bxteam.org.",
                            cx,
                        )
                    }),
            );
        let skins = row(
            "BX ID skins in the game",
            Some(
                "Riven players see each other's skins, and offline accounts can join a friend's LAN world",
            ),
            toggle("bxid-skins", self.prefs.skins, |p, on| p.skins = on)
                .accessible("BX ID skins in the game"),
            cx,
        );
        let sound = row(
            "Invite sound",
            Some("Friend requests and invites; silent in Do not disturb"),
            h_flex()
                .gap(px(10.))
                .child(
                    Button::new("bxid-sound-test")
                        .outline()
                        .icon(IconName::Play)
                        .tooltip("Play the sound")
                        .on_click(|_, _, cx| toast("The app plays its chime here.", cx)),
                )
                .child(
                    toggle("bxid-sound", self.prefs.alert_sound, |p, on| {
                        p.alert_sound = on
                    })
                    .accessible("Invite sound"),
                ),
            cx,
        );
        vec![
            self.mark("bxid", main, cx),
            card(10., vec![sign_in.into_any_element()], cx).into_any_element(),
            card(
                10.,
                vec![self.mark("skins", skins, cx), self.mark("sound", sound, cx)],
                cx,
            )
            .into_any_element(),
        ]
    }

    fn about(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let c = theme.colors;
        let mono = theme.mono.clone();
        let facts = [
            ("Version", env!("CARGO_PKG_VERSION").to_owned()),
            ("Build", "web demo".to_owned()),
            ("Interface", format!("moonglass {}", moonglass::VERSION)),
            ("License", "GPL-3.0-or-later".to_owned()),
        ];
        let rows = facts
            .into_iter()
            .map(|(label, value)| {
                h_flex()
                    .min_w_0()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(18.))
                    .py(px(11.))
                    .child(div().flex_none().child(label))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(px(12.))
                            .text_color(c.text2)
                            .child(value),
                    )
                    .into_any_element()
            })
            .collect();
        let links = [
            ("website", "Website", "https://bxteam.org/riven"),
            ("docs", "Documentation", "https://bxteam.org/docs/riven"),
            ("discord", "Discord", "https://discord.gg/qNyybSSPm5"),
            ("source", "GitHub", "https://github.com/BX-Team/Riven"),
        ];
        let buttons = h_flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                h_flex()
                    .id("about-download")
                    .h(px(38.))
                    .px(px(14.))
                    .gap(px(8.))
                    .rounded(px(8.))
                    .bg(c.text)
                    .text_color(c.bg)
                    .font_weight(W_SEMIBOLD)
                    .cursor_pointer()
                    .hover(|d| d.opacity(0.9))
                    .on_click(|_, _, cx| cx.open_url(DOWNLOAD_URL))
                    .child(icon(IconName::Download, c.bg).size(px(14.)))
                    .child("Download Riven"),
            )
            .children(links.map(|(id, label, url)| {
                Button::new(id)
                    .outline()
                    .size(ButtonSize::Md)
                    .label(label)
                    .on_click(move |_, _, cx| cx.open_url(url))
            }));
        let footer = v_flex()
            .gap(px(6.))
            .pt(px(14.))
            .border_t_1()
            .border_color(c.border)
            .text_size(px(12.))
            .text_color(c.muted)
            .child(
                div()
                    .id("open-licenses")
                    .text_color(c.accent)
                    .cursor_pointer()
                    .hover(|d| d.underline())
                    .child("Open-source licenses")
                    .on_click(|_, _, cx| {
                        toast("The app lists every component and its license here.", cx)
                    }),
            )
            .child(
                "Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.",
            );
        vec![
            h_flex()
                .gap(px(14.))
                .child(img(assets::LOGO).size(px(52.)).flex_none())
                .child(
                    v_flex()
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child("Riven Launcher"),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_color(c.muted)
                                .child("Minecraft launcher and modpack toolkit"),
                        ),
                )
                .into_any_element(),
            self.mark("updates", self.updates(cx), cx),
            self.mark("info", card(10., rows, cx).overflow_hidden(), cx),
            self.mark("copy", buttons, cx),
            self.mark("licenses", footer, cx),
        ]
    }
}

/// The labels under the memory bar, each at its own spot: 0, quarters, and the total.
fn scale(cx: &App) -> impl IntoElement {
    let c = cx.theme().colors;
    let at = |mb: u32| {
        // A zero-wide box at the value, so the label centers on it.
        div()
            .absolute()
            .top_0()
            .left(relative(mb as f32 / RAM as f32))
            .w(px(0.))
            .flex()
            .justify_center()
            .child(div().flex_none().child(amount(mb)))
    };
    div()
        .relative()
        .h(px(16.))
        .font_family(cx.theme().mono.clone())
        .text_size(px(11.))
        .text_color(c.muted)
        .child(div().absolute().left_0().top_0().child("0"))
        .children((1..=3).map(|i| at(RAM / 4 * i)))
        .child(
            div()
                .absolute()
                .right_0()
                .top_0()
                .child(format!("{} RAM", amount(RAM))),
        )
}
