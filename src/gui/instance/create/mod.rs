mod catalog;
mod import;
mod scratch;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use crate::gui::widgets::markdown::Described;
use crate::gui::widgets::modrinth::client;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, ExternalPaths, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, UniformListScrollHandle, Window, div, px, relative,
};
use gpui_base::input::{InputEvent, InputState};
use riven_format::{LoaderKind, Release};
use riven_launch::import::launchers::{Carry, Foreign, Launcher};
use riven_sources::{Category, Filter, Hit, Modrinth, Sort, Version};
use riven_sync::update::Request;
use rust_i18n::t;
use tokio::sync::mpsc;

use super::mods;
use crate::gui::common::meta::game_meta;
use crate::gui::common::runtime;
use crate::gui::common::state::{AppState, Route};
use crate::gui::shell::app::nav_row;
use crate::gui::widgets::dialog;
use import::preview;
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::{self, ToastKind};
use moonglass::{Button, ButtonSize, IconName, TextField, h_flex, icon, motion, v_flex};

const WIDTH: f32 = 1040.;
const HEIGHT: f32 = 720.;
const NAV_WIDTH: f32 = 228.;
/// The side bar in a window too small for the full one.
const NAV_NARROW: f32 = 196.;

const LOADERS: [Option<LoaderKind>; 5] = [
    None,
    Some(LoaderKind::Fabric),
    Some(LoaderKind::NeoForge),
    Some(LoaderKind::Forge),
    Some(LoaderKind::Quilt),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Catalog,
    Scratch,
    Import,
}

const MODES: [Mode; 3] = [Mode::Catalog, Mode::Scratch, Mode::Import];

impl Mode {
    fn title(self) -> SharedString {
        match self {
            Mode::Catalog => t!("new_instance.catalog"),
            Mode::Scratch => t!("new_instance.scratch"),
            Mode::Import => t!("new_instance.import"),
        }
        .into()
    }

    fn nav_hint(self) -> SharedString {
        match self {
            Mode::Catalog => t!("new_instance.catalog_nav"),
            Mode::Scratch => t!("new_instance.scratch_nav"),
            Mode::Import => t!("new_instance.import_nav"),
        }
        .into()
    }

    fn subtitle(self) -> SharedString {
        match self {
            Mode::Catalog => t!("new_instance.catalog_about"),
            Mode::Scratch => t!("new_instance.scratch_about"),
            Mode::Import => t!("new_instance.import_about"),
        }
        .into()
    }

    fn icon(self) -> IconName {
        match self {
            Mode::Catalog => IconName::LayoutGrid,
            Mode::Scratch => IconName::Plus,
            Mode::Import => IconName::Download,
        }
    }
}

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

/// "New instance": a Modrinth modpack, an empty game, or a pack or another launcher's instance to import.
pub struct NewInstance {
    mode: Mode,

    query: Entity<InputState>,
    filter: Filter,
    categories: Vec<Category>,
    hits: Vec<Hit>,
    total: u64,
    icons: HashMap<String, PathBuf>,
    searching: bool,
    search_serial: u64,
    focus: Option<Hit>,
    pages: HashMap<String, Fetched<Rc<Described>>>,
    versions: HashMap<String, Fetched<Rc<Vec<Version>>>>,
    /// The picked version id of the focused modpack; none picks the newest that fits.
    version: Option<SharedString>,
    /// The loader picked for a modpack that has versions for several.
    pack_loader: Option<String>,
    scroll: UniformListScrollHandle,
    pack_name: Entity<InputState>,
    game_search: Entity<InputState>,

    name: Entity<InputState>,
    releases: Vec<SharedString>,
    minecraft: Option<SharedString>,
    loader: usize,
    /// The game versions each loader has builds for, once known.
    loader_games: HashMap<LoaderKind, HashSet<String>>,
    loader_versions: Vec<SharedString>,
    loader_version: Option<SharedString>,
    /// The build the loader suggests for the picked game version.
    loader_recommended: Option<SharedString>,
    loader_loading: bool,
    loader_serial: u64,
    loader_search: Entity<InputState>,
    /// Mod sets to add right after creating, by key.
    kits: BTreeSet<&'static str>,
    /// A picked icon: a preview file and the PNG to store.
    icon: Option<(PathBuf, Vec<u8>)>,

    link: Entity<InputState>,
    prepared: Option<Prepared>,
    groups: BTreeMap<String, bool>,
    /// Instances of other launchers; none until they are first looked for.
    foreign: Option<Vec<Foreign>>,
    /// Launcher folders the player picked, looked through along with the usual places.
    foreign_roots: Vec<(Launcher, PathBuf)>,
    foreign_picked: BTreeSet<usize>,
    /// The new name when one instance is picked; empty keeps its own, shown as the hint.
    foreign_name: Entity<InputState>,
    carry: Carry,

    /// The hints last shown in the name fields.
    hints: (String, String),
    /// The dialog's width, which the pages lay out in.
    width: f32,

    /// What is running, shown with a spinner; actions wait for it.
    busy: Option<SharedString>,
    /// Stops what is running; closing the dialog stops it too.
    abort: Option<runtime::Abort>,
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
    client(Duration::from_secs(600))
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

/// A small muted heading over a block of a page.
fn heading(text: SharedString, cx: &App) -> gpui::Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().colors.text2)
        .child(text)
}

/// A rounded block on the dialog's background.
fn card(cx: &App) -> gpui::Div {
    let c = cx.theme().colors;
    v_flex()
        .p(px(14.))
        .rounded(px(12.))
        .border_1()
        .border_color(c.border)
        .bg(c.bg)
}

/// Small tags naming what a field takes.
fn chips<const N: usize>(names: [&'static str; N], cx: &App) -> gpui::Div {
    let c = cx.theme().colors;
    h_flex()
        .flex_wrap()
        .gap(px(6.))
        .children(names.into_iter().map(|name| {
            div()
                .px(px(7.))
                .py(px(2.))
                .rounded(px(4.))
                .bg(c.row)
                .font_family(cx.theme().mono.clone())
                .text_size(px(11.))
                .text_color(c.text2)
                .child(name)
        }))
}

impl NewInstance {
    fn new(mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |hint: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(hint.to_string()))
        };
        let query = input(t!("new_instance.search_packs").into(), window, cx);
        let pack_name = input(SharedString::default(), window, cx);
        let game_search = input(t!("new_instance.find_version").into(), window, cx);
        let name = input(SharedString::default(), window, cx);
        let loader_search = input(t!("new_instance.find_version").into(), window, cx);
        let link = input(t!("new_instance.link_hint").into(), window, cx);
        let foreign_name = input(SharedString::default(), window, cx);
        let subs = vec![
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.search(cx);
                }
            }),
            cx.subscribe(&name, |_, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            }),
            cx.subscribe(&link, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.prepared = None;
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
        cx.spawn(async move |this, cx| {
            let all = runtime::spawn(async { modrinth().categories().await })
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.categories = all
                    .into_iter()
                    .filter(|c| c.project_type == riven_sources::modrinth::project_type(None))
                    .collect();
                cx.notify();
            });
        })
        .detach();
        let mut this = Self {
            mode,
            query,
            filter: Filter {
                sort: Sort::Relevance,
                ..Filter::default()
            },
            categories: Vec::new(),
            hits: Vec::new(),
            total: 0,
            icons: HashMap::new(),
            searching: false,
            search_serial: 0,
            focus: None,
            pages: HashMap::new(),
            versions: HashMap::new(),
            version: None,
            pack_loader: None,
            scroll: UniformListScrollHandle::new(),
            pack_name,
            game_search,
            name,
            releases: Vec::new(),
            minecraft: None,
            loader: 1,
            loader_games: HashMap::new(),
            loader_versions: Vec::new(),
            loader_version: None,
            loader_recommended: None,
            loader_loading: false,
            loader_serial: 0,
            loader_search,
            kits: BTreeSet::new(),
            icon: None,
            link,
            prepared: None,
            groups: BTreeMap::new(),
            foreign: None,
            foreign_roots: Vec::new(),
            foreign_picked: BTreeSet::new(),
            foreign_name,
            carry: Carry {
                screenshots: false,
                ..Carry::default()
            },
            hints: Default::default(),
            width: WIDTH,
            busy: None,
            abort: None,
            _subs: subs,
        };
        this.search(cx);
        this.load_loader_games(cx);
        this.scan_foreign(cx);
        this.focus_input(window, cx);
        this
    }

    fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let input = match self.mode {
            Mode::Catalog => &self.query,
            Mode::Scratch => &self.name,
            Mode::Import => &self.link,
        };
        input.update(cx, |s, cx| s.focus(window, cx));
    }

    fn show_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.focus_input(window, cx);
        cx.notify();
    }

    /// Runs `work` with a spinner, showing its error as a toast.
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
                    Ok(Err(e)) => toast::show(ToastKind::Error, e, cx),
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
    fn finish(&mut self, prepared: Prepared, name: Option<String>, cx: &mut Context<Self>) {
        let state = AppState::global(cx);
        let Some(store) = state.read(cx).store.clone() else {
            return;
        };
        let Prepared {
            release,
            source,
            icon,
            title,
            modrinth,
            github,
        } = prepared;
        let name = name
            .filter(|n| !n.trim().is_empty())
            .or(title)
            .unwrap_or_else(|| release.name.clone());
        let id = match store.create(&name, &release.minecraft, Some(release.loader.clone())) {
            Ok(id) => id,
            Err(e) => {
                toast::show(ToastKind::Error, e.to_string(), cx);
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

    /// Shows what an empty name field becomes: the made-up name, the pack's own, the instance's.
    fn sync_hints(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = match (self.mode, &self.prepared) {
            (Mode::Import, Some(prepared)) => prepared
                .title
                .clone()
                .unwrap_or_else(|| prepared.release.name.clone()),
            _ => self.auto_name(),
        };
        let pack = catalog::pack_title(self).unwrap_or_default();
        if self.hints.0 != name {
            self.hints.0 = name.clone();
            self.name
                .update(cx, |s, cx| s.set_placeholder(name, window, cx));
        }
        if self.hints.1 != pack {
            self.hints.1 = pack.clone();
            self.pack_name
                .update(cx, |s, cx| s.set_placeholder(pack, window, cx));
        }
    }

    fn nav_width(&self) -> f32 {
        if self.width < 920. {
            NAV_NARROW
        } else {
            NAV_WIDTH
        }
    }

    /// The width right of the side bar.
    pub(super) fn main_width(&self) -> f32 {
        self.width - self.nav_width()
    }

    fn render_nav(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let found = self.foreign.as_ref().map_or(0, Vec::len);
        let rows: Vec<AnyElement> = MODES
            .into_iter()
            .enumerate()
            .map(|(i, mode)| {
                let on = self.mode == mode;
                let badge = (mode == Mode::Import && found > 0).then(|| found.to_string());
                nav_row(("new-instance-mode", i), on, window, cx)
                    .h(px(50.))
                    .items_start()
                    .py(px(8.))
                    .gap(px(10.))
                    .child(div().pt(px(1.)).child(
                        icon(mode.icon(), if on { c.accent } else { c.muted }).size(px(16.)),
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().truncate().child(mode.title()))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(c.muted)
                                    .truncate()
                                    .child(mode.nav_hint()),
                            ),
                    )
                    .when_some(badge, |row, n| {
                        row.child(
                            div()
                                .flex_none()
                                .font_family(cx.theme().mono.clone())
                                .text_size(px(11.))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(c.accent)
                                .child(n),
                        )
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.show_mode(mode, window, cx)),
                    )
                    .into_any_element()
            })
            .collect();
        let selected = MODES.iter().position(|m| *m == self.mode);
        v_flex()
            .w(px(self.nav_width()))
            .flex_none()
            .h_full()
            .pt(px(18.))
            .px(px(10.))
            .pb(px(14.))
            .bg(c.panel)
            .border_r_1()
            .border_color(c.border)
            .child(
                v_flex()
                    .px(px(8.))
                    .pb(px(16.))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(16.))
                            .child(t!("new_instance.title").to_string()),
                    )
                    .child(
                        div()
                            .mt(px(3.))
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(t!("new_instance.subtitle").to_string()),
                    ),
            )
            .child(motion::highlighted(
                "new-instance-nav",
                v_flex().gap(px(2.)),
                rows,
                selected,
                |d| d.rounded(px(6.)).bg(c.sel),
                window,
                cx,
            ))
            .child(div().flex_1())
            .child(
                h_flex()
                    .mx(px(4.))
                    .p(px(12.))
                    .gap(px(10.))
                    .items_start()
                    .rounded(px(10.))
                    .border_1()
                    .border_dashed()
                    .border_color(c.border)
                    .child(icon(IconName::Upload, c.muted).size(px(16.)).flex_none())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .line_height(relative(1.45))
                                    .child(t!("new_instance.drop_anywhere").to_string()),
                            )
                            .child(chips([".mrpack", ".riven", ".zip"], cx)),
                    ),
            )
            .into_any_element()
    }

    fn render_head(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        h_flex()
            .flex_none()
            .items_start()
            .gap(px(12.))
            .px(px(24.))
            .pt(px(18.))
            .pb(px(14.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(18.))
                            .child(self.mode.title()),
                    )
                    .child(
                        div()
                            .mt(px(3.))
                            .text_color(c.muted)
                            .child(self.mode.subtitle()),
                    ),
            )
            .child(
                Button::new("new-instance-close")
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip(t!("common.close"))
                    .on_click(|_, _, cx| {
                        AppState::global(cx).update(cx, |s, cx| s.close_modal(cx))
                    }),
            )
            .into_any_element()
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let status: AnyElement = match &self.busy {
            Some(text) => h_flex()
                .gap(px(8.))
                .min_w_0()
                .text_color(c.muted)
                .child(motion::spinner(
                    "new-instance-busy",
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(div().min_w_0().truncate().child(text.clone()))
                .into_any_element(),
            None => div()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(c.muted)
                .child(self.summary(cx))
                .into_any_element(),
        };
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
        h_flex()
            .flex_none()
            .gap(px(12.))
            .px(px(24.))
            .py(px(14.))
            .border_t_1()
            .border_color(c.border)
            .bg(c.panel)
            .when(self.mode == Mode::Catalog, |row| {
                row.child(
                    h_flex()
                        .flex_none()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(t!("new_instance.name").to_string()),
                        )
                        .child(TextField::new(&self.pack_name).w(px(240.))),
                )
            })
            .child(div().flex_1().min_w_0().child(status))
            .child(cancel)
            .child(self.primary(cx))
            .into_any_element()
    }

    /// What the main button would make, in a line.
    fn summary(&self, cx: &App) -> String {
        match self.mode {
            Mode::Catalog => self.catalog_summary(),
            Mode::Scratch => self.scratch_summary(cx),
            Mode::Import => self.import_summary(),
        }
    }

    fn primary(&self, cx: &mut Context<Self>) -> Button {
        let busy = self.busy.is_some();
        let button = |id: &'static str, glyph: IconName, label: SharedString| {
            Button::new(id)
                .primary()
                .size(ButtonSize::Md)
                .icon(glyph)
                .label(label)
        };
        match self.mode {
            Mode::Catalog => button(
                "install-modpack",
                IconName::Plus,
                t!("new_instance.install").into(),
            )
            .disabled(busy || self.picked_version().is_none())
            .on_click(cx.listener(|this, _, _, cx| this.install_modrinth(cx))),
            Mode::Scratch => button("create", IconName::Plus, t!("new_instance.create").into())
                .disabled(busy || !self.can_create())
                .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
            Mode::Import => match (&self.prepared, self.foreign_picked.len()) {
                (Some(_), _) => button(
                    "install-pack",
                    IconName::Download,
                    t!("new_instance.install_pack").into(),
                )
                .disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(prepared) = this.prepared.take() {
                        let name = this.name.read(cx).value().trim().to_string();
                        this.finish(prepared, Some(name), cx);
                    }
                })),
                (None, n) => button(
                    "import-foreign",
                    IconName::Download,
                    if n > 0 {
                        t!("new_instance.import_n", n = n).into()
                    } else {
                        t!("new_instance.import_button").into()
                    },
                )
                .disabled(busy || n == 0)
                .on_click(cx.listener(|this, _, _, cx| this.import_foreign(cx))),
            },
        }
    }
}

impl Render for NewInstance {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let height = (f32::from(window.viewport_size().height) - 80.).clamp(420., HEIGHT);
        self.width = WIDTH.min(f32::from(window.viewport_size().width) - 32.);
        self.sync_hints(window, cx);
        let page = match self.mode {
            Mode::Catalog => self.render_catalog(cx),
            Mode::Scratch => self.render_scratch(cx),
            Mode::Import => self.render_import(window, cx),
        };
        h_flex()
            .id("new-instance")
            .h(px(height))
            .items_start()
            .rounded(px(12.))
            .overflow_hidden()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(c.accent.opacity(0.04)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                if let Some(path) = paths.paths().first() {
                    this.open_file(path.clone(), cx);
                }
            }))
            .child(self.render_nav(window, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.render_head(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(motion::enter(
                                ("new-instance-page", self.mode as usize),
                                v_flex().flex_1().min_h_0().child(page),
                                6.,
                                window,
                                cx,
                            )),
                    )
                    .child(self.render_footer(cx)),
            )
    }
}

pub fn open(window: &mut Window, cx: &mut App) {
    open_mode(Mode::Catalog, window, cx);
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
