use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, DispatchPhase, Entity, ExternalPaths, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, KeyBinding, MouseButton, MouseDownEvent,
    NavigationDirection, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, actions, canvas, div, px, relative,
};
use rust_i18n::t;

use super::launch_bar;
use crate::gui::common::assets;
use crate::gui::common::session;
use crate::gui::common::sharp;
use crate::gui::common::state::{AppState, Route};
use crate::gui::dev::DevView;
use crate::gui::instance::InstanceView;
use crate::gui::instance::create;
use crate::gui::instance::settings;
use crate::gui::play::invites;
use crate::gui::play::panel;
use crate::gui::settings::SettingsView;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    Button, IconName, MenuEntry, UiText as _, W_SEMIBOLD, caption, h_flex, icon, v_flex,
};

pub const SIDEBAR_WIDTH: f32 = 240.;

actions!(riven, [Back, OpenSettings, NewInstance]);

const KEY_CONTEXT: &str = "Riven";

/// Binds the window-wide shortcuts.
pub fn init(cx: &mut App) {
    let mac = cfg!(target_os = "macos");
    cx.bind_keys([
        KeyBinding::new("escape", Back, Some(KEY_CONTEXT)),
        KeyBinding::new(
            if mac { "cmd-," } else { "ctrl-," },
            OpenSettings,
            Some(KEY_CONTEXT),
        ),
        KeyBinding::new(
            if mac { "cmd-n" } else { "ctrl-n" },
            NewInstance,
            Some(KEY_CONTEXT),
        ),
    ]);
}

pub struct RivenApp {
    state: Entity<AppState>,
    instance: Option<Entity<InstanceView>>,
    settings: Entity<SettingsView>,
    /// Created the first time the developer section opens.
    dev: Option<Entity<DevView>>,
    /// The route seen last, so settings open on their first page each time.
    route: Route,
    /// Holds focus when nothing else does, so the window-wide shortcuts reach the app.
    focus: FocusHandle,
    /// The modal that last got focus, so each one takes it once.
    modal_focus: u64,
    _state: Subscription,
}

impl RivenApp {
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = AppState::global(cx);
        let _state = cx.observe_in(&state, window, |this, _, window, cx| {
            this.sync(window, cx);
            cx.notify();
        });
        let settings = cx.new(|cx| SettingsView::new(window, cx));
        panel::FriendsPanel::init(window, cx);
        // The launch bar shows the shared world and the friend's world the player is in.
        cx.observe(&crate::gui::play::PlayState::global(cx), |_, _, cx| {
            cx.notify()
        })
        .detach();
        let mut app = Self {
            state,
            instance: None,
            settings,
            dev: None,
            route: Route::Empty,
            focus: cx.focus_handle(),
            modal_focus: 0,
            _state,
        };
        app.focus.focus(window, cx);
        app.sync(window, cx);
        cx.defer(super::welcome::open_if_new);
        cx.defer(super::updater::check_at_startup);
        AppState::global(cx).update(cx, |s, cx| {
            s.load_skins(cx);
            s.adopt_running(cx);
            s.check_modpacks(cx);
        });
        app
    }

    /// Keeps the instance view in step with the selected instance.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let route = self.state.read(cx).route.clone();
        if route == Route::Settings && self.route != Route::Settings {
            let game = self
                .state
                .update(cx, |s, _| std::mem::take(&mut s.open_launch_settings));
            self.settings.update(cx, |s, cx| {
                s.reset(window, cx);
                if game {
                    s.open_game(cx);
                }
            });
        }
        self.route = route;
        if self.state.read(cx).route == Route::Developer && self.dev.is_none() {
            self.dev = Some(cx.new(|cx| DevView::new(window, cx)));
        }
        let state = self.state.read(cx);
        let Route::Instance(id) = &state.route else {
            return;
        };
        if self.instance.as_ref().is_some_and(|v| &v.read(cx).id == id) {
            return;
        }
        let Some(store) = state.store.clone() else {
            return;
        };
        let id = id.clone();
        let name: SharedString = state
            .instance(&id)
            .map(|i| i.name.clone())
            .unwrap_or_default()
            .into();
        let version = state.packs.get(&id).cloned().map(SharedString::from);
        self.instance = Some(cx.new(|cx| InstanceView::new(id, name, version, store, window, cx)));
    }

    fn navigate(state: &Entity<AppState>, route: Route, cx: &mut App) {
        state.update(cx, |s, cx| s.navigate(route, cx));
    }

    /// Escape or the mouse's back button: closes the topmost popup, else leaves settings.
    /// In the developer section only the mouse button acts, going back to the previous tab;
    /// Escape belongs to the editor there.
    fn back(state: &Entity<AppState>, dev: Option<&Entity<DevView>>, cx: &mut App) {
        let tab_back = state.update(cx, |s, cx| {
            if s.context_menu.is_some() {
                s.close_context_menu(cx);
            } else if s.modal.is_some() {
                s.close_modal(cx);
            } else if s.route == Route::Settings {
                let home = s.home();
                s.navigate(home, cx);
            } else {
                return s.route == Route::Developer;
            }
            false
        });
        if tab_back && let Some(dev) = dev {
            dev.update(cx, |dev, cx| dev.go_back(cx));
        }
    }

    fn open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let route = if s.route == Route::Settings {
                s.home()
            } else {
                Route::Settings
            };
            s.navigate(route, cx);
        });
    }

    /// Only from the library: settings and the developer section hide the sidebar it belongs to.
    fn new_instance(&mut self, _: &NewInstance, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        if state.modal.is_none() && matches!(state.route, Route::Instance(_) | Route::Empty) {
            create::open(window, cx);
        }
    }

    /// Gives a new modal focus unless its view already took it, so Escape closes it.
    fn focus_modal(&mut self, modal: Option<&moonglass::Modal>, window: &mut Window, cx: &mut App) {
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        let Some(m) = modal.filter(|m| m.serial != self.modal_focus) else {
            return;
        };
        self.modal_focus = m.serial;
        let focus = m.focus.clone();
        window.on_next_frame(move |window, cx| {
            if !focus.contains_focused(window, cx) {
                focus.focus(window, cx);
            }
        });
    }

    fn render_sidebar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let state = self.state.read(cx);
        let route = state.route.clone();
        let developer = state.settings.developer_mode;
        let entries: Vec<(String, String, bool, Option<std::path::PathBuf>)> = state
            .instances
            .iter()
            .map(|(id, i)| {
                (
                    id.clone(),
                    i.name.clone(),
                    state.packs.contains_key(id),
                    state.icons.get(id).cloned(),
                )
            })
            .collect();
        let selected = entries
            .iter()
            .position(|(id, ..)| route == Route::Instance(id.clone()));
        let mut rows: Vec<AnyElement> = entries
            .into_iter()
            .map(|(id, name, has_pack, icon)| {
                let target = Route::Instance(id.clone());
                let active = route == target;
                let handle = self.state.clone();
                nav_row(
                    SharedString::from(format!("instance-{id}")),
                    active,
                    window,
                    cx,
                )
                .child(match icon {
                    Some(path) => gpui::img(sharp::image(path, 18.))
                        .size(px(18.))
                        .flex_none()
                        .rounded(px(4.))
                        .into_any_element(),
                    None => div()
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
                        })
                        .into_any_element(),
                })
                .child(div().truncate().child(name.clone()))
                .on_click({
                    let id = id.clone();
                    move |event, window, cx| {
                        Self::navigate(&handle, target.clone(), cx);
                        if event.standard_click() && event.click_count() == 2 {
                            launch_bar::launch(&id, None, window, cx);
                        }
                    }
                })
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    let entries = instance_menu(&id, &name, cx);
                    AppState::global(cx)
                        .update(cx, |s, cx| s.open_context_menu(event.position, entries, cx));
                })
                .into_any_element()
            })
            .collect();
        rows.push(
            nav_row("new-instance", false, window, cx)
                .text_color(c.muted)
                .child(format!("+ {}", t!("sidebar.new_instance")))
                .on_click(|_, window, cx| create::open(window, cx))
                .into_any_element(),
        );
        let list = moonglass::motion::highlighted(
            "sidebar",
            v_flex().gap(px(2.)),
            rows,
            selected,
            |d| d.rounded(px(6.)).bg(c.sel),
            window,
            cx,
        );
        let settings_handle = self.state.clone();
        let dev_handle = self.state.clone();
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
            .child(caption(t!("sidebar.instances"), cx))
            .child(
                div()
                    .id("instances")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list),
            )
            .when(developer, |col| {
                col.child(
                    nav_row("open-developer", false, window, cx)
                        .child(icon(IconName::Code, c.text2))
                        .child(t!("sidebar.developer").to_string())
                        .on_click(move |_, _, cx| {
                            Self::navigate(&dev_handle, Route::Developer, cx)
                        }),
                )
            })
            .child(
                nav_row("open-settings", false, window, cx)
                    .child(icon(IconName::Settings, c.text2))
                    .child(t!("sidebar.settings").to_string())
                    .on_click(move |_, _, cx| {
                        Self::navigate(&settings_handle, Route::Settings, cx)
                    }),
            )
    }

    fn render_content(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.state.read(cx).route.clone() {
            Route::Instance(_) => match &self.instance {
                Some(view) => view.clone().cached(full()).into_any_element(),
                None => div().into_any_element(),
            },
            Route::Settings => self.settings.clone().cached(full()).into_any_element(),
            Route::Developer => match &self.dev {
                Some(view) => view.clone().cached(full()).into_any_element(),
                None => div().into_any_element(),
            },
            Route::Empty => placeholder(
                IconName::Package,
                t!("library.empty_title").into(),
                t!("library.empty_hint").into(),
                cx,
            )
            .child(
                Button::new("empty-new")
                    .primary()
                    .size(moonglass::ButtonSize::Md)
                    .icon(IconName::Plus)
                    .label(t!("sidebar.new_instance"))
                    .mt(px(8.))
                    .on_click(|_, window, cx| create::open(window, cx)),
            )
            .into_any_element(),
        }
    }
}

/// The right-click menu of a sidebar instance.
fn instance_menu(id: &str, name: &str, cx: &App) -> Vec<MenuEntry> {
    let state = AppState::global(cx).read(cx);
    let busy = state.sessions.get(id).is_some_and(session::Session::busy);
    let dir = state.store.as_ref().map(|s| s.dir(id));
    let (play, settings, delete) = (id.to_owned(), id.to_owned(), id.to_owned());
    let name = name.to_owned();
    let mut entries = vec![
        MenuEntry::action(t!("launch.play"), move |window, cx| {
            launch_bar::launch(&play, None, window, cx)
        })
        .icon(IconName::Play)
        .disabled(busy),
        MenuEntry::action(t!("instance.tabs.settings"), move |window, cx| {
            settings::open(settings.clone(), false, window, cx)
        })
        .icon(IconName::Settings),
    ];
    if let Some(dir) = dir {
        entries.push(
            MenuEntry::action(t!("instance.open_folder"), move |_, cx| {
                cx.open_with_system(&dir)
            })
            .icon(IconName::Folder),
        );
    }
    entries.push(MenuEntry::Separator);
    entries.push(
        MenuEntry::action(t!("instance.delete"), move |_, cx| {
            settings::confirm_delete(delete.clone(), name.clone(), cx)
        })
        .icon(IconName::Trash)
        .danger()
        .disabled(busy),
    );
    entries
}

/// A tinted frame over the window while a file is dragged over it; dropping a pack installs it.
fn drop_zone(cx: &App) -> impl IntoElement {
    let c = cx.theme().colors;
    div()
        .id("drop-zone")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .border_2()
        .border_color(c.accent)
        .bg(c.accent.opacity(0.08))
        .opacity(0.)
        .drag_over::<ExternalPaths>(|style, _, _, _| style.opacity(1.))
        .on_drop(|paths: &ExternalPaths, window, cx| {
            let Some(path) = paths.paths().first() else {
                return;
            };
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if matches!(ext.as_str(), "riven" | "mrpack" | "zip") {
                create::open_file(path, window, cx);
            } else {
                moonglass::toast::show(
                    moonglass::toast::ToastKind::Error,
                    t!("new_instance.bad_file").to_string(),
                    cx,
                );
            }
        })
        .child(
            div()
                .px(px(18.))
                .py(px(12.))
                .rounded(px(10.))
                .bg(c.panel)
                .border_1()
                .border_color(c.border)
                .font_weight(FontWeight::SEMIBOLD)
                .child(t!("new_instance.drop").to_string()),
        )
}

/// The mouse's back button, heard over the whole window, the modal backdrop included.
fn back_button(state: Entity<AppState>, dev: Option<Entity<DevView>>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble
                    && e.button == MouseButton::Navigate(NavigationDirection::Back)
                {
                    RivenApp::back(&state, dev.as_ref(), cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Screens are drawn again only when they change, not with every frame of a dialog over them.
fn full() -> gpui::StyleRefinement {
    gpui::StyleRefinement::default().size_full()
}

/// A 30 px list row of the left column; the selected one sits on a [`moonglass::motion::highlighted`] list.
pub fn nav_row(
    id: impl Into<gpui::ElementId>,
    active: bool,
    window: &mut Window,
    cx: &mut App,
) -> gpui_base::Button {
    let c = cx.theme().colors;
    let id: gpui::ElementId = id.into();
    let key = format!("nav:{id}");
    let hover = moonglass::motion::hover(SharedString::from(format!("{key}:hover")), window, cx);
    let bg = moonglass::motion::animate(
        SharedString::from(format!("{key}:bg")),
        if hover.on && !active {
            c.row
        } else {
            c.row.opacity(0.)
        },
        window,
        cx,
    );
    hover
        .track(gpui_base::Button::new(id))
        .selected(active)
        .justify_start()
        .h(px(30.))
        .line_height(relative(1.4))
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(6.))
        .cursor_pointer()
        .bg(bg)
        .map(|b| {
            if active {
                b.text_color(c.text).font_weight(FontWeight::SEMIBOLD)
            } else {
                b.text_color(c.text2)
            }
        })
}

/// A centered empty state with an icon, a title and a hint.
pub fn placeholder(name: IconName, title: SharedString, hint: SharedString, cx: &App) -> gpui::Div {
    let c = cx.theme().colors;
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .p(px(24.))
        .child(
            div()
                .size(px(44.))
                .mb(px(6.))
                .rounded(px(9.))
                .bg(c.sel)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, c.muted).size(px(20.))),
        )
        .child(
            div()
                .font_weight(W_SEMIBOLD)
                .text_size(px(15.))
                .child(title),
        )
        .child(
            div()
                .max_w(px(360.))
                .text_center()
                .text_color(c.muted)
                .line_height(relative(1.5))
                .child(hint),
        )
}

impl Render for RivenApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        moonglass::theme::tick(window, cx);
        let c = cx.theme().colors;
        let st = self.state.read(cx);
        let route = st.route.clone();
        let modal = st.modal.clone();
        let context = st.context_menu.clone();
        self.focus_modal(modal.as_ref(), window, cx);
        let bar = match &route {
            Route::Instance(id) => {
                let centered = self
                    .instance
                    .as_ref()
                    .is_some_and(|v| v.read(cx).centered_progress(cx));
                Some(launch_bar::render(&self.state, id, centered, window, cx))
            }
            _ => None,
        };
        let mut title_bar = moonglass::TitleBar::new("Riven Launcher").logo(assets::LOGO);
        if let Some(update) = super::updater::title_button(cx) {
            title_bar = title_bar.actions(update);
        }
        let route_key = SharedString::from(format!("route:{route:?}"));
        let body = if matches!(route, Route::Settings | Route::Developer) {
            moonglass::motion::enter(
                route_key,
                div().size_full().child(self.render_content(cx)),
                8.,
                window,
                cx,
            )
        } else {
            h_flex()
                .size_full()
                .items_start()
                .child(self.render_sidebar(window, cx))
                .child(moonglass::motion::enter(
                    route_key,
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(self.render_content(cx)),
                    8.,
                    window,
                    cx,
                ))
                .into_any_element()
        };
        if self.state.read(cx).error.is_some() {
            let state = self.state.clone();
            cx.defer(move |cx| {
                state.update(cx, |s, cx| {
                    if let Some(e) = s.error.take() {
                        moonglass::toast::show(moonglass::toast::ToastKind::Error, e, cx);
                    }
                })
            });
        }
        let toast_bottom = if bar.is_some() { 88. } else { 16. };
        let (invites, invites_room) = invites::invite_cards(window, cx);
        let toasts = moonglass::toast::render(toast_bottom + invites_room, window, cx);
        let state = self.state.clone();
        let back = self.state.clone();
        let edges = moonglass::chrome::resize_edges(window);
        v_flex()
            .relative()
            .size_full()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action({
                let state = self.state.clone();
                move |_: &Back, _, cx| Self::back(&state, None, cx)
            })
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::new_instance))
            .bg(c.bg)
            .ui_text(cx)
            .child(title_bar)
            .child(div().flex_1().min_h_0().child(body))
            .children(bar)
            .children(edges)
            .when_some(modal, |root, m| {
                // The dialog is deferred above this layer; without it hover and scroll reach the screen.
                root.child(div().absolute().inset_0().occlude())
                    .child(moonglass::modal(
                        &m,
                        move |_, cx| state.update(cx, |s, cx| s.close_modal(cx)),
                        window,
                        cx,
                    ))
            })
            // Dialogs are deferred at priority 10; toasts go over them, context menus (30) over both.
            .child(gpui::deferred(toasts).with_priority(20))
            .when_some(invites, |root, invites| {
                root.child(
                    div()
                        .absolute()
                        .right(px(16.))
                        .bottom(px(toast_bottom))
                        .occlude()
                        .child(invites),
                )
            })
            .child(drop_zone(cx))
            .child(back_button(back, self.dev.clone()))
            .when_some(context, |root, menu| {
                let state = self.state.clone();
                root.child(moonglass::context_menu(
                    &menu,
                    move |_, cx| state.update(cx, |s, cx| s.close_context_menu(cx)),
                    window,
                    cx,
                ))
            })
    }
}
