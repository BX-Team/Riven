mod details;
mod footer;
mod install;
mod list;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use crate::gui::widgets::markdown::Described;
use crate::gui::widgets::modrinth::client;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, ExternalPaths, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, UniformListScrollHandle, WeakEntity, Window, div, px, relative,
};
use gpui_base::input::{InputEvent, InputState};
use riven_format::{Kind, Loader, Reason, Source as EntrySource};
use riven_launch::LaunchError;
use riven_launch::instances::Instances;
use riven_launch::instances::own::Workbench;
use riven_resolve::{Plan, ResolveError};
use riven_sources::{Category, Hit, Known, Modrinth, Sort, Support, Target, Version};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::InstanceView;
use super::mods::{self, Origin};
use crate::gui::common::labels;
use crate::gui::common::pick;
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog;
use crate::gui::widgets::filters::{FILTER_MIN, FILTER_WIDTH, categories_picker, sort_dropdown};
use crate::gui::widgets::problem;
use crate::gui::widgets::tiles;
use details::Details;
use install::install;
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::{self, ToastKind};
use moonglass::{Button, IconName, Switch, Tabs, TextField, h_flex, icon, v_flex};

const WIDTH: f32 = 1040.;
const HEIGHT: f32 = 720.;
/// The list's share of the dialog's width; the details take the rest.
const LIST_SHARE: f32 = 0.54;

const KINDS: [Kind; 3] = [Kind::Mod, Kind::ResourcePack, Kind::ShaderPack];

/// What to install: queued projects and links, or files from disk of whatever kind they are.
enum Job {
    Queue(Vec<Queued>),
    Files(Vec<PathBuf>),
}

/// What an install did, item by item.
#[derive(Default)]
struct Outcome {
    plans: Vec<Plan>,
    /// Queue keys that went in or were there already.
    done: Vec<String>,
    /// Projects the instance already had.
    already: Vec<String>,
    /// `(title, error)` of items that could not be installed.
    failed: Vec<(String, String)>,
}

/// Something fetched for a project when it is first shown.
#[derive(Clone)]
enum Fetched<T> {
    Loading,
    Ready(T),
    Failed,
}

impl<T: PartialEq> PartialEq for Fetched<T> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Fetched::Ready(a), Fetched::Ready(b)) => a == b,
            (Fetched::Loading, Fetched::Loading) | (Fetched::Failed, Fetched::Failed) => true,
            _ => false,
        }
    }
}

/// A project page; compared by identity, as it is only ever replaced.
#[derive(Clone)]
struct Page(Rc<Described>);

impl PartialEq for Page {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A project another one requires.
#[derive(Clone, PartialEq, Eq)]
struct Need {
    project: String,
    title: String,
    kind: Option<Kind>,
}

/// A project's versions for the instance, newest first, and what the best of them requires.
#[derive(Clone, PartialEq)]
struct Fit {
    versions: Arc<Vec<Version>>,
    needs: Arc<Vec<Need>>,
}

/// One item waiting to be installed.
#[derive(Clone, PartialEq)]
struct Queued {
    /// The project id, or the link itself.
    key: String,
    title: String,
    kind: Kind,
    project: Option<String>,
    /// A version picked in the details; none takes the best one.
    version: Option<String>,
    link: Option<String>,
    /// What the item replaces when it updates something installed.
    replace: Option<Replace>,
}

/// How an installed project gives way to another version of it.
#[derive(Clone, PartialEq, Eq)]
enum Replace {
    /// The player's entry, by id.
    Entry(String),
    /// A file put in the folder by hand.
    File(PathBuf),
}

/// A project the instance has.
#[derive(Clone, PartialEq, Eq, Default)]
struct Present {
    /// The installed version's id and release time, once Modrinth knows the file.
    version: Option<(String, String)>,
    /// None for the pack's files, which the pack keeps up to date.
    replace: Option<Replace>,
}

/// Where a project stands for this instance.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Add,
    Queued,
    Installed,
    /// Installed, and a newer version fits.
    Update,
    Incompatible,
}

/// The "Add content" dialog of an instance: mods, resource packs and shaders.
pub struct AddMods {
    id: String,
    view: WeakEntity<InstanceView>,
    title: SharedString,
    minecraft: String,
    loader: Option<Loader>,
    icon_path: Option<PathBuf>,
    kind: Kind,
    /// Files of each kind the instance has.
    counts: HashMap<Kind, usize>,
    query: Entity<InputState>,
    categories: Vec<Category>,
    picked_categories: Vec<String>,
    sort: Sort,
    /// Only content made for the instance's game version.
    compat: bool,
    hits: Vec<Hit>,
    icons: HashMap<String, PathBuf>,
    searching: bool,
    search_serial: u64,
    /// Modrinth projects the instance already has.
    installed: HashMap<String, Present>,
    /// The instance follows a pack that keeps mods to itself.
    mods_locked: bool,
    /// The dialog's width, which the panes split.
    width: f32,
    /// The project shown on the right.
    focus: Option<Hit>,
    pages: HashMap<String, Fetched<Page>>,
    fits: HashMap<String, Fetched<Fit>>,
    /// Versions picked in the details for projects not queued yet.
    versions: HashMap<String, String>,
    queue: Vec<Queued>,
    details: Entity<Details>,
    /// The "from file" overlay is open.
    dropping: bool,
    installing: bool,
    /// Stops the install; closing the dialog stops it too.
    abort: Option<runtime::Abort>,
    /// `(done, total, current title)` while installing.
    progress: Option<(usize, usize, String)>,
    /// What the last install did; failures go to toasts.
    status: Option<SharedString>,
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

fn support_label(support: Support) -> SharedString {
    match support {
        Support::Required => t!("add_mods.side_required"),
        Support::Optional => t!("add_mods.side_optional"),
        Support::Unsupported => t!("add_mods.side_unsupported"),
        Support::Unknown => "—".into(),
    }
    .into()
}

fn kind_tab(kind: Kind) -> SharedString {
    match kind {
        Kind::ResourcePack => t!("instance.tabs.resourcepacks"),
        Kind::ShaderPack => t!("instance.tabs.shaders"),
        _ => t!("instance.tabs.mods"),
    }
    .into()
}

/// The kind as a short word on a chip: "mod", "resource pack".
fn kind_word(kind: Option<Kind>) -> SharedString {
    match kind {
        Some(Kind::ResourcePack) => t!("add_content.word_resourcepack"),
        Some(Kind::ShaderPack) => t!("add_content.word_shader"),
        _ => t!("add_content.word_mod"),
    }
    .into()
}

fn search_hint(kind: Kind) -> SharedString {
    match kind {
        Kind::ResourcePack => t!("add_content.search_resourcepacks"),
        Kind::ShaderPack => t!("add_content.search_shaders"),
        _ => t!("add_content.search_mods"),
    }
    .into()
}

/// A link typed in the search field rather than words to look for.
fn as_link(query: &str) -> Option<&str> {
    let q = query.trim();
    let lower = q.to_ascii_lowercase();
    let link = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("www.")
        || lower.ends_with(".zip")
        || lower.ends_with(".jar");
    (link && !q.contains(char::is_whitespace)).then_some(q)
}

/// Files of each content kind in the game folder.
fn count_files(game_dir: &std::path::Path) -> HashMap<Kind, usize> {
    KINDS
        .into_iter()
        .map(|kind| {
            let n = riven_launch::instances::mods::scan(game_dir, super::folder(kind))
                .map_or(0, |files| files.len());
            (kind, n)
        })
        .collect()
}

/// The Modrinth projects in the instance's content folders with their versions, and how each could be replaced.
async fn installed_projects(store: Instances, id: String) -> HashMap<String, Present> {
    let game_dir = store.game_dir(&id);
    let scan_dir = game_dir.clone();
    let rows = runtime::blocking(move || {
        KINDS
            .into_iter()
            .flat_map(|kind| {
                let rows = mods::scan_rows(&scan_dir, super::folder(kind));
                mods::describe(&scan_dir, rows, &|_, _| {})
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let known: Vec<Known> = rows
        .iter()
        .map(|r| Known {
            sha512: r.details.as_ref().map(|d| d.sha512.clone()),
            sha1: r.details.as_ref().map(|d| d.sha1.clone()),
        })
        .collect();
    let matched = riven_sources::identify(&modrinth(), &known)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("cannot look the instance's files up on Modrinth: {e}");
            vec![None; rows.len()]
        });
    let mut out: HashMap<String, Present> = HashMap::new();
    for (row, found) in rows.into_iter().zip(matched) {
        let project = found
            .as_ref()
            .map(|m| m.info.id.clone())
            .or_else(|| row.project.clone());
        let Some(project) = project else {
            continue;
        };
        let replace = match row.origin {
            Origin::Pack => None,
            Origin::Own(entry) => Some(Replace::Entry(entry)),
            Origin::Manual => Some(Replace::File(row.file.path.clone())),
        };
        out.insert(
            project,
            Present {
                version: found.map(|m| (m.version.id, m.version.published)),
                replace,
            },
        );
    }
    if let Ok(bench) = Workbench::open(&store, &id).await {
        for project in bench.projects() {
            out.entry(project).or_default();
        }
    }
    out
}

impl AddMods {
    fn new(
        id: String,
        view: WeakEntity<InstanceView>,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = AppState::global(cx).read(cx);
        let instance = state.instance(&id).cloned();
        let icon_path = state.icons.get(&id).cloned();
        let mods_locked = match (&instance, &state.store) {
            (Some(instance), Some(store)) => {
                !riven_launch::instances::own::editable(instance, &store.game_dir(&id))
            }
            _ => false,
        };
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(search_hint(kind)));
        query.update(cx, |s, cx| s.focus(window, cx));
        let subs = vec![cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                this.search(cx);
            }
        })];
        let add = cx.entity().downgrade();
        let details = cx.new(|_| Details {
            add,
            shown: None,
            width: WIDTH * (1. - LIST_SHARE),
        });
        let mut this = Self {
            id,
            view,
            title: instance
                .as_ref()
                .map(|i| i.name.clone().into())
                .unwrap_or_default(),
            minecraft: instance
                .as_ref()
                .map(|i| i.minecraft.clone())
                .unwrap_or_default(),
            loader: instance.and_then(|i| i.loader),
            icon_path,
            kind,
            counts: HashMap::new(),
            query,
            categories: Vec::new(),
            picked_categories: Vec::new(),
            sort: Sort::Relevance,
            compat: true,
            hits: Vec::new(),
            icons: HashMap::new(),
            searching: false,
            search_serial: 0,
            installed: HashMap::new(),
            mods_locked,
            width: WIDTH,
            focus: None,
            pages: HashMap::new(),
            fits: HashMap::new(),
            versions: HashMap::new(),
            queue: Vec::new(),
            details,
            dropping: false,
            installing: false,
            abort: None,
            progress: None,
            status: None,
            problems: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            _subs: subs,
        };
        this.search(cx);
        this.read_installed(cx);
        this.read_counts(cx);
        this.load_categories(cx);
        this
    }

    /// What searches look for: the game version, the loader and the open kind; none for mods without a loader.
    fn target(&self) -> Option<Target> {
        let loader = match self.loader.as_ref().map(|l| l.kind) {
            Some(loader) => loader,
            None if self.kind == Kind::Mod => return None,
            // Packs and shaders are not filtered by loader.
            None => riven_format::LoaderKind::Fabric,
        };
        Some(Target {
            minecraft: self.minecraft.clone(),
            loader,
            kind: self.kind,
        })
    }

    fn load_categories(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let all = runtime::spawn(async { modrinth().categories().await })
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.categories = all;
                cx.notify();
            });
        })
        .detach();
    }

    fn kind_categories(&self) -> Vec<Category> {
        let wanted = riven_sources::modrinth::project_type(Some(self.kind));
        self.categories
            .iter()
            .filter(|c| c.project_type == wanted)
            .cloned()
            .collect()
    }

    /// Learns which Modrinth projects the instance has and at which versions, to mark them in the results.
    fn read_installed(&mut self, cx: &mut Context<Self>) {
        let Some(store) = AppState::global(cx).read(cx).store.clone() else {
            return;
        };
        let id = self.id.clone();
        cx.spawn(async move |this, cx| {
            let found = runtime::spawn(installed_projects(store, id)).await;
            if let Ok(found) = found {
                let _ = this.update(cx, |this, cx| {
                    this.installed = found;
                    this.queue.retain(|q| {
                        q.replace.is_some()
                            || q.project
                                .as_ref()
                                .is_none_or(|p| !this.installed.contains_key(p))
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn read_counts(&mut self, cx: &mut Context<Self>) {
        let Some(store) = AppState::global(cx).read(cx).store.clone() else {
            return;
        };
        let game_dir = store.game_dir(&self.id);
        cx.spawn(async move |this, cx| {
            let counts = runtime::blocking(move || count_files(&game_dir))
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.counts = counts;
                cx.notify();
            });
        })
        .detach();
    }

    fn show_kind(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind == kind {
            return;
        }
        self.kind = kind;
        self.picked_categories.clear();
        self.hits.clear();
        self.focus = None;
        self.query.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.set_placeholder(search_hint(kind), window, cx);
            s.focus(window, cx);
        });
        self.search(cx);
    }

    /// Where `hit` stands: queued, installed or older than it could be, not for this game, or free to add.
    fn state_of(&self, hit: &Hit) -> State {
        if self.queue.iter().any(|q| q.key == hit.id) {
            State::Queued
        } else if let Some(present) = self.installed.get(&hit.id) {
            if present.replace.is_some() && self.newer(&hit.id, present).is_some() {
                State::Update
            } else {
                State::Installed
            }
        } else if !self.fits_game(hit) {
            State::Incompatible
        } else {
            State::Add
        }
    }

    /// The best fitting version of `project` when it is newer than the installed one.
    fn newer(&self, project: &str, present: &Present) -> Option<&Version> {
        let (installed, published) = present.version.as_ref()?;
        let Some(Fetched::Ready(fit)) = self.fits.get(project) else {
            return None;
        };
        let best = fit
            .versions
            .iter()
            .find(|v| v.channel == riven_sources::Channel::Release)
            .or(fit.versions.first())?;
        (best.id != *installed && best.published > *published).then_some(best)
    }

    /// Whether `hit` has a version for the instance's game and, for mods, its loader.
    fn fits_game(&self, hit: &Hit) -> bool {
        if !hit.game_versions.contains(&self.minecraft) {
            return false;
        }
        if self.kind != Kind::Mod {
            return true;
        }
        let Some(loader) = self.loader.as_ref().map(|l| l.kind) else {
            return false;
        };
        let name = riven_sources::loader_name(loader);
        hit.loaders
            .iter()
            .any(|l| l == name || (loader == riven_format::LoaderKind::Quilt && l == "fabric"))
    }

    /// What `project` requires that the instance lacks, as far as it is known.
    fn missing(&self, project: &str) -> Vec<Need> {
        match self.fits.get(project) {
            Some(Fetched::Ready(fit)) => fit
                .needs
                .iter()
                .filter(|n| !self.installed.contains_key(&n.project))
                .cloned()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// What the queue brings along that is not queued itself.
    fn auto_deps(&self) -> Vec<Need> {
        let mut out: Vec<Need> = Vec::new();
        for item in &self.queue {
            let Some(project) = &item.project else {
                continue;
            };
            for need in self.missing(project) {
                let queued = self.queue.iter().any(|q| q.key == need.project);
                if !queued && !out.iter().any(|n| n.project == need.project) {
                    out.push(need);
                }
            }
        }
        out
    }

    fn enqueue(&mut self, hit: &Hit, cx: &mut Context<Self>) {
        let replace = match self.state_of(hit) {
            State::Add => None,
            State::Update => self.installed.get(&hit.id).and_then(|p| p.replace.clone()),
            _ => return,
        };
        self.queue.push(Queued {
            key: hit.id.clone(),
            title: hit.title.clone(),
            kind: self.kind,
            project: Some(hit.id.clone()),
            version: self.versions.get(&hit.id).cloned(),
            link: None,
            replace,
        });
        self.status = None;
        cx.notify();
    }

    fn dequeue(&mut self, key: &str, cx: &mut Context<Self>) {
        self.queue.retain(|q| q.key != key);
        cx.notify();
    }

    fn toggle(&mut self, hit: &Hit, cx: &mut Context<Self>) {
        match self.state_of(hit) {
            State::Add | State::Update => self.enqueue(hit, cx),
            State::Queued => self.dequeue(&hit.id, cx),
            _ => {}
        }
    }

    /// Picks a version in the details, for the queued item too.
    fn pick_version(&mut self, project: &str, version: Option<String>, cx: &mut Context<Self>) {
        match &version {
            Some(v) => self.versions.insert(project.to_owned(), v.clone()),
            None => self.versions.remove(project),
        };
        if let Some(item) = self.queue.iter_mut().find(|q| q.key == project) {
            item.version = version;
        }
        cx.notify();
    }

    fn enqueue_link(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.queue.iter().any(|q| q.key == link) {
            return;
        }
        let title = link
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(link)
            .to_owned();
        self.queue.push(Queued {
            key: link.to_owned(),
            title,
            kind: self.kind,
            project: None,
            version: None,
            link: Some(link.to_owned()),
            replace: None,
        });
        self.query.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    /// Closes the dialog and shows the instance's tab of `kind`.
    fn open_tab(&self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self
            .view
            .update(cx, |view, cx| view.show_kind(kind, window, cx));
        moonglass::dialog::close(window, cx);
    }

    fn run(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        if self.installing {
            return;
        }
        let id = self.id.clone();
        let Some(store) = AppState::global(cx).read(cx).store.clone() else {
            return;
        };
        self.installing = true;
        self.dropping = false;
        self.status = None;
        self.problems.clear();
        cx.notify();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (done, abort) = runtime::spawn_abortable(install(store, id, job, tx));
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
                this.installing = false;
                this.abort = None;
                this.progress = None;
                let Ok(result) = result else {
                    toast::show(ToastKind::Info, t!("launch.cancelled"), cx);
                    this.reload_host(window, cx);
                    cx.notify();
                    return;
                };
                match result {
                    Ok(outcome) => this.finish(outcome, window, cx),
                    Err(LaunchError::Resolve(ResolveError::AlreadyPresent { .. })) => {
                        this.status = Some(t!("add_mods.already").into());
                    }
                    Err(e) => {
                        tracing::warn!("{e}");
                        toast::show(ToastKind::Error, problem::content_error(&e), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        self.run(Job::Queue(self.queue.clone()), window, cx);
    }

    fn install_files(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if !paths.is_empty() {
            self.run(Job::Files(paths), window, cx);
        }
    }

    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let paths = pick::files(t!("pick.content"), pick::CONTENT, true).await;
            let _ = this.update_in(cx, |this, window, cx| this.install_files(paths, window, cx));
        })
        .detach();
    }

    fn finish(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        for entry in outcome.plans.iter().flat_map(|p| &p.add) {
            if let EntrySource::Modrinth { project, .. } = &entry.source {
                self.installed.entry(project.clone()).or_default();
            }
        }
        for project in &outcome.already {
            self.installed.entry(project.clone()).or_default();
        }
        self.queue.retain(|q| !outcome.done.contains(&q.key));
        self.problems = outcome
            .plans
            .iter()
            .flat_map(|p| &p.problems)
            .map(|p| p.to_string().into())
            .collect();
        for (title, e) in &outcome.failed {
            toast::show(ToastKind::Error, format!("{title}: {e}"), cx);
        }
        self.status = match summary(&outcome.plans) {
            Some(text) => {
                toast::show(ToastKind::Success, text.clone(), cx);
                Some(text)
            }
            None if outcome.failed.is_empty() => Some(t!("add_mods.already").into()),
            None => None,
        };
        self.read_counts(cx);
        self.read_installed(cx);
        self.reload_host(window, cx);
    }

    fn reload_host(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.view.update(cx, |view, cx| view.reload(window, cx));
    }

    fn render_head(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let line = match &self.loader {
            Some(l) => format!(
                "Minecraft {} · {} {}",
                self.minecraft,
                labels::loader_display(l.kind),
                l.version
            ),
            None => format!("Minecraft {} · {}", self.minecraft, t!("instance.vanilla")),
        };
        let view = cx.entity().downgrade();
        let selected = KINDS.iter().position(|k| *k == self.kind).unwrap_or(0);
        let counts = KINDS
            .iter()
            .map(|k| {
                self.counts
                    .get(k)
                    .map(|n| SharedString::from(n.to_string()))
                    .unwrap_or_default()
            })
            .collect();
        let tabs = Tabs::new(
            "add-content-kind",
            KINDS.iter().map(|k| kind_tab(*k)).collect(),
            selected,
            move |ix, window, cx| {
                let _ = view.update(cx, |this, cx| this.show_kind(KINDS[ix], window, cx));
            },
        )
        .counts(counts);
        h_flex()
            .flex_none()
            .gap(px(14.))
            .pl(px(24.))
            .pr(px(16.))
            .pt(px(16.))
            .pb(px(12.))
            .child(tiles::instance_tile(
                &self.title,
                self.icon_path.as_ref(),
                36.,
                8.,
                cx,
            ))
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(16.))
                            .truncate()
                            .child(t!("add_content.title", name = self.title).to_string()),
                    )
                    .child(
                        div()
                            .mt(px(3.))
                            .font_family(cx.theme().mono.clone())
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .child(line),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .p(px(3.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .child(tabs),
            )
            .child(
                Button::new("add-content-close")
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip(t!("common.close"))
                    .on_click(|_, window, cx| moonglass::dialog::close(window, cx)),
            )
            .into_any_element()
    }

    fn list_width(&self) -> f32 {
        (self.width * LIST_SHARE).round()
    }

    fn render_filters(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let view = cx.entity().downgrade();
        // Room left beside the search field, the compat switch and the gaps, shared by two filters.
        let filter = ((self.width - 48. - 240. - 200. - 24.) / 2.).clamp(FILTER_MIN, FILTER_WIDTH);
        let link = as_link(&self.query.read(cx).value()).is_some();
        let categories = {
            let view = view.clone();
            categories_picker(
                "add-content-categories",
                &self.kind_categories(),
                &self.picked_categories,
                filter,
                move |picked, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.picked_categories = picked;
                        this.search(cx);
                    });
                },
                cx,
            )
        };
        let sort = {
            let view = view.clone();
            sort_dropdown("add-content-sort", self.sort, filter, move |sort, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    if this.sort != sort {
                        this.sort = sort;
                        this.search(cx);
                    }
                });
            })
        };
        h_flex()
            .flex_none()
            .gap(px(8.))
            .px(px(24.))
            .pb(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .rounded(px(8.))
                    .when(link, |d| d.border_1().border_color(c.accent))
                    .child(
                        TextField::new(&self.query)
                            .leading(if link {
                                IconName::Link
                            } else {
                                IconName::Search
                            })
                            .clearable(),
                    ),
            )
            .child(categories)
            .child(sort)
            .child(
                h_flex().flex_none().pl(px(4.)).child(
                    Switch::new("add-content-compat", self.compat)
                        .label(t!("add_content.only_for", minecraft = self.minecraft))
                        .on_change(move |on, _, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.compat = on;
                                this.search(cx);
                            });
                        }),
                ),
            )
            .into_any_element()
    }

    fn render_link(&self, link: &str, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let modrinth = url::Url::parse(link)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.ends_with("modrinth.com")))
            .unwrap_or(false);
        let queued = self.queue.iter().any(|q| q.key == link);
        let shown = link
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .to_owned();
        let link = link.to_owned();
        v_flex()
            .flex_1()
            .px(px(24.))
            .py(px(28.))
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .child(t!("add_content.is_link").to_string()),
            )
            .child(
                h_flex()
                    .max_w(px(640.))
                    .gap(px(14.))
                    .p(px(14.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(c.accent.opacity(0.4))
                    .bg(c.accent.opacity(0.08))
                    .child(
                        div()
                            .size(px(44.))
                            .flex_none()
                            .rounded(px(10.))
                            .bg(c.accent.opacity(0.16))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::Link, c.accent).size(px(18.))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(shown),
                            )
                            .child(
                                div()
                                    .mt(px(3.))
                                    .text_size(px(12.))
                                    .text_color(c.accent)
                                    .child(if modrinth {
                                        t!("add_content.link_modrinth", minecraft = self.minecraft)
                                            .to_string()
                                    } else {
                                        t!(
                                            "add_content.link_file",
                                            kind = kind_word(Some(self.kind))
                                        )
                                        .to_string()
                                    }),
                            ),
                    )
                    .child(
                        Button::new("add-link")
                            .primary()
                            .label(if queued {
                                t!("add_content.in_queue")
                            } else {
                                t!("add_content.to_queue")
                            })
                            .disabled(queued)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.enqueue_link(&link, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .max_w(px(640.))
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(t!("add_content.link_about").to_string()),
            )
            .into_any_element()
    }

    /// The "from file" card over the dialog.
    fn render_drop(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        div()
            .absolute()
            .inset_0()
            .bg(c.panel.opacity(0.98))
            .flex()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .w(px(560.))
                    .items_center()
                    .gap(px(12.))
                    .px(px(32.))
                    .py(px(40.))
                    .rounded(px(16.))
                    .border_2()
                    .border_dashed()
                    .border_color(c.accent.opacity(0.6))
                    .bg(c.accent.opacity(0.06))
                    .text_center()
                    .child(
                        div()
                            .size(px(52.))
                            .rounded(px(12.))
                            .bg(c.accent.opacity(0.16))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::Upload, c.accent).size(px(22.))),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(16.))
                            .child(t!("add_content.drop_title").to_string()),
                    )
                    .child(
                        div()
                            .text_color(c.accent)
                            .line_height(relative(1.5))
                            .child(t!("add_content.drop_about").to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(t!("add_content.drop_note").to_string()),
                    )
                    .child(
                        h_flex()
                            .mt(px(6.))
                            .gap(px(8.))
                            .child(
                                Button::new("drop-pick")
                                    .primary()
                                    .label(t!("add_content.pick_files"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pick_files(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("drop-close")
                                    .outline()
                                    .label(t!("common.close"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.dropping = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for AddMods {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let height = (f32::from(window.viewport_size().height) - 80.).clamp(420., HEIGHT);
        self.width = WIDTH.min(f32::from(window.viewport_size().width) - 32.);
        self.sync_details(cx);
        let query = self.query.read(cx).value().to_string();
        let blocked = match (self.kind, self.target()) {
            (_, None) => Some(t!("mods.needs_loader")),
            (Kind::Mod, _) if self.mods_locked => Some(t!("mods.locked")),
            _ => None,
        };
        let body: AnyElement = match (as_link(&query), blocked) {
            (_, Some(why)) => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .px(px(40.))
                .text_center()
                .text_color(c.muted)
                .child(why.to_string())
                .into_any_element(),
            (Some(link), None) => self.render_link(link, cx),
            (None, None) => h_flex()
                .flex_1()
                .min_h_0()
                .items_start()
                .child(self.render_list(cx))
                .child(
                    self.details.clone().cached(
                        gpui::StyleRefinement::default()
                            .w(px(self.width - self.list_width()))
                            .h_full(),
                    ),
                )
                .into_any_element(),
        };
        v_flex()
            .id("add-content")
            .relative()
            .h(px(height))
            .rounded(px(12.))
            .overflow_hidden()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(c.accent.opacity(0.04)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                cx.stop_propagation();
                this.install_files(paths.paths().to_vec(), window, cx);
            }))
            .child(self.render_head(cx))
            .child(self.render_filters(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(c.border)
                    .child(body),
            )
            .child(self.render_footer(cx))
            .when(self.dropping, |d| d.child(self.render_drop(cx)))
    }
}

pub fn open(
    id: String,
    kind: Kind,
    view: WeakEntity<InstanceView>,
    window: &mut Window,
    cx: &mut App,
) {
    let name = AppState::global(cx)
        .read(cx)
        .instance(&id)
        .map_or_else(|| id.clone(), |i| i.name.clone());
    let title = t!("add_content.title", name = name);
    dialog::open(title, WIDTH, window, cx, |window, cx| {
        AddMods::new(id, view, kind, window, cx)
    });
}
