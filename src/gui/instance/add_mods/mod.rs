mod details;
mod install;
mod modrinth;
mod project;
mod sources;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::gui::widgets::markdown::Described;
use crate::gui::widgets::modrinth::client;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, UniformListScrollHandle, WeakEntity, Window, div, px,
};
use gpui_base::input::{InputEvent, InputState};
use riven_format::{Kind, Reason, Side, Source as EntrySource};
use riven_launch::LaunchError;
use riven_launch::instances::own::Workbench;
use riven_resolve::{Plan, ResolveError};
use riven_sources::{Hit, Modrinth, Support, Target};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::{InstanceView, mods};
use crate::gui::common::labels;
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::dev::DevView;
use crate::gui::widgets::dialog;
use details::Details;
use install::install;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, IconName, Tabs, h_flex, icon, motion, v_flex};

const WIDTH: f32 = 1080.;
const DETAILS_WIDTH: f32 = 360.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Modrinth,
    Link,
    File,
}

const MODES: [Mode; 3] = [Mode::Modrinth, Mode::Link, Mode::File];

/// What to install: Modrinth projects (id, title), a link to a jar, or jars from disk.
enum Job {
    Projects(Vec<(String, String)>),
    Link(String),
    Files(Vec<PathBuf>),
}

/// What an install did, project by project.
#[derive(Default)]
struct Outcome {
    plans: Vec<Plan>,
    /// Projects the instance already had.
    already: Vec<String>,
    /// `(title, error)` of projects that could not be installed.
    failed: Vec<(String, String)>,
}

/// A project page, fetched when its project is first shown in the details.
#[derive(Clone)]
enum Page {
    Loading,
    Ready(Rc<Described>),
    Failed,
}

impl PartialEq for Page {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Page::Ready(a), Page::Ready(b)) => Rc::ptr_eq(a, b),
            (Page::Loading, Page::Loading) | (Page::Failed, Page::Failed) => true,
            _ => false,
        }
    }
}

/// Everything the details panel shows, compared to skip drawing it again.
#[derive(Clone, PartialEq)]
struct Shown {
    hit: Hit,
    icon: Option<PathBuf>,
    page: Option<Page>,
    installed: bool,
    installing: bool,
    busy: bool,
    selected: bool,
}

/// Where added content goes.
enum Host {
    Instance {
        id: String,
        view: WeakEntity<InstanceView>,
    },
    /// The developer section's pack project, written to `riven.json`.
    Project(WeakEntity<DevView>),
}

/// How the developer section adds content; an instance takes the defaults.
#[derive(Clone, Default)]
struct Options {
    side: Option<Side>,
    group: Option<String>,
    betas: bool,
}

const PROJECT_KINDS: [Kind; 3] = [Kind::Mod, Kind::ResourcePack, Kind::ShaderPack];
const SIDES: [Option<Side>; 4] = [
    None,
    Some(Side::Client),
    Some(Side::Server),
    Some(Side::Both),
];

/// The "Add mods" dialog of an instance, or "Add content" of a pack project.
pub struct AddMods {
    host: Host,
    kind: Kind,
    options: Options,
    target: Option<Target>,
    mode: Mode,
    query: Entity<InputState>,
    link: Entity<InputState>,
    hits: Vec<Hit>,
    icons: HashMap<String, PathBuf>,
    searching: bool,
    search_serial: u64,
    /// Modrinth projects the instance already has.
    installed: HashSet<String>,
    /// Projects picked for installing together, in the order they were picked.
    selected: Vec<Hit>,
    /// The project shown on the right.
    focus: Option<Hit>,
    pages: HashMap<String, Page>,
    details: Entity<Details>,
    /// The project id, link or file being installed.
    installing: Option<String>,
    /// Stops the install; closing the dialog stops it too.
    abort: Option<runtime::Abort>,
    /// `(done, total, current title)` while several projects install.
    progress: Option<(usize, usize, String)>,
    /// The last outcome; `true` marks a failure.
    status: Option<(bool, SharedString)>,
    problems: Vec<SharedString>,
    scroll: UniformListScrollHandle,
    _subs: Vec<Subscription>,
}

impl Drop for AddMods {
    fn drop(&mut self) {
        if let Some(abort) = &self.abort {
            abort.abort();
        }
    }
}

fn modrinth() -> Modrinth {
    client(Duration::from_secs(3600))
}

/// Marks an error that only says the project already has it.
const ALREADY: &str = "\0already";

/// "Added Sodium and 2 dependencies" for what the plans installed.
fn summary(plans: &[Plan]) -> Option<SharedString> {
    let added = plans.iter().flat_map(|p| &p.add);
    let names: Vec<&str> = added
        .clone()
        .filter(|e| e.reason == Reason::Explicit)
        .map(|e| e.name.as_str())
        .collect();
    if names.is_empty() {
        return None;
    }
    let deps = added.filter(|e| e.reason == Reason::Dependency).count();
    let names = names.join(", ");
    Some(if deps == 0 {
        t!("add_mods.added", names = names).into()
    } else {
        t!("add_mods.added_with_deps", names = names, n = deps).into()
    })
}

fn side_label(side: Option<Side>) -> SharedString {
    match side {
        None => t!("dev.side_default"),
        Some(Side::Client) => t!("dev.side_client"),
        Some(Side::Server) => t!("dev.side_server"),
        Some(Side::Both) => t!("dev.side_both"),
    }
    .into()
}

fn support_label(support: Support) -> SharedString {
    match support {
        Support::Required => t!("add_mods.side_required"),
        Support::Optional => t!("add_mods.side_optional"),
        Support::Unsupported => t!("add_mods.side_unsupported"),
        Support::Unknown => "—".into(),
    }
    .into()
}

/// The dialog's wording for a kind of content; `key` is one of the per-kind keys.
fn copy(kind: Kind, key: &str) -> SharedString {
    let text = match (kind, key) {
        (Kind::ResourcePack, "title") => t!("add_content.resourcepack.title"),
        (Kind::ResourcePack, "search") => t!("add_content.resourcepack.search"),
        (Kind::ResourcePack, "link_hint") => t!("add_content.resourcepack.link_hint"),
        (Kind::ResourcePack, "link_about") => t!("add_content.resourcepack.link_about"),
        (Kind::ResourcePack, "file_about") => t!("add_content.resourcepack.file_about"),
        (Kind::ResourcePack, "pick_one") => t!("add_content.resourcepack.pick_one"),
        (Kind::ShaderPack, "title") => t!("add_content.shader.title"),
        (Kind::ShaderPack, "search") => t!("add_content.shader.search"),
        (Kind::ShaderPack, "link_hint") => t!("add_content.shader.link_hint"),
        (Kind::ShaderPack, "link_about") => t!("add_content.shader.link_about"),
        (Kind::ShaderPack, "file_about") => t!("add_content.shader.file_about"),
        (Kind::ShaderPack, "pick_one") => t!("add_content.shader.pick_one"),
        (_, "title") => t!("add_mods.title"),
        (_, "search") => t!("add_mods.search"),
        (_, "link_hint") => t!("add_mods.link_hint"),
        (_, "link_about") => t!("add_mods.link_about"),
        (_, "file_about") => t!("add_mods.file_about"),
        _ => t!("add_mods.pick_one"),
    };
    text.into()
}

fn target_for(host: &Host, kind: Kind, cx: &App) -> Option<Target> {
    let (minecraft, loader) = match host {
        Host::Instance { id, .. } => {
            let state = AppState::global(cx).read(cx);
            let i = state.instance(id)?;
            (i.minecraft.clone(), i.loader.as_ref().map(|l| l.kind))
        }
        Host::Project(view) => {
            let ws = view.upgrade()?.read(cx).workspace()?;
            (ws.project.minecraft, Some(ws.project.loader.kind))
        }
    };
    let loader = match loader {
        Some(loader) => loader,
        None if kind == Kind::Mod => return None,
        // Packs and shaders are not filtered by loader.
        None => riven_format::LoaderKind::Fabric,
    };
    Some(Target {
        minecraft,
        loader,
        kind,
    })
}

fn known_for(host: &Host, kind: Kind, cx: &App) -> Vec<String> {
    match host {
        Host::Instance { view, .. } => view
            .upgrade()
            .map(|v| v.read(cx).known_projects(kind))
            .unwrap_or_default(),
        Host::Project(view) => view
            .upgrade()
            .and_then(|v| v.read(cx).workspace())
            .map(|ws| {
                ws.project
                    .content
                    .iter()
                    .filter_map(|e| match &e.source {
                        EntrySource::Modrinth { project, .. } => Some(project.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

impl AddMods {
    fn new(host: Host, kind: Kind, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let target = target_for(&host, kind, cx);
        let dev = matches!(host, Host::Project(_));
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder(copy(kind, "search").to_string()));
        query.update(cx, |s, cx| s.focus(window, cx));
        let link_hint: SharedString = if dev {
            t!("add_content.dev.link_hint").into()
        } else {
            copy(kind, "link_hint")
        };
        let link = cx.new(|cx| InputState::new(window, cx).placeholder(link_hint.to_string()));
        let subs = vec![
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.search(cx);
                }
            }),
            cx.subscribe_in(&link, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_link(window, cx);
                }
            }),
        ];
        let known = known_for(&host, kind, cx);
        let add = cx.entity().downgrade();
        let details = cx.new(|_| Details {
            add,
            kind,
            shown: None,
            height: 0.,
        });
        let mut this = Self {
            host,
            kind,
            options: Options::default(),
            target,
            mode: Mode::Modrinth,
            query,
            link,
            hits: Vec::new(),
            icons: HashMap::new(),
            searching: false,
            search_serial: 0,
            installed: known.into_iter().collect(),
            selected: Vec::new(),
            focus: None,
            pages: HashMap::new(),
            details,
            installing: None,
            abort: None,
            progress: None,
            status: None,
            problems: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            _subs: subs,
        };
        this.search(cx);
        this.read_installed(cx);
        this
    }

    /// Shows another kind of content: its search, its own picks.
    fn set_kind(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        if kind == self.kind || self.installing.is_some() {
            return;
        }
        self.kind = kind;
        self.target = target_for(&self.host, kind, cx);
        self.installed = known_for(&self.host, kind, cx).into_iter().collect();
        self.selected.clear();
        self.hits.clear();
        self.focus = None;
        self.status = None;
        self.problems.clear();
        self.details.update(cx, |d, _| d.kind = kind);
        self.query.update(cx, |s, cx| {
            s.set_placeholder(copy(kind, "search").to_string(), window, cx);
            s.set_value("", window, cx);
        });
        self.search(cx);
    }

    /// Learns which Modrinth projects the instance has, to mark them in the results.
    fn read_installed(&mut self, cx: &mut Context<Self>) {
        let Some(store) = AppState::global(cx).read(cx).store.clone() else {
            return;
        };
        let Host::Instance { id, .. } = &self.host else {
            return;
        };
        let id = id.clone();
        cx.spawn(async move |this, cx| {
            let found = runtime::spawn(async move {
                Workbench::open(&store, &id)
                    .await
                    .map(|bench| bench.projects())
            })
            .await;
            if let Ok(Ok(projects)) = found {
                let _ = this.update(cx, |this, cx| {
                    this.installed.extend(projects);
                    this.selected.retain(|h| !this.installed.contains(&h.id));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn run(&mut self, job: Job, key: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.installing.is_some() {
            return;
        }
        let id = match &self.host {
            Host::Instance { id, .. } => id.clone(),
            Host::Project(view) => {
                let view = view.clone();
                return self.run_project(job, key, view, window, cx);
            }
        };
        let Some(store) = AppState::global(cx).read(cx).store.clone() else {
            return;
        };
        self.installing = Some(key);
        self.status = None;
        self.problems.clear();
        cx.notify();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (done, abort) = runtime::spawn_abortable(install(store, id, self.kind, job, tx));
        self.abort = Some(abort);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(step) = rx.recv().await {
                let alive = this.update(cx, |this, cx| {
                    this.progress = Some(step);
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
            let result = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.installing = None;
                this.abort = None;
                this.progress = None;
                let Ok(result) = result else {
                    this.status = Some((true, t!("launch.cancelled").into()));
                    this.reload_host(window, cx);
                    cx.notify();
                    return;
                };
                match result {
                    Ok(outcome) => this.finish(outcome, window, cx),
                    Err(LaunchError::Resolve(ResolveError::AlreadyPresent { .. })) => {
                        this.status = Some((false, t!("add_mods.already").into()));
                    }
                    Err(e) => {
                        tracing::warn!("{e}");
                        this.status = Some((true, e.to_string().into()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn finish(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        for entry in outcome.plans.iter().flat_map(|p| &p.add) {
            if let EntrySource::Modrinth { project, .. } = &entry.source {
                self.installed.insert(project.clone());
            }
        }
        self.installed.extend(outcome.already.iter().cloned());
        self.selected.retain(|h| !self.installed.contains(&h.id));
        self.problems = outcome
            .plans
            .iter()
            .flat_map(|p| &p.problems)
            .map(|p| p.to_string().into())
            .chain(
                outcome
                    .failed
                    .iter()
                    .map(|(title, e)| format!("{title}: {e}").into()),
            )
            .collect();
        let failed = !outcome.failed.is_empty();
        self.status = match summary(&outcome.plans) {
            Some(text) => Some((failed, text)),
            None if failed => Some((true, t!("add_mods.failed").into())),
            None => Some((false, t!("add_mods.already").into())),
        };
        if let Some((false, text)) = &self.status {
            moonglass::toast::show(moonglass::toast::ToastKind::Success, text.clone(), cx);
        }
        self.reload_host(window, cx);
    }

    fn reload_host(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Host::Instance { view, .. } = &self.host {
            let _ = view.update(cx, |view, cx| view.reload(window, cx));
        }
    }

    /// Under the list: what is picked, progress, and how the last install went.
    fn render_status(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let picked = self.selected.len();
        let left: AnyElement = if self.mode == Mode::Modrinth && picked > 0 {
            h_flex()
                .gap(px(8.))
                .child(t!("add_mods.picked", n = picked).to_string())
                .child(
                    Button::new("clear-selection")
                        .ghost()
                        .size(ButtonSize::Xs)
                        .label(t!("add_mods.clear"))
                        .disabled(self.installing.is_some())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.selected.clear();
                            cx.notify();
                        })),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let right: AnyElement = match (&self.progress, &self.status) {
            (Some((done, total, title)), _) => h_flex()
                .gap(px(8.))
                .text_color(c.muted)
                .child(motion::spinner(
                    "install-spinner",
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(
                    t!(
                        "add_mods.progress",
                        done = done + 1,
                        total = total,
                        name = title
                    )
                    .to_string(),
                )
                .into_any_element(),
            (None, Some((failed, text))) => div()
                .min_w_0()
                .truncate()
                .text_color(if *failed { c.warn } else { c.ok })
                .child(text.clone())
                .into_any_element(),
            _ => div().into_any_element(),
        };
        v_flex()
            .gap(px(4.))
            .child(
                h_flex()
                    .min_h(px(26.))
                    .gap(px(12.))
                    .child(left)
                    .child(div().flex_1())
                    .child(right)
                    .when_some(self.abort.clone(), |row, abort| {
                        row.child(
                            Button::new("stop-install")
                                .ghost()
                                .size(ButtonSize::Xs)
                                .label(t!("common.stop"))
                                .on_click(move |_, _, _| abort.abort()),
                        )
                    }),
            )
            .when(!self.problems.is_empty(), |col| {
                col.child(
                    v_flex()
                        .id("install-problems")
                        .max_h(px(72.))
                        .overflow_y_scroll()
                        .children(
                            self.problems.iter().map(|p| {
                                div().text_size(px(12.)).text_color(c.warn).child(p.clone())
                            }),
                        ),
                )
            })
            .into_any_element()
    }
}

impl Render for AddMods {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = (f32::from(window.viewport_size().height) - 300.).clamp(240., 560.);
        self.sync_details(height, cx);
        let view = cx.entity().downgrade();
        let selected = MODES.iter().position(|m| *m == self.mode).unwrap_or(0);
        let tabs = Tabs::new(
            "add-mods-mode",
            vec![
                "Modrinth".into(),
                t!("add_mods.by_link").into(),
                t!("add_mods.from_file").into(),
            ],
            selected,
            move |ix, window, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.mode = MODES[ix];
                    let focus = match this.mode {
                        Mode::Modrinth => Some(&this.query),
                        Mode::Link => Some(&this.link),
                        Mode::File => None,
                    };
                    if let Some(input) = focus.cloned() {
                        input.update(cx, |s, cx| s.focus(window, cx));
                    }
                    cx.notify();
                });
            },
        );
        let content = match self.mode {
            Mode::Modrinth => self.render_modrinth(height, cx),
            Mode::Link => div()
                .h(px(height))
                .child(self.render_link(cx))
                .into_any_element(),
            Mode::File => div()
                .h(px(height))
                .child(self.render_file(cx))
                .into_any_element(),
        };
        let body = v_flex()
            .gap(px(14.))
            .children(self.render_project_bar(cx))
            .child(h_flex().child(tabs))
            .child(content)
            .child(self.render_status(cx));
        let about = match &self.target {
            Some(target) if self.kind == Kind::Mod => t!(
                "add_mods.description",
                minecraft = target.minecraft,
                loader = labels::loader_display(target.loader)
            ),
            Some(target) => t!("add_content.description", minecraft = target.minecraft),
            None => t!("mods.needs_loader"),
        };
        let picked = self.selected.len();
        let mut buttons = vec![
            Button::new("done")
                .outline()
                .size(ButtonSize::Md)
                .label(t!("add_mods.done"))
                .on_click(|_, _, cx| AppState::global(cx).update(cx, |s, cx| s.close_modal(cx))),
        ];
        if self.mode == Mode::Modrinth {
            buttons.push(
                Button::new("install-selected")
                    .primary()
                    .size(ButtonSize::Md)
                    .icon(IconName::Plus)
                    .label(t!("add_mods.install_n", n = picked))
                    .disabled(picked == 0 || self.installing.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.install_selected(window, cx))),
            );
        }
        match self.host {
            Host::Project(_) => dialog::dialog_shell_help(
                t!("dev.add_title"),
                "cli/authoring#riven-add",
                about,
                body,
                buttons,
                cx,
            ),
            Host::Instance { .. } => {
                dialog::dialog_shell(copy(self.kind, "title"), about, body, buttons, cx)
            }
        }
    }
}

pub fn open(
    id: String,
    kind: Kind,
    view: WeakEntity<InstanceView>,
    window: &mut Window,
    cx: &mut App,
) {
    let dialog = cx.new(|cx| AddMods::new(Host::Instance { id, view }, kind, window, cx));
    dialog::open(dialog.into(), WIDTH, cx);
}

/// "Add content" of the developer section, starting on `kind`.
pub fn open_project(view: WeakEntity<DevView>, kind: Kind, window: &mut Window, cx: &mut App) {
    let kind = if PROJECT_KINDS.contains(&kind) {
        kind
    } else {
        Kind::Mod
    };
    let dialog = cx.new(|cx| AddMods::new(Host::Project(view), kind, window, cx));
    dialog::open(dialog.into(), WIDTH, cx);
}
