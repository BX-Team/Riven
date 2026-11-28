mod about;
mod accounts;
pub mod general;
pub mod launch;
mod storage;

pub mod licenses;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};
use gpui_base::input::{InputEvent, InputState, TextareaState};
use riven_format::Settings as Prefs;
use rust_i18n::t;

use crate::gui::common::state::AppState;
use crate::gui::shell::app::{SIDEBAR_WIDTH, nav_row};
use crate::gui::widgets::java_picker::JavaPicker;
use crate::gui::widgets::memory_slider::MemorySlider;
use launch::AREAS;
use launch::FIELDS;
use launch::Text;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, IconName, W_SEMIBOLD, caption, h_flex, icon, v_flex};
use storage::Folder;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Java,
    Launch,
    Accounts,
    Folders,
    Advanced,
    About,
}

const PAGES: [Page; 7] = [
    Page::General,
    Page::Java,
    Page::Launch,
    Page::Accounts,
    Page::Folders,
    Page::Advanced,
    Page::About,
];

impl Page {
    fn title(self) -> String {
        match self {
            Page::General => t!("settings.general"),
            Page::Java => t!("settings.java"),
            Page::Launch => t!("settings.launch"),
            Page::Accounts => t!("settings.accounts"),
            Page::Folders => t!("settings.folders"),
            Page::Advanced => t!("settings.advanced"),
            Page::About => t!("settings.about"),
        }
        .into()
    }
}

/// The launcher settings screen: its own page list on the left, cards on the right.
pub struct SettingsView {
    page: Page,
    fields: Vec<(Text, Entity<InputState>)>,
    areas: Vec<(Text, Entity<TextareaState>)>,
    java: Entity<JavaPicker>,
    memory: Entity<MemorySlider>,
    sizes: Option<Vec<(Folder, u64)>>,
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
        for kind in FIELDS {
            let value = kind.read(prefs(cx));
            let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
            subs.push(cx.subscribe(&input, move |_, input, event, cx| {
                if let InputEvent::Blur | InputEvent::PressEnter { .. } = event {
                    let value = input.read(cx).value().trim().to_string();
                    write(cx, |s| kind.write(&value, s));
                }
            }));
            fields.push((kind, input));
        }
        let mut areas = Vec::new();
        for kind in AREAS {
            let area = moonglass::textarea(kind.read(prefs(cx)), (3, 12), window, cx);
            subs.push(cx.subscribe(&area, move |_, area, event, cx| {
                if let InputEvent::Blur = event {
                    let value = area.read(cx).value().trim().to_string();
                    write(cx, |s| kind.write(&value, s));
                }
            }));
            areas.push((kind, area));
        }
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
        let memory = MemorySlider::new(
            prefs(cx).launch.memory,
            |m, cx| write(cx, |s| s.launch.memory = m),
            cx,
        );
        Self {
            page: Page::General,
            fields,
            areas,
            java,
            memory,
            sizes: None,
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
        if self.memory.read(cx).value() != launch.memory {
            self.memory
                .update(cx, |m, cx| m.set(launch.memory, window, cx));
        }
        self.java.update(cx, |j, cx| j.show(launch.java, cx));
    }

    /// Back to the first page, for each visit to the settings.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.open(Page::General, cx);
    }

    fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        if page == Page::Folders {
            self.measure(cx);
        }
        cx.notify();
    }

    fn render_nav(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let back = nav_row("settings-back", false, window, cx)
            .mb(px(10.))
            .text_color(c.muted)
            .child(icon(IconName::ArrowLeft, c.muted))
            .child(t!("settings.back").to_string())
            .on_click(|_, _, cx| {
                AppState::global(cx).update(cx, |s, cx| {
                    let home = s.home();
                    s.navigate(home, cx)
                });
            });
        let pages: Vec<_> = PAGES
            .iter()
            .map(|&page| {
                nav_row(
                    SharedString::from(format!("page-{}", page as u8)),
                    page == self.page,
                    window,
                    cx,
                )
                .child(page.title())
                .on_click(cx.listener(move |this, _, _, cx| this.open(page, cx)))
                .into_any_element()
            })
            .collect();
        let selected = PAGES.iter().position(|p| *p == self.page);
        let pages = moonglass::motion::highlighted(
            "settings-nav",
            v_flex().gap(px(2.)),
            pages,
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
            .child(back)
            .child(caption(t!("sidebar.settings"), cx))
            .child(pages)
            .child(div().flex_1())
            .child(
                div()
                    .px(px(8.))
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

fn group_title(text: SharedString, cx: &App) -> AnyElement {
    div()
        .mb(px(-12.))
        .text_size(px(15.))
        .font_weight(W_SEMIBOLD)
        .text_color(cx.theme().colors.text)
        .child(text)
        .into_any_element()
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cards = match self.page {
            Page::General => self.general(cx),
            Page::Java => self.java(cx),
            Page::Launch => self.launch(cx),
            Page::Accounts => self.accounts(cx),
            Page::Folders => self.folders(cx),
            Page::Advanced => self.advanced(cx),
            Page::About => self.about(window, cx),
        };
        let page_id = self.page as usize;
        let title = moonglass::motion::enter_nth(
            ("settings-title", page_id),
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::BOLD)
                .child(self.page.title()),
            6.,
            0,
            window,
            cx,
        );
        let cards: Vec<_> = cards
            .into_iter()
            .enumerate()
            .map(|(i, card)| {
                moonglass::motion::enter_nth(
                    ("settings-card", page_id * 100 + i),
                    div().child(card),
                    10.,
                    i + 1,
                    window,
                    cx,
                )
            })
            .collect();
        let page = v_flex()
            .max_w(px(820.))
            .px(px(36.))
            .py(px(28.))
            .gap(px(22.))
            .child(title)
            .children(cards);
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
                    .child(page),
            )
    }
}
