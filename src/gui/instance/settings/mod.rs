mod general;
mod overrides;
mod pack;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px, relative,
};
use gpui_base::input::{InputEvent, InputState, TextareaState};
use riven_format::{GameWindow, Instance};
use riven_launch::instances::Instances;
use riven_sync::remote;
use rust_i18n::t;

use crate::gui::common::session;
use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog;
use crate::gui::widgets::java_picker::JavaPicker;
use crate::gui::widgets::memory_slider::MemorySlider;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Button, IconName, W_SEMIBOLD, h_flex, icon, motion, v_flex};
use pack::PackPanel;
use pack::Remote;

const WIDTH: f32 = 940.;
const NAV_WIDTH: f32 = 210.;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Pack,
    /// Java, memory and JVM arguments.
    Java,
    /// The game window and launch commands.
    Launch,
}

impl Page {
    /// The override groups a page shows, in order.
    fn groups(self) -> &'static [Group] {
        match self {
            Page::Java => &[Group::Java, Group::Memory, Group::JvmArgs],
            Page::Launch => &[Group::Window, Group::Commands],
            Page::General | Page::Pack => &[],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Memory,
    Java,
    JvmArgs,
    Window,
    Commands,
}

enum Input {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

impl Input {
    fn value(&self, cx: &App) -> String {
        match self {
            Input::Line(s) => s.read(cx).value().trim().to_string(),
            Input::Area(s) => s.read(cx).value().trim().to_string(),
        }
    }
}

/// One text field of an override group.
struct Field {
    group: Group,
    label: SharedString,
    input: Input,
}

/// The settings window of an instance: what it is, its pack, and its launch overrides.
pub struct InstanceSettings {
    id: String,
    page: Page,
    pack: Option<PackPanel>,
    store: Instances,
    instance: Instance,
    /// Instances installed from a pack take their versions from it.
    from_pack: bool,
    name: Entity<InputState>,
    search: Entity<InputState>,
    releases: Vec<SharedString>,
    /// Builds of the instance's loader for its Minecraft, newest first.
    builds: Vec<SharedString>,
    changing_version: bool,
    version_error: Option<SharedString>,
    icon_error: Option<SharedString>,
    java: Entity<JavaPicker>,
    memory: Entity<MemorySlider>,
    fields: Vec<Field>,
    /// A field was typed into since the last save; closing the dialog never blurs it.
    edited: bool,
    _subs: Vec<Subscription>,
}

impl InstanceSettings {
    pub fn new(id: String, store: Instances, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let instance = store.load(&id).unwrap_or_else(|e| {
            tracing::error!("{e}");
            Instance {
                name: id.clone(),
                minecraft: String::new(),
                loader: None,
                overrides: Default::default(),
                own_mods: false,
                modrinth: None,
                github: None,
                last_played: None,
                play_seconds: 0,
            }
        });
        let from_pack = AppState::global(cx).read(cx).packs.contains_key(&id);
        let global = AppState::global(cx).read(cx).settings.launch.clone();
        let effective = instance.overrides.resolve(&global);
        let mut subs = Vec::new();

        let name = cx.new(|cx| InputState::new(window, cx).default_value(instance.name.clone()));
        subs.push(cx.subscribe(&name, |this, input, event, cx| {
            if let InputEvent::Blur | InputEvent::PressEnter { .. } = event {
                let name = input.read(cx).value().trim().to_string();
                if !name.is_empty() && name != this.instance.name {
                    this.instance.name = name;
                    this.save(cx);
                }
            }
        }));
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("new_instance.find_version").to_string())
        });
        subs.push(cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        }));

        let view = cx.entity().downgrade();
        let memory = {
            let view = cx.entity().downgrade();
            MemorySlider::new(
                effective.memory,
                move |m, cx| {
                    let _ = view.update(cx, |this, cx| {
                        if this.instance.overrides.memory.is_some() {
                            this.instance.overrides.memory = Some(m);
                            this.save(cx);
                        }
                    });
                },
                cx,
            )
        };
        let java = JavaPicker::new(
            SharedString::from(format!("java-{id}")),
            effective.java.clone(),
            riven_launch::java::required_major(&instance.minecraft),
            move |choice, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.instance.overrides.java = Some(choice);
                    this.save(cx);
                });
            },
            cx,
        );

        let commands = &effective.commands;
        let line = |value: String, window: &mut Window, cx: &mut Context<Self>| {
            Input::Line(cx.new(|cx| InputState::new(window, cx).default_value(value)))
        };
        let specs: Vec<(Group, String, Input)> = vec![
            (
                Group::JvmArgs,
                t!("settings.jvm_args").into(),
                Input::Area(moonglass::textarea(
                    effective.jvm_args.join(" "),
                    (3, 12),
                    window,
                    cx,
                )),
            ),
            (
                Group::Window,
                t!("settings.window_width").into(),
                line(effective.window.width.to_string(), window, cx),
            ),
            (
                Group::Window,
                t!("settings.window_height").into(),
                line(effective.window.height.to_string(), window, cx),
            ),
            (
                Group::Commands,
                t!("instance_settings.pre_launch").into(),
                Input::Area(moonglass::textarea(
                    commands.pre_launch.clone().unwrap_or_default(),
                    (3, 12),
                    window,
                    cx,
                )),
            ),
            (
                Group::Commands,
                t!("instance_settings.post_exit").into(),
                Input::Area(moonglass::textarea(
                    commands.post_exit.clone().unwrap_or_default(),
                    (3, 12),
                    window,
                    cx,
                )),
            ),
            (
                Group::Commands,
                t!("settings.wrapper").into(),
                line(commands.wrapper.clone().unwrap_or_default(), window, cx),
            ),
            (
                Group::Commands,
                t!("settings.env").into(),
                Input::Area(moonglass::textarea(
                    crate::gui::settings::launch::env_text(&commands.env),
                    (3, 12),
                    window,
                    cx,
                )),
            ),
        ];
        let mut fields = Vec::new();
        for (group, label, input) in specs {
            let sub = match &input {
                Input::Line(s) => cx.subscribe(s, |this, _, event, cx| match event {
                    InputEvent::Change => this.edited = true,
                    InputEvent::Blur | InputEvent::PressEnter { .. } => this.store_fields(cx),
                    _ => {}
                }),
                Input::Area(s) => cx.subscribe(s, |this, _, event, cx| match event {
                    InputEvent::Change => this.edited = true,
                    InputEvent::Blur => this.store_fields(cx),
                    _ => {}
                }),
            };
            subs.push(sub);
            fields.push(Field {
                group,
                label: label.into(),
                input,
            });
        }
        let pack = riven_sync::install::load_state(&store.game_dir(&id))
            .ok()
            .flatten()
            .map(|state| PackPanel {
                channel: remote::channel_of(&state.source)
                    .unwrap_or_default()
                    .to_owned(),
                groups: state.groups.clone(),
                state,
                upstream: riven_launch::modpack::follows(&instance).then(|| instance.clone()),
                remote: Remote::Unchecked,
            });
        subs.push(cx.on_release(|this, cx| {
            if this.edited {
                this.read_fields(cx);
                this.write(cx);
            }
        }));
        let mut view = Self {
            id,
            page: Page::General,
            pack,
            store,
            instance,
            from_pack,
            name,
            search,
            releases: Vec::new(),
            builds: Vec::new(),
            changing_version: false,
            version_error: None,
            icon_error: None,
            java,
            memory,
            fields,
            edited: false,
            _subs: subs,
        };
        if !from_pack {
            view.load_releases(cx);
            view.load_builds(cx);
        }
        view
    }

    /// Reads the fields of every overridden group into the instance and saves it.
    fn store_fields(&mut self, cx: &mut Context<Self>) {
        self.read_fields(cx);
        self.save(cx);
    }

    fn read_fields(&mut self, cx: &App) {
        let number = |s: &str, fallback: u32| s.parse().unwrap_or(fallback);
        let args = self.texts(Group::JvmArgs, cx);
        let window = self.texts(Group::Window, cx);
        let commands = self.texts(Group::Commands, cx);
        let o = &mut self.instance.overrides;
        if o.jvm_args.is_some() {
            o.jvm_args = Some(args[0].split_whitespace().map(str::to_owned).collect());
        }
        if let Some(current) = o.window {
            o.window = Some(GameWindow {
                width: number(&window[0], current.width),
                height: number(&window[1], current.height),
                fullscreen: current.fullscreen,
            });
        }
        if let Some(current) = &mut o.commands {
            let opt = |s: &String| (!s.is_empty()).then(|| s.clone());
            current.pre_launch = opt(&commands[0]);
            current.post_exit = opt(&commands[1]);
            current.wrapper = opt(&commands[2]);
            current.env = crate::gui::settings::launch::parse_env(&commands[3]);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.write(cx);
        cx.notify();
    }

    /// Writes the edited fields over the instance on disk, keeping what launches changed.
    fn write(&mut self, cx: &mut App) {
        self.edited = false;
        let mut fresh = self
            .store
            .load(&self.id)
            .unwrap_or_else(|_| self.instance.clone());
        fresh.name = self.instance.name.clone();
        fresh.overrides = self.instance.overrides.clone();
        if !self.from_pack {
            fresh.minecraft = self.instance.minecraft.clone();
            fresh.loader = self.instance.loader.clone();
        }
        self.instance = fresh;
        let (id, instance) = (self.id.clone(), self.instance.clone());
        AppState::global(cx).update(cx, |s, cx| s.save_instance(&id, &instance, cx));
    }

    fn pages(&self) -> Vec<(Page, SharedString)> {
        let mut pages = vec![(Page::General, t!("instance_settings.general").into())];
        if self.pack.is_some() {
            pages.push((Page::Pack, t!("instance_settings.pack").into()));
        }
        pages.extend([
            (Page::Java, t!("instance_settings.java").into()),
            (Page::Launch, t!("instance_settings.launch").into()),
        ]);
        pages
    }

    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        if page == Page::Pack
            && self
                .pack
                .as_ref()
                .is_some_and(|p| matches!(p.remote, Remote::Unchecked))
        {
            self.check_pack(cx);
        }
        cx.notify();
    }

    fn render_nav(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let rows = self
            .pages()
            .into_iter()
            .enumerate()
            .map(|(i, (page, label))| {
                let on = self.page == page;
                let overridden = page.groups().iter().any(|g| self.is_overridden(*g));
                h_flex()
                    .id(("settings-page", i))
                    .h(px(32.))
                    .px(px(10.))
                    .gap(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .map(|r| {
                        if on {
                            r.bg(c.sel).font_weight(W_SEMIBOLD).text_color(c.text)
                        } else {
                            r.text_color(c.text2).hover(|s| s.bg(c.row))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.show(page, cx)))
                    .child(div().flex_1().truncate().child(label))
                    .when(overridden, |r| {
                        r.child(div().size(px(6.)).rounded_full().bg(c.accent))
                    })
            });
        v_flex()
            .w(px(NAV_WIDTH))
            .flex_none()
            .h_full()
            .p(px(10.))
            .gap(px(2.))
            .rounded_l(px(12.))
            .bg(c.bg)
            .border_r_1()
            .border_color(c.border)
            .child(
                div()
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(15.))
                    .truncate()
                    .child(self.instance.name.clone()),
            )
            .children(rows)
            .child(div().flex_1())
            .child(self.render_delete(cx))
            .into_any_element()
    }

    /// Deleting sits apart at the bottom of the side bar, away from everyday settings.
    fn render_delete(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let danger = moonglass::theme::danger();
        let busy = AppState::global(cx)
            .read(cx)
            .sessions
            .get(&self.id)
            .is_some_and(session::Session::busy);
        let (id, name) = (self.id.clone(), self.instance.name.clone());
        h_flex()
            .id("instance-delete")
            .h(px(32.))
            .px(px(10.))
            .gap(px(8.))
            .rounded(px(6.))
            .text_color(if busy { c.muted } else { danger })
            .child(icon(IconName::Trash, if busy { c.muted } else { danger }).size(px(14.)))
            .child(t!("instance.delete").to_string())
            .map(|row| {
                if busy {
                    row.tooltip(moonglass::tooltip(t!("instance.delete_running").into()))
                } else {
                    row.cursor_pointer()
                        .hover(move |s| s.bg(danger.opacity(0.12)))
                        .on_click(move |_, _, cx| confirm_delete(id.clone(), name.clone(), cx))
                }
            })
            .into_any_element()
    }
}

pub fn confirm_delete(id: String, name: String, cx: &mut App) {
    dialog::confirm(
        t!("confirm.delete_instance_title", name = name),
        t!("confirm.delete_instance_body"),
        t!("instance.delete"),
        move |_, cx| {
            let id = id.clone();
            AppState::global(cx).update(cx, |s, cx| s.delete_instance(&id, cx));
        },
        cx,
    );
}

impl Render for InstanceSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let height = (f32::from(window.viewport_size().height) - 120.).clamp(320., 640.);
        let global = AppState::global(cx).read(cx).settings.launch.clone();
        let (title, hint): (SharedString, Option<SharedString>) = match self.page {
            Page::General => (t!("instance_settings.general").into(), None),
            Page::Pack => (
                t!("instance_settings.pack").into(),
                Some(t!("instance_settings.pack_hint").into()),
            ),
            Page::Java | Page::Launch => (
                self.pages()
                    .into_iter()
                    .find(|(p, _)| *p == self.page)
                    .map(|(_, l)| l)
                    .unwrap_or_default(),
                Some(t!("instance_settings.launch_hint").into()),
            ),
        };
        let body = match self.page {
            Page::General => self.render_general(cx),
            Page::Pack => self.render_pack(cx),
            page => {
                let cards: Vec<AnyElement> = page
                    .groups()
                    .iter()
                    .map(|&group| {
                        self.render_group(group, Self::group_title(group), &global, cx)
                            .into_any_element()
                    })
                    .collect();
                v_flex().gap(px(12.)).children(cards).into_any_element()
            }
        };
        let page_key = match self.page {
            Page::General => 0usize,
            Page::Pack => 1,
            Page::Java => 2usize,
            Page::Launch => 3,
        };
        h_flex()
            .h(px(height))
            .items_start()
            .rounded(px(12.))
            .overflow_hidden()
            .child(self.render_nav(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        h_flex()
                            .flex_none()
                            .gap(px(12.))
                            .px(px(22.))
                            .pt(px(18.))
                            .pb(px(12.))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .text_size(px(17.))
                                            .child(title),
                                    )
                                    .when_some(hint, |col, hint| {
                                        col.child(
                                            div()
                                                .text_color(c.muted)
                                                .line_height(relative(1.5))
                                                .child(hint),
                                        )
                                    }),
                            )
                            .child(
                                Button::new("settings-close")
                                    .ghost()
                                    .icon(IconName::Close)
                                    .tooltip(t!("common.close"))
                                    .on_click(|_, _, cx| {
                                        AppState::global(cx).update(cx, |s, cx| s.close_modal(cx))
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("instance-settings-page")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(motion::enter(
                                ("settings-page-in", page_key),
                                v_flex().px(px(22.)).pb(px(22.)).child(body),
                                6.,
                                window,
                                cx,
                            )),
                    ),
            )
    }
}

/// Opens the settings window of an instance, optionally on its Pack page.
pub fn open(id: String, pack: bool, window: &mut Window, cx: &mut App) {
    let Some(store) = AppState::global(cx).read(cx).store.clone() else {
        return;
    };
    let view = cx.new(|cx| {
        let mut view = InstanceSettings::new(id, store, window, cx);
        if pack && view.pack.is_some() {
            view.show(Page::Pack, cx);
        }
        view
    });
    dialog::open(view.into(), WIDTH, cx);
}
