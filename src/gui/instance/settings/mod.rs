mod export;
mod files;
mod overrides;
mod overview;
mod pack;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, relative,
};
use gpui_base::input::{InputEvent, InputState, TextareaState};
use gpui_base::slider::{SliderEvent, SliderState};
use riven_format::{GameWindow, Instance, LaunchSettings};
use riven_launch::instances::Instances;
use riven_sync::remote;
use rust_i18n::t;

use crate::gui::common::labels;
use crate::gui::common::session;
use crate::gui::common::state::AppState;
use crate::gui::settings::launch::{self as launch_settings, EnvRow};
use crate::gui::widgets::dialog;
use crate::gui::widgets::java_picker::JavaPicker;
use crate::gui::widgets::memory_slider;
use crate::gui::widgets::tiles;
use export::ExportPanel;
use files::FilesPanel;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Button, IconName, W_SEMIBOLD, h_flex, icon, motion, v_flex};
use pack::{PackPanel, Remote};

const WIDTH: f32 = 980.;
const HEIGHT: f32 = 700.;
const NAV_WIDTH: f32 = 236.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Pack,
    /// Java, memory and JVM arguments.
    Java,
    /// The game window and launch commands.
    Launch,
    Files,
    Export,
}

impl Page {
    /// The override groups a page shows, in order.
    fn groups(self) -> &'static [Group] {
        match self {
            Page::Java => &[Group::Java, Group::Memory, Group::JvmArgs],
            Page::Launch => &[Group::Window, Group::Commands],
            _ => &[],
        }
    }

    fn title(self) -> String {
        match self {
            Page::Overview => t!("instance_settings.overview"),
            Page::Pack => t!("instance_settings.pack"),
            Page::Java => t!("instance_settings.java_memory"),
            Page::Launch => t!("instance_settings.launch"),
            Page::Files => t!("instance_settings.files"),
            Page::Export => t!("instance_settings.export"),
        }
        .into()
    }

    fn heading(self) -> String {
        match self {
            Page::Export => t!("instance_settings.export_title").into(),
            page => page.title(),
        }
    }

    fn subtitle(self) -> String {
        match self {
            Page::Overview => t!("instance_settings.overview_hint"),
            Page::Pack => t!("instance_settings.pack_hint"),
            Page::Java => t!("instance_settings.java_hint"),
            Page::Launch => t!("instance_settings.launch_hint"),
            Page::Files => t!("instance_settings.files_hint"),
            Page::Export => t!("instance_settings.export_hint"),
        }
        .into()
    }

    fn icon(self) -> IconName {
        match self {
            Page::Overview => IconName::LayoutGrid,
            Page::Pack => IconName::Package,
            Page::Java => IconName::Gauge,
            Page::Launch => IconName::Play,
            Page::Files => IconName::Folder,
            Page::Export => IconName::Upload,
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

/// The settings window of an instance: what it is, its pack, its launch overrides, files and export.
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
    java_scroll: ScrollHandle,
    /// The overridden most memory in MB, on a bar dragged like a slider.
    memory: Entity<SliderState>,
    /// The bar's value while it is dragged, saved on release.
    memory_max: u32,
    jvm_args: Entity<TextareaState>,
    width: Entity<InputState>,
    height: Entity<InputState>,
    pre_launch: Entity<InputState>,
    wrapper: Entity<InputState>,
    post_exit: Entity<InputState>,
    env: Vec<EnvRow>,
    files: FilesPanel,
    export: ExportPanel,
    /// A field was typed into since the last save; closing the dialog never blurs it.
    edited: bool,
    _subs: Vec<Subscription>,
}

/// The launcher's own launch settings, which an instance inherits until it overrides them.
fn launcher(cx: &App) -> LaunchSettings {
    AppState::global(cx).read(cx).settings.launch.clone()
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
        let effective = instance.overrides.resolve(&launcher(cx));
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
        let java = JavaPicker::new(
            SharedString::from(format!("java-{id}")),
            effective.java.clone(),
            riven_launch::java::required_major(&instance.minecraft),
            move |choice, cx| {
                let _ = view.update(cx, |this, cx| {
                    if this.instance.overrides.java.is_some() {
                        this.instance.overrides.java = Some(choice);
                        this.save(cx);
                    }
                });
            },
            cx,
        );
        java.update(cx, |j, _| j.set_compact());

        let memory_max = effective.memory.max;
        let memory = cx.new(|_| memory_slider::state(memory_max));
        subs.push(cx.subscribe(&memory, |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
            let max = (v.end().round() as u32).max(memory_slider::FLOOR);
            this.memory_max = max;
            if let SliderEvent::Release(_) = event
                && let Some(memory) = &mut this.instance.overrides.memory
            {
                memory.max = max;
                this.save(cx);
            }
            cx.notify();
        }));

        let commands = &effective.commands;
        let jvm_args = moonglass::textarea(effective.jvm_args.join(" "), (2, 8), window, cx);
        subs.push(cx.subscribe(&jvm_args, |this, _, event, cx| match event {
            InputEvent::Change => this.edited = true,
            InputEvent::Blur => this.store_fields(cx),
            _ => {}
        }));
        let mut line = |value: String, hint: Option<String>, cx: &mut Context<Self>| {
            let input = cx.new(|cx| {
                let state = InputState::new(window, cx).default_value(value);
                match hint {
                    Some(hint) => state.placeholder(hint),
                    None => state,
                }
            });
            subs.push(cx.subscribe(&input, |this, _, event, cx| match event {
                InputEvent::Change => {
                    this.edited = true;
                    cx.notify();
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => this.store_fields(cx),
                _ => {}
            }));
            input
        };
        let width = line(effective.window.width.to_string(), None, cx);
        let height = line(effective.window.height.to_string(), None, cx);
        let opt = |v: &Option<String>| v.clone().unwrap_or_default();
        let pre_launch = line(
            opt(&commands.pre_launch),
            Some("./sync-config.sh".into()),
            cx,
        );
        let wrapper = line(
            opt(&commands.wrapper),
            Some("mangohud gamemoderun".into()),
            cx,
        );
        let post_exit = line(opt(&commands.post_exit), Some("./backup.sh".into()), cx);
        let env = commands
            .env
            .iter()
            .map(|(k, v)| EnvRow::new(k, v, Self::store_fields, window, cx))
            .collect();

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
        subs.push(cx.observe(&AppState::global(cx), |_, _, cx| cx.notify()));
        let export = ExportPanel::new(
            instance.name.clone(),
            pack.as_ref()
                .map_or_else(|| "1.0.0".to_owned(), |p| p.state.version.clone()),
            window,
            cx,
        );
        let mut view = Self {
            id,
            page: Page::Overview,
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
            java_scroll: ScrollHandle::new(),
            memory,
            memory_max,
            jvm_args,
            width,
            height,
            pre_launch,
            wrapper,
            post_exit,
            env,
            files: FilesPanel::default(),
            export,
            edited: false,
            _subs: subs,
        };
        if !from_pack {
            view.load_releases(cx);
            view.load_builds(cx);
        }
        view.measure(cx);
        view
    }

    /// Reads the fields of every overridden group into the instance and saves it.
    fn store_fields(&mut self, cx: &mut Context<Self>) {
        self.read_fields(cx);
        self.save(cx);
    }

    fn read_fields(&mut self, cx: &App) {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        let number =
            |input: &Entity<InputState>, fallback: u32| text(input).parse().unwrap_or(fallback);
        let opt = |input: &Entity<InputState>| Some(text(input)).filter(|s| !s.is_empty());
        let args = self.jvm_args.read(cx).value().trim().to_string();
        let env = launch_settings::env_of(&self.env, cx);
        let o = &mut self.instance.overrides;
        if o.jvm_args.is_some() {
            o.jvm_args = Some(args.split_whitespace().map(str::to_owned).collect());
        }
        if let Some(current) = o.window {
            o.window = Some(GameWindow {
                width: number(&self.width, current.width),
                height: number(&self.height, current.height),
                fullscreen: current.fullscreen,
            });
        }
        if let Some(current) = &mut o.commands {
            current.pre_launch = opt(&self.pre_launch);
            current.post_exit = opt(&self.post_exit);
            current.wrapper = opt(&self.wrapper);
            current.env = env;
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

    fn pages(&self) -> Vec<Page> {
        let mut pages = vec![Page::Overview];
        if self.pack.is_some() {
            pages.push(Page::Pack);
        }
        pages.extend([Page::Java, Page::Launch, Page::Files, Page::Export]);
        pages
    }

    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        match page {
            Page::Pack
                if self
                    .pack
                    .as_ref()
                    .is_some_and(|p| matches!(p.remote, Remote::Unchecked)) =>
            {
                self.check_pack(cx)
            }
            Page::Files => self.measure(cx),
            Page::Export => self.scan_export(cx),
            _ => {}
        }
        cx.notify();
    }

    fn busy(&self, cx: &App) -> bool {
        AppState::global(cx)
            .read(cx)
            .sessions
            .get(&self.id)
            .is_some_and(session::Session::busy)
    }

    /// What a page's row says on its right: the pack's version, own settings, the size on disk.
    fn nav_hint(&self, page: Page, cx: &App) -> Option<(String, bool)> {
        match page {
            Page::Pack => {
                let pack = self.pack.as_ref()?;
                let update = AppState::global(cx)
                    .read(cx)
                    .pack_updates
                    .contains_key(&self.id)
                    || pack.newer(cx, &self.id).is_some();
                Some(if update {
                    (t!("instance_settings.nav_update").into(), true)
                } else {
                    (pack.state.version.clone(), false)
                })
            }
            Page::Java | Page::Launch => {
                let n = page
                    .groups()
                    .iter()
                    .filter(|g| self.is_overridden(**g))
                    .count();
                (n > 0).then(|| (t!("instance_settings.nav_own", n = n).into(), true))
            }
            Page::Files => self.files.total.map(|n| (labels::human_size(n), false)),
            _ => None,
        }
    }

    fn render_nav(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let icon_path = AppState::global(cx).read(cx).icons.get(&self.id).cloned();
        let rows: Vec<AnyElement> = self
            .pages()
            .into_iter()
            .map(|page| {
                let on = self.page == page;
                let hint = self.nav_hint(page, cx);
                crate::gui::shell::app::nav_row(
                    SharedString::from(format!("instance-page-{}", page as u8)),
                    on,
                    window,
                    cx,
                )
                .h(px(32.))
                .gap(px(10.))
                .text_color(if on { c.text } else { c.text2 })
                .when(on, |r| r.font_weight(W_SEMIBOLD))
                .child(
                    icon(page.icon(), if on { c.text } else { c.muted })
                        .size(px(15.))
                        .flex_none(),
                )
                .child(div().flex_1().truncate().child(page.title()))
                .when_some(hint, |row, (hint, accent)| {
                    row.child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(if accent { c.accent } else { c.muted })
                            .child(hint),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| this.show(page, cx)))
                .into_any_element()
            })
            .collect();
        let selected = self.pages().iter().position(|p| *p == self.page);
        let version = match &self.instance.loader {
            Some(l) => format!(
                "{} · {}",
                self.instance.minecraft,
                labels::loader_display(l.kind)
            ),
            None => format!("{} · {}", self.instance.minecraft, t!("instance.vanilla")),
        };
        v_flex()
            .w(px(NAV_WIDTH))
            .flex_none()
            .h_full()
            .pt(px(16.))
            .px(px(10.))
            .pb(px(12.))
            .bg(c.panel)
            .border_r_1()
            .border_color(c.border)
            .child(
                h_flex()
                    .gap(px(10.))
                    .px(px(6.))
                    .pb(px(16.))
                    .child(tiles::instance_tile(
                        &self.instance.name,
                        icon_path.as_ref(),
                        40.,
                        9.,
                        cx,
                    ))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(14.))
                                    .truncate()
                                    .child(self.instance.name.clone()),
                            )
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .truncate()
                                    .child(version),
                            ),
                    ),
            )
            .child(motion::highlighted(
                "instance-settings-nav",
                v_flex().gap(px(2.)),
                rows,
                selected,
                |d| d.rounded(px(6.)).bg(c.sel),
                window,
                cx,
            ))
            .child(div().flex_1())
            .child(self.render_delete(window, cx))
            .into_any_element()
    }

    /// Deleting sits apart at the bottom of the side bar, away from everyday settings.
    fn render_delete(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let danger = cx.theme().colors.danger;
        let busy = self.busy(cx);
        let (id, name) = (self.id.clone(), self.instance.name.clone());
        crate::gui::shell::app::nav_row("instance-delete", false, window, cx)
            .h(px(32.))
            .text_color(if busy { c.muted } else { danger })
            .child(icon(IconName::Trash, if busy { c.muted } else { danger }).size(px(14.)))
            .child(t!("instance.delete").to_string())
            .map(|row| {
                if busy {
                    row.tooltip(moonglass::tooltip(t!("instance.delete_running").into()))
                } else {
                    row.hover(move |s| s.bg(danger.opacity(0.12)))
                        .on_click(move |_, window, cx| {
                            confirm_delete(id.clone(), name.clone(), window, cx)
                        })
                }
            })
            .into_any_element()
    }

    fn render_head(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        h_flex()
            .flex_none()
            .items_start()
            .gap(px(12.))
            .px(px(28.))
            .pt(px(20.))
            .pb(px(14.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(20.))
                            .child(self.page.heading()),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .text_color(c.muted)
                            .line_height(relative(1.45))
                            .child(self.page.subtitle()),
                    ),
            )
            .child(
                Button::new("settings-close")
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip(t!("common.close"))
                    .on_click(|_, window, cx| moonglass::dialog::close(window, cx)),
            )
            .into_any_element()
    }
}

pub fn confirm_delete(id: String, name: String, window: &mut Window, cx: &mut App) {
    dialog::confirm(
        t!("confirm.delete_instance_title", name = name),
        t!("confirm.delete_instance_body"),
        t!("instance.delete"),
        move |window, cx| {
            let trashed = AppState::global(cx).update(cx, |s, cx| s.trash_instance(&id, cx));
            if let Err(e) = trashed {
                tracing::warn!("{e}");
                confirm_delete_for_good(id.clone(), name.clone(), window, cx);
            }
        },
        window,
        cx,
    );
}

/// Some disks have no trash: the instance is deleted there only after a second question.
fn confirm_delete_for_good(id: String, name: String, window: &mut Window, cx: &mut App) {
    dialog::confirm(
        t!("confirm.no_trash_title", name = name),
        t!("confirm.no_trash_body"),
        t!("confirm.no_trash_action"),
        move |_, cx| AppState::global(cx).update(cx, |s, cx| s.delete_instance(&id, cx)),
        window,
        cx,
    );
}

impl Render for InstanceSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = (f32::from(window.viewport_size().height) - 80.).clamp(360., HEIGHT);
        let body = match self.page {
            Page::Overview => self.render_overview(cx),
            Page::Pack => self.render_pack(cx),
            Page::Java | Page::Launch => self.render_overrides(window, cx),
            Page::Files => self.render_files(cx),
            Page::Export => self.render_export(cx),
        };
        let footer = (self.page == Page::Export).then(|| self.render_export_bar(cx));
        h_flex()
            .h(px(height))
            .items_start()
            .rounded(px(12.))
            .overflow_hidden()
            .child(self.render_nav(window, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.render_head(cx))
                    .child(
                        div()
                            .id("instance-settings-page")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(motion::enter(
                                ("instance-settings-page-in", self.page as usize),
                                v_flex().px(px(28.)).pt(px(4.)).pb(px(28.)).child(body),
                                6.,
                                window,
                                cx,
                            )),
                    )
                    .children(footer),
            )
    }
}

/// Opens the settings window of an instance, optionally on its Pack page.
pub fn open(id: String, pack: bool, window: &mut Window, cx: &mut App) {
    let Some(store) = AppState::global(cx).read(cx).store.clone() else {
        return;
    };
    let name = AppState::global(cx)
        .read(cx)
        .instance(&id)
        .map_or_else(|| id.clone(), |i| i.name.clone());
    dialog::open(name, WIDTH, window, cx, |window, cx| {
        let mut view = InstanceSettings::new(id, store, window, cx);
        if pack && view.pack.is_some() {
            view.show(Page::Pack, cx);
        }
        view
    });
}
