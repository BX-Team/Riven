mod custom;
mod foreign;
mod import;
mod modrinth;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use crate::gui::widgets::markdown::Described;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, UniformListScrollHandle, Window, div, img, px, relative,
};
use gpui_base::input::{InputEvent, InputState};
use riven_format::{LoaderKind, Release};
use riven_launch::import::launchers::{Foreign, Launcher};
use riven_sources::{Cache, Hit, Modrinth, Version};
use riven_sync::update::Request;
use rust_i18n::t;
use tokio::sync::mpsc;

use super::mods;
use crate::gui::common::meta::game_meta;
use crate::gui::common::runtime;
use crate::gui::common::sharp;
use crate::gui::common::state::{AppState, Route};
use crate::gui::widgets::dialog;
use crate::gui::widgets::dialog::dialog_shell;
use import::preview;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, IconName, Tabs, h_flex, icon, motion, v_flex};

const WIDTH: f32 = 1080.;
const SIDE_WIDTH: f32 = 380.;
const RESULTS: u32 = 40;
const SEARCH_DELAY: Duration = Duration::from_millis(250);
const PARALLEL_ICONS: usize = 8;
const HIT_HEIGHT: f32 = 58.;

const LOADERS: [Option<LoaderKind>; 5] = [
    None,
    Some(LoaderKind::NeoForge),
    Some(LoaderKind::Fabric),
    Some(LoaderKind::Quilt),
    Some(LoaderKind::Forge),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Modrinth,
    Custom,
    Import,
    Launchers,
}

const MODES: [Mode; 4] = [Mode::Modrinth, Mode::Custom, Mode::Import, Mode::Launchers];

/// Something fetched for a project the first time it is shown.
#[derive(Clone)]
enum Fetched<T> {
    Loading,
    Ready(T),
    Failed,
}

/// A pack checked and ready to install: its release and where the installer reads it from.
struct Prepared {
    release: Release,
    source: String,
    icon: Option<Vec<u8>>,
    /// The name the link's page gives the pack.
    title: Option<String>,
    modrinth: Option<riven_format::ModrinthPack>,
    github: Option<riven_format::GitHubPack>,
}

/// "New instance": a Modrinth modpack, an empty game, a pack from a link or file, or another launcher's instance.
pub struct NewInstance {
    mode: Mode,
    query: Entity<InputState>,
    hits: Vec<Hit>,
    icons: HashMap<String, PathBuf>,
    searching: bool,
    search_serial: u64,
    focus: Option<Hit>,
    pages: HashMap<String, Fetched<Rc<Described>>>,
    versions: HashMap<String, Fetched<Rc<Vec<Version>>>>,
    /// The picked version id of the focused modpack; none picks the newest.
    version: Option<SharedString>,
    scroll: UniformListScrollHandle,

    name: Entity<InputState>,
    mc_search: Entity<InputState>,
    mc_scroll: UniformListScrollHandle,
    releases: Vec<SharedString>,
    minecraft: Option<SharedString>,
    loader: usize,
    loader_versions: Vec<SharedString>,
    loader_version: Option<SharedString>,
    /// The build the loader suggests for the picked game version.
    loader_recommended: Option<SharedString>,
    loader_loading: bool,
    loader_scroll: UniformListScrollHandle,
    loader_serial: u64,
    /// A picked icon: a preview file and the PNG to store.
    icon: Option<(PathBuf, Vec<u8>)>,

    link: Entity<InputState>,
    prepared: Option<Prepared>,
    groups: BTreeMap<String, bool>,

    /// Instances of other launchers; none until they are first looked for.
    foreign: Option<Vec<Foreign>>,
    /// Launcher folders the player picked, looked through along with the usual places.
    foreign_roots: Vec<(Launcher, PathBuf)>,
    foreign_pick: Option<usize>,
    /// The new name; empty keeps the picked instance's, shown as the hint.
    foreign_name: Entity<InputState>,

    /// What is running, shown with a spinner; actions wait for it.
    busy: Option<SharedString>,
    /// Stops what is running; closing the dialog stops it too.
    abort: Option<runtime::Abort>,
    error: Option<SharedString>,
    _subs: Vec<Subscription>,
}

impl Drop for NewInstance {
    fn drop(&mut self) {
        if let Some(abort) = &self.abort {
            abort.abort();
        }
    }
}

fn modrinth() -> Modrinth {
    let modrinth = Modrinth::new(riven_sources::client());
    match mods::cache_dir() {
        Some(dir) => modrinth.with_cache(Cache::new(dir.join("api"), Duration::from_secs(600))),
        None => modrinth,
    }
}

fn packs_dir() -> Result<PathBuf, String> {
    riven_launch::modpack::packs_dir().map_err(|_| t!("new_instance.no_data_dir").to_string())
}

fn import_stage(stage: riven_build::import::ImportStage) -> SharedString {
    use riven_build::import::ImportStage;
    match stage {
        ImportStage::Reading => t!("new_instance.stage_reading"),
        ImportStage::Identifying { files } => t!("new_instance.stage_identifying", n = files),
        ImportStage::Downloading => t!("new_instance.stage_downloading"),
        ImportStage::Writing => t!("new_instance.stage_writing"),
    }
    .into()
}

/// Converts an `.mrpack` (path or URL) to a `.riven` archive named `stem` and reads its release.
async fn prepare_mrpack(
    source: String,
    stem: String,
    progress: mpsc::UnboundedSender<SharedString>,
) -> Result<(Release, String), String> {
    let out = packs_dir()?.join(format!("{stem}.riven"));
    riven_build::release::ship::archive_mrpack(&source, &out, |stage| {
        let _ = progress.send(import_stage(stage));
    })
    .await
    .map_err(|e| e.to_string())?;
    let source = out.to_string_lossy().into_owned();
    Ok((preview(source.clone()).await?, source))
}

async fn fetch_icon_png(url: Option<String>) -> Option<Vec<u8>> {
    let response = riven_sources::client()
        .get(url?)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .ok()?;
    let bytes = response.bytes().await.ok()?;
    tokio::task::spawn_blocking(move || mods::instance_icon(&bytes))
        .await
        .ok()?
}

impl NewInstance {
    fn new(mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |hint: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(hint.to_string()))
        };
        let query = input(t!("new_instance.search_packs").into(), window, cx);
        let name = input(t!("new_instance.name_hint").into(), window, cx);
        let mc_search = input(t!("new_instance.find_version").into(), window, cx);
        let link = input(t!("new_instance.link_hint").into(), window, cx);
        let foreign_name = input(SharedString::default(), window, cx);
        let subs = vec![
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.search(cx);
                }
            }),
            cx.subscribe(&mc_search, |_, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            }),
            cx.subscribe(&link, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.prepared = None;
                    this.error = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.check_link(cx),
                _ => {}
            }),
        ];
        cx.spawn(async move |this, cx| {
            let releases = runtime::spawn(async { game_meta().minecraft_releases().await })
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.releases = releases.into_iter().map(Into::into).collect();
                this.minecraft = this.releases.first().cloned();
                this.load_loader_versions(cx);
                cx.notify();
            });
        })
        .detach();
        let mut this = Self {
            mode,
            query,
            hits: Vec::new(),
            icons: HashMap::new(),
            searching: false,
            search_serial: 0,
            focus: None,
            pages: HashMap::new(),
            versions: HashMap::new(),
            version: None,
            scroll: UniformListScrollHandle::new(),
            name,
            mc_search,
            mc_scroll: UniformListScrollHandle::new(),
            releases: Vec::new(),
            minecraft: None,
            loader: 0,
            loader_versions: Vec::new(),
            loader_version: None,
            loader_recommended: None,
            loader_loading: false,
            loader_scroll: UniformListScrollHandle::new(),
            loader_serial: 0,
            icon: None,
            link,
            prepared: None,
            groups: BTreeMap::new(),
            foreign: None,
            foreign_roots: Vec::new(),
            foreign_pick: None,
            foreign_name,
            busy: None,
            abort: None,
            error: None,
            _subs: subs,
        };
        this.search(cx);
        if mode == Mode::Launchers {
            this.scan_foreign(cx);
        }
        this.focus_input(window, cx);
        this
    }

    fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let input = match self.mode {
            Mode::Modrinth => &self.query,
            Mode::Custom => &self.name,
            Mode::Launchers => &self.foreign_name,
            Mode::Import => &self.link,
        };
        input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Runs `work` with a spinner, turning its error into the dialog's error line.
    fn run<T: Send + 'static>(
        &mut self,
        label: SharedString,
        work: impl std::future::Future<Output = Result<T, String>> + Send + 'static,
        progress: Option<mpsc::UnboundedReceiver<SharedString>>,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(label);
        self.error = None;
        cx.notify();
        if let Some(mut progress) = progress {
            cx.spawn(async move |this, cx| {
                while let Some(text) = progress.recv().await {
                    let _ = this.update(cx, |this, cx| {
                        if this.busy.is_some() {
                            this.busy = Some(text);
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
        let (result, abort) = runtime::spawn_abortable(work);
        self.abort = Some(abort);
        cx.spawn(async move |this, cx| {
            let result = result.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = None;
                this.abort = None;
                match result {
                    Ok(Ok(value)) => done(this, value, cx),
                    Ok(Err(e)) => this.error = Some(e.into()),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_prepared(&mut self, prepared: Prepared) {
        self.groups = prepared
            .release
            .groups
            .iter()
            .map(|g| (g.id.clone(), g.default))
            .collect();
        self.prepared = Some(prepared);
    }

    /// Creates an instance for a checked pack and starts installing it into the launch bar.
    fn finish(&mut self, prepared: Prepared, title: Option<String>, cx: &mut Context<Self>) {
        let state = AppState::global(cx);
        let Some(store) = state.read(cx).store.clone() else {
            return;
        };
        let Prepared {
            release,
            source,
            icon,
            title: linked_title,
            modrinth,
            github,
        } = prepared;
        let title = title.or(linked_title);
        let typed = self.name.read(cx).value().trim().to_string();
        let name = match () {
            _ if !typed.is_empty() && self.mode != Mode::Modrinth => typed,
            _ => title.unwrap_or_else(|| release.name.clone()),
        };
        let id = match store.create(&name, &release.minecraft, Some(release.loader.clone())) {
            Ok(id) => id,
            Err(e) => {
                self.error = Some(e.to_string().into());
                cx.notify();
                return;
            }
        };
        if let Some(png) = icon
            && let Err(e) = store.set_icon(&id, &png)
        {
            tracing::warn!("{e}");
        }
        if (modrinth.is_some() || github.is_some())
            && let Err(e) = store.load(&id).and_then(|mut instance| {
                instance.modrinth = modrinth;
                instance.github = github;
                store.save(&id, &instance)
            })
        {
            tracing::warn!("{e}");
        }
        let request = Request {
            source: Some(source),
            groups: self
                .groups
                .iter()
                .map(|(g, on)| format!("{}{g}", if *on { "+" } else { "-" }))
                .collect(),
            ..Request::default()
        };
        state.update(cx, |s, cx| {
            s.reload_instances(cx);
            s.navigate(Route::Instance(id.clone()), cx);
            s.close_modal(cx);
            s.install_pack(&id, request, cx);
        });
    }
}

/// Small tags naming what a field or drop area takes.
fn chips<const N: usize>(names: [&'static str; N], cx: &App) -> gpui::Div {
    let c = cx.theme().colors;
    h_flex()
        .flex_wrap()
        .gap(px(6.))
        .children(names.into_iter().map(|name| {
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(10.))
                .bg(c.row)
                .text_size(px(11.))
                .text_color(c.text2)
                .child(name)
        }))
}

/// The right column of every mode, with a rule on its left.
fn side_panel(height: f32, cx: &App) -> gpui::Stateful<gpui::Div> {
    v_flex()
        .id("new-instance-side")
        .w(px(SIDE_WIDTH))
        .flex_none()
        .h(px(height))
        .overflow_y_scroll()
        .pl(px(16.))
        .border_l_1()
        .border_color(cx.theme().colors.border)
}

fn logo(file: Option<&PathBuf>, size: f32, cx: &App) -> AnyElement {
    let c = cx.theme().colors;
    match file {
        Some(path) => img(sharp::image(path.clone(), size))
            .size(px(size))
            .flex_none()
            .rounded(px(size / 5.))
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .rounded(px(size / 5.))
            .bg(c.sel)
            .flex()
            .items_center()
            .justify_center()
            .child(icon(IconName::Package, c.muted))
            .into_any_element(),
    }
}

impl Render for NewInstance {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let height = (f32::from(window.viewport_size().height) - 300.).clamp(240., 560.);
        let view = cx.entity().downgrade();
        let selected = MODES.iter().position(|m| *m == self.mode).unwrap_or(0);
        let tabs = Tabs::new(
            "new-instance-mode",
            vec![
                "Modrinth".into(),
                t!("new_instance.empty").into(),
                t!("new_instance.from_pack").into(),
                t!("new_instance.from_launchers").into(),
            ],
            selected,
            move |ix, window, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.mode = MODES[ix];
                    this.error = None;
                    if this.mode == Mode::Launchers && this.foreign.is_none() {
                        this.scan_foreign(cx);
                    }
                    this.focus_input(window, cx);
                    cx.notify();
                });
            },
        );
        let content = match self.mode {
            Mode::Modrinth => self.render_modrinth(height, cx),
            Mode::Custom => self.render_custom(height, cx),
            Mode::Import => self.render_import(height, cx),
            Mode::Launchers => self.render_launchers(height, cx),
        };
        let status: AnyElement = match (&self.busy, &self.error) {
            (Some(text), _) => h_flex()
                .gap(px(8.))
                .text_color(c.muted)
                .child(motion::spinner(
                    "new-instance-busy",
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(text.clone())
                .into_any_element(),
            (None, Some(error)) => div()
                .text_color(c.warn)
                .line_height(relative(1.4))
                .child(error.clone())
                .into_any_element(),
            _ => div().into_any_element(),
        };
        let body = v_flex()
            .gap(px(14.))
            .child(h_flex().child(tabs))
            .child(content)
            .child(div().min_h(px(22.)).child(status));
        let busy = self.busy.is_some();
        let cancel = match self.abort.clone() {
            Some(abort) => Button::new("stop")
                .outline()
                .size(ButtonSize::Md)
                .label(t!("common.stop"))
                .on_click(move |_, _, _| abort.abort()),
            None => Button::new("cancel")
                .outline()
                .size(ButtonSize::Md)
                .label(t!("common.cancel"))
                .on_click(|_, _, cx| AppState::global(cx).update(cx, |s, cx| s.close_modal(cx))),
        };
        let action = match self.mode {
            Mode::Modrinth => Button::new("install-modpack")
                .primary()
                .size(ButtonSize::Md)
                .icon(IconName::Plus)
                .label(t!("new_instance.install"))
                .disabled(busy || self.picked_version().is_none())
                .on_click(cx.listener(|this, _, _, cx| this.install_modrinth(cx))),
            Mode::Custom => Button::new("create")
                .primary()
                .size(ButtonSize::Md)
                .label(t!("new_instance.create"))
                .disabled(busy || self.minecraft.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
            Mode::Import => {
                let ready = self.prepared.is_some();
                Button::new("install-pack")
                    .primary()
                    .size(ButtonSize::Md)
                    .label(if ready {
                        t!("new_instance.install")
                    } else {
                        t!("new_instance.check")
                    })
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| match this.prepared.take() {
                        Some(prepared) => this.finish(prepared, None, cx),
                        None => this.check_link(cx),
                    }))
            }
            Mode::Launchers => Button::new("import-foreign")
                .primary()
                .size(ButtonSize::Md)
                .icon(IconName::Download)
                .label(t!("new_instance.copy"))
                .disabled(busy || self.foreign_pick.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.import_foreign(cx))),
        };
        dialog_shell(
            t!("new_instance.title"),
            t!("new_instance.subtitle"),
            body,
            vec![cancel, action],
            cx,
        )
    }
}

pub fn open(window: &mut Window, cx: &mut App) {
    open_mode(Mode::Modrinth, window, cx);
}

pub fn open_mode(mode: Mode, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| NewInstance::new(mode, window, cx));
    dialog::open(form.into(), WIDTH, cx);
}

/// Opens the dialog on a pack link, as from a `riven://install` link.
pub fn open_link(link: &str, window: &mut Window, cx: &mut App) {
    let link = link.to_owned();
    let form = cx.new(|cx| {
        let mut form = NewInstance::new(Mode::Import, window, cx);
        form.link
            .update(cx, |s, cx| s.set_value(link.clone(), window, cx));
        form.check_link(cx);
        form
    });
    dialog::open(form.into(), WIDTH, cx);
}

/// Opens the dialog on a pack file, as when one is dropped on the window.
pub fn open_file(path: &Path, window: &mut Window, cx: &mut App) {
    let path = path.to_owned();
    let form = cx.new(|cx| {
        let mut form = NewInstance::new(Mode::Import, window, cx);
        form.open_file(path, cx);
        form
    });
    dialog::open(form.into(), WIDTH, cx);
}
