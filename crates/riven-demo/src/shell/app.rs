use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, img, px,
};
use gpui_base::box_shadow;
use gpui_base::input::{InputEvent, InputState};
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::ToastKind;
use moonglass::{
    Button, ButtonSize, IconName, Modal, UiText as _, W_SEMIBOLD, caption, h_flex, icon, motion,
    nav_row, placeholder, v_flex,
};

use crate::common::assets;
use crate::data::{INSTANCES, Item};
use crate::instance::MODS_TAB;
use crate::instance::Row;
use crate::settings::{Page, Prefs};
use crate::shell::launch_bar::Phase;

pub const SIDEBAR_WIDTH: f32 = 240.;
pub(crate) const MENU_WIDTH: f32 = 200.;

pub const DOWNLOAD_URL: &str = "https://bxteam.org/downloads/riven";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Instance(usize),
    Settings(Page),
    Developer,
}

/// The launcher's main window with nothing behind it: the same layout, made-up instances.
pub struct Demo {
    route: Route,
    /// Where Settings' "Back" returns to.
    pub(crate) last_instance: usize,
    pub(crate) tab: usize,
    pub(crate) search: Entity<InputState>,
    pub(crate) filter: String,
    /// The files of each instance, per content kind; the player can add, switch and delete them.
    pub(crate) content: Vec<[Vec<Row>; 3]>,
    /// Backups made of each instance's worlds.
    pub(crate) backups: Vec<Vec<u32>>,
    /// The instance being launched or running, and how far it got.
    pub(crate) launch: Option<(usize, Phase)>,
    /// The game output of the last launch, and the instance it came from.
    pub(crate) log: Option<(usize, Vec<&'static str>)>,
    pub(crate) modal: Option<Modal>,
    pub(crate) modal_serial: u64,
    pub(crate) prefs: Prefs,
    _search: Subscription,
    _settings: Vec<Subscription>,
}

impl Demo {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let _search = cx.subscribe(&search, |this, input, event, cx| {
            if let InputEvent::Change = event {
                this.filter = input.read(cx).value().to_lowercase();
                cx.notify();
            }
        });
        let prefs = Prefs::new(window, cx);
        let changed = |_: &mut Self, _, event: &InputEvent, cx: &mut Context<Self>| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        };
        let _settings = vec![
            cx.subscribe(&prefs.search, changed),
            cx.subscribe(&prefs.wrapper, changed),
            cx.observe(&prefs.memory, |_, _, cx| cx.notify()),
        ];
        let rows = |items: &[Item]| {
            items
                .iter()
                .map(|item| Row {
                    item: item.clone(),
                    on: true,
                })
                .collect::<Vec<_>>()
        };
        Self {
            route: Route::Instance(0),
            last_instance: 0,
            tab: MODS_TAB,
            search,
            filter: String::new(),
            content: INSTANCES
                .iter()
                .map(|i| [rows(i.mods), rows(i.resource_packs), rows(i.shaders)])
                .collect(),
            backups: INSTANCES
                .iter()
                .map(|i| i.worlds.iter().map(|w| w.backups).collect())
                .collect(),
            launch: None,
            log: None,
            modal: None,
            modal_serial: 0,
            prefs,
            _search,
            _settings,
        }
    }

    pub(crate) fn navigate(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if self.route == route {
            return;
        }
        if let Route::Instance(ix) = route {
            self.last_instance = ix;
        }
        let same_instance =
            matches!((self.route, route), (Route::Instance(a), Route::Instance(b)) if a == b);
        self.route = route;
        if !same_instance {
            self.tab = MODS_TAB;
        }
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        cx.notify();
    }

    fn render_title(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        h_flex()
            .flex_none()
            .h(px(40.))
            .px(px(12.))
            .gap(px(8.))
            .bg(c.panel)
            .border_b_1()
            .border_color(c.border)
            .child(img(assets::LOGO).size(px(18.)).rounded(px(4.)))
            .child(
                div()
                    .font_weight(W_SEMIBOLD)
                    .text_size(px(12.5))
                    .child("Riven Launcher"),
            )
            .child(
                div()
                    .px(px(6.))
                    .rounded(px(4.))
                    .bg(c.sel)
                    .text_size(px(11.))
                    .text_color(c.text2)
                    .child("Demo"),
            )
            .child(div().flex_1())
            .child(
                Button::new("get-riven")
                    .size(ButtonSize::Xs)
                    .icon(IconName::Download)
                    .label("Get Riven")
                    .on_click(|_, _, cx| cx.open_url(DOWNLOAD_URL)),
            )
    }

    fn render_sidebar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let selected = match self.route {
            Route::Instance(ix) => Some(ix),
            _ => None,
        };
        let mut rows: Vec<AnyElement> = INSTANCES
            .iter()
            .enumerate()
            .map(|(ix, instance)| {
                let has_pack = instance.pack.is_some();
                nav_row(("instance", ix), selected == Some(ix), window, cx)
                    .child(
                        div()
                            .size(px(8.))
                            .mx(px(5.))
                            .flex_none()
                            .rounded(px(4.))
                            .map(|d| {
                                if has_pack {
                                    d.bg(c.ok)
                                } else {
                                    d.border_1().border_color(c.muted)
                                }
                            }),
                    )
                    .child(div().truncate().child(instance.name))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(Route::Instance(ix), window, cx)
                    }))
                    .into_any_element()
            })
            .collect();
        rows.push(
            nav_row("new-instance", false, window, cx)
                .text_color(c.muted)
                .child("+ New instance")
                .on_click(|_, _, cx| unavailable("Creating instances", cx))
                .into_any_element(),
        );
        let list = motion::highlighted(
            "sidebar",
            v_flex().gap(px(2.)),
            rows,
            selected,
            |d| d.rounded(px(6.)).bg(c.sel),
            window,
            cx,
        );
        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .bg(c.panel)
            .border_r_1()
            .border_color(c.border)
            .px(px(8.))
            .py(px(12.))
            .gap(px(2.))
            .child(caption("INSTANCES", cx))
            .child(
                div()
                    .id("instances")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(
                nav_row("open-developer", self.route == Route::Developer, window, cx)
                    .child(icon(IconName::Code, c.text2))
                    .child("Developer")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.navigate(Route::Developer, window, cx)
                    })),
            )
            .child(
                nav_row("open-settings", false, window, cx)
                    .child(icon(IconName::Settings, c.text2))
                    .child("Settings")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.navigate(Route::Settings(Page::General), window, cx)
                    })),
            )
    }
}

/// A screen the demo has no data for, with the way to the real thing.
pub(crate) fn get_riven() -> Button {
    Button::new("get-riven-inline")
        .primary()
        .size(ButtonSize::Md)
        .icon(IconName::Download)
        .label("Download Riven")
        .on_click(|_, _, cx| cx.open_url(DOWNLOAD_URL))
}

pub(crate) fn unavailable(what: &str, cx: &mut App) {
    moonglass::toast::show(
        ToastKind::Info,
        format!("{what} works on your own files, so it is only in the app."),
        cx,
    );
}

pub(crate) fn initials(name: &str) -> SharedString {
    name.split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
        .into()
}

impl Render for Demo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        moonglass::theme::tick(window, cx);
        let c = cx.theme().colors;
        let (side, content) = match self.route {
            Route::Instance(ix) => (
                self.render_sidebar(window, cx).into_any_element(),
                self.render_instance(ix, window, cx).into_any_element(),
            ),
            Route::Settings(page) => (
                self.render_settings_nav(page, window, cx)
                    .into_any_element(),
                self.render_settings(page, window, cx).into_any_element(),
            ),
            Route::Developer => (
                self.render_sidebar(window, cx).into_any_element(),
                placeholder(
                    IconName::Code,
                    "Developer mode".into(),
                    "The content table, dependency tree, config editor, releases and git for your own pack."
                        .into(),
                    cx,
                )
                .child(get_riven().mt(px(8.)))
                .into_any_element(),
            ),
        };
        let route_key = SharedString::from(match self.route {
            Route::Instance(ix) => format!("route:instance:{ix}"),
            Route::Settings(_) => "route:settings".into(),
            Route::Developer => "route:developer".into(),
        });
        let body = h_flex()
            .size_full()
            .items_start()
            .child(side)
            .child(motion::enter(
                route_key,
                div().flex_1().min_w_0().h_full().child(content),
                8.,
                window,
                cx,
            ));
        let bar = match self.route {
            Route::Instance(ix) => Some(self.render_bar(ix, cx)),
            _ => None,
        };
        let toast_bottom = if bar.is_some() { 88. } else { 16. };
        let view = cx.entity().downgrade();
        let modal = self.modal.as_ref().map(|m| {
            moonglass::modal(
                m,
                move |_, cx| {
                    let _ = view.update(cx, |this, cx| this.close_modal(cx));
                },
                window,
                cx,
            )
            .into_any_element()
        });
        v_flex()
            .relative()
            .size_full()
            .bg(c.bg)
            .ui_text(cx)
            .child(self.render_title(cx))
            .child(div().flex_1().min_h_0().child(body))
            .children(bar)
            .children(modal)
            .child(moonglass::toast::render(toast_bottom, window, cx))
    }
}

/// The app's popover shadow (`src/gui/dialogs.rs`): faint and short on dark themes.
pub(crate) fn popup_shadow(cx: &App) -> Vec<gpui::BoxShadow> {
    if cx.theme().dark {
        vec![box_shadow(0., 4., 14., 0., gpui::hsla(0., 0., 0., 0.22))]
    } else {
        vec![box_shadow(0., 20., 50., 0., gpui::hsla(0., 0., 0., 0.5))]
    }
}

/// The app's friends button in the launch bar (`src/gui/play.rs`): two made-up friends online,
/// one of them with a world open to join.
pub(crate) fn friends_stack(cx: &App) -> gpui::Stateful<gpui::Div> {
    let c = cx.theme().colors;
    h_flex()
        .id("friends-stack")
        .h(px(40.))
        .px(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(c.border)
        .cursor_pointer()
        .hover(|s| s.bg(c.row))
        .gap(px(6.))
        .child(
            div()
                .relative()
                .child(icon(IconName::Custom(crate::common::assets::USERS), c.text2).size(px(16.)))
                .child(
                    div()
                        .absolute()
                        .top(px(-3.))
                        .right(px(-4.))
                        .size(px(9.))
                        .rounded(px(5.))
                        .border_2()
                        .border_color(c.panel)
                        .bg(c.ok),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(c.ok)
                .child("2"),
        )
        .on_click(|_, _, cx| {
            moonglass::toast::show(
                ToastKind::Info,
                "Friends and playing together need a BX ID, so they are only in the app.",
                cx,
            )
        })
}
