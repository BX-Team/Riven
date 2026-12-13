use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, img, px, relative,
};
use riven_format::{Loader, LoaderKind};
use riven_launch::LaunchError;
use riven_launch::instances::own::Workbench;
use riven_resolve::ResolveError;
use rust_i18n::t;
use tokio::sync::mpsc;

use super::{LOADERS, NewInstance, card, heading};
use crate::gui::common::assets;
use crate::gui::common::labels::{loader_display, loader_or_vanilla};
use crate::gui::common::meta::game_meta;
use crate::gui::common::pick;
use crate::gui::common::runtime;
use crate::gui::common::state::{AppState, Route, in_main_window};
use crate::gui::instance::mods;
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::{self, ToastKind};
use moonglass::{Button, Checkbox, Dropdown, MenuItem, TextField, h_flex, icon, v_flex};

/// A set of popular mods offered right after creating an empty instance.
struct Kit {
    key: &'static str,
    /// Modrinth slugs with the names the hint shows.
    projects: &'static [(&'static str, &'static str)],
    loaders: &'static [LoaderKind],
}

const KITS: [Kit; 5] = [
    Kit {
        key: "optimization",
        projects: &[("sodium", "Sodium"), ("lithium", "Lithium")],
        loaders: &[LoaderKind::Fabric, LoaderKind::Quilt, LoaderKind::NeoForge],
    },
    Kit {
        key: "shaders",
        projects: &[("iris", "Iris")],
        loaders: &[LoaderKind::Fabric, LoaderKind::Quilt, LoaderKind::NeoForge],
    },
    Kit {
        key: "mod_list",
        projects: &[("modmenu", "Mod Menu")],
        loaders: &[LoaderKind::Fabric, LoaderKind::Quilt],
    },
    Kit {
        key: "recipes",
        projects: &[("jei", "JEI")],
        loaders: &[LoaderKind::NeoForge, LoaderKind::Forge],
    },
    Kit {
        key: "minimap",
        projects: &[("xaeros-minimap", "Xaero's Minimap")],
        loaders: &[
            LoaderKind::Fabric,
            LoaderKind::Quilt,
            LoaderKind::NeoForge,
            LoaderKind::Forge,
        ],
    },
];

fn kit_label(key: &str) -> SharedString {
    match key {
        "optimization" => t!("new_instance.kit_optimization"),
        "shaders" => t!("new_instance.kit_shaders"),
        "mod_list" => t!("new_instance.kit_mod_list"),
        "recipes" => t!("new_instance.kit_recipes"),
        _ => t!("new_instance.kit_minimap"),
    }
    .into()
}

fn loader_hint(kind: Option<LoaderKind>) -> SharedString {
    match kind {
        None => t!("new_instance.hint_vanilla"),
        Some(LoaderKind::Fabric) => t!("new_instance.hint_fabric"),
        Some(LoaderKind::NeoForge) => t!("new_instance.hint_neoforge"),
        Some(LoaderKind::Forge) => t!("new_instance.hint_forge"),
        Some(LoaderKind::Quilt) => t!("new_instance.hint_quilt"),
    }
    .into()
}

/// The group a release sits in: `1.21.4` → `1.21.x`, `26.2` → `26.x`.
fn group_of(version: &str) -> String {
    let mut parts = version.split('.');
    match (parts.next(), parts.next()) {
        (Some("1"), Some(minor)) => format!("1.{minor}.x"),
        (Some(major), _) => format!("{major}.x"),
        _ => version.to_owned(),
    }
}

impl NewInstance {
    /// Learns which game versions each loader has builds for, to mark the rest.
    pub(super) fn load_loader_games(&mut self, cx: &mut Context<Self>) {
        for kind in LOADERS.into_iter().flatten() {
            cx.spawn(async move |this, cx| {
                let games = runtime::spawn(async move { game_meta().loader_games(kind).await })
                    .await
                    .ok()
                    .and_then(Result::ok);
                if let Some(games) = games {
                    let _ = this.update(cx, |this, cx| {
                        this.loader_games.insert(kind, games.into_iter().collect());
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    /// Looks up the builds of the chosen loader for the chosen Minecraft.
    pub(super) fn load_loader_versions(&mut self, cx: &mut Context<Self>) {
        self.loader_serial += 1;
        self.loader_versions.clear();
        self.loader_version = None;
        self.loader_recommended = None;
        let (Some(kind), Some(minecraft)) = (LOADERS[self.loader], self.minecraft.clone()) else {
            self.loader_loading = false;
            cx.notify();
            return;
        };
        self.loader_loading = true;
        let serial = self.loader_serial;
        cx.spawn(async move |this, cx| {
            let found = runtime::spawn(async move {
                let meta = game_meta();
                let all = meta.loader_versions(kind, &minecraft).await?;
                let recommended = meta.loader_version(kind, &minecraft).await.ok();
                Ok::<_, riven_sources::Error>((all, recommended))
            })
            .await
            .ok()
            .and_then(Result::ok);
            let _ = this.update(cx, |this, cx| {
                if this.loader_serial != serial {
                    return;
                }
                this.loader_loading = false;
                if let Some((all, recommended)) = found {
                    this.loader_recommended = recommended.clone().map(Into::into);
                    this.loader_version =
                        recommended.or_else(|| all.first().cloned()).map(Into::into);
                    this.loader_versions = all.into_iter().map(Into::into).collect();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether `loader` runs `minecraft`; unknown until its list arrives, and then assumed.
    fn supports(&self, loader: Option<LoaderKind>, minecraft: &str) -> bool {
        match loader {
            None => true,
            Some(kind) => self
                .loader_games
                .get(&kind)
                .is_none_or(|games| games.contains(minecraft)),
        }
    }

    pub(super) fn can_create(&self) -> bool {
        self.minecraft
            .as_ref()
            .is_some_and(|mc| self.supports(LOADERS[self.loader], mc))
    }

    /// The name made from the loader and the game version, shown until one is typed.
    pub(super) fn auto_name(&self) -> String {
        let minecraft = self.minecraft.clone().unwrap_or_default();
        match LOADERS[self.loader] {
            Some(kind) => format!("{} {minecraft}", loader_display(kind)),
            None => format!("Minecraft {minecraft}"),
        }
    }

    fn custom_name(&self, cx: &App) -> String {
        let typed = self.name.read(cx).value().trim().to_string();
        if typed.is_empty() {
            self.auto_name()
        } else {
            typed
        }
    }

    fn picked_kits(&self) -> Vec<&'static Kit> {
        let Some(kind) = LOADERS[self.loader] else {
            return Vec::new();
        };
        KITS.iter()
            .filter(|k| k.loaders.contains(&kind) && self.kits.contains(k.key))
            .collect()
    }

    fn loader_line(&self) -> String {
        match (LOADERS[self.loader], &self.loader_version) {
            (Some(kind), Some(v)) => format!("{} {v}", loader_display(kind)),
            (kind, _) => loader_or_vanilla(kind).to_string(),
        }
    }

    pub(super) fn scratch_summary(&self, _: &App) -> String {
        let mut parts = vec![
            format!("Minecraft {}", self.minecraft.clone().unwrap_or_default()),
            self.loader_line(),
        ];
        let kits = self.picked_kits().len();
        if kits > 0 {
            parts.push(t!("new_instance.kits_n", n = kits).to_string());
        }
        parts.join(" · ")
    }

    fn pick_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let paths = pick::files(t!("pick.images"), pick::IMAGES, false).await;
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let made = runtime::blocking(move || {
                let png = std::fs::read(&path)
                    .ok()
                    .and_then(|b| mods::instance_icon(&b))?;
                let dir = mods::cache_dir()?.join("icons");
                std::fs::create_dir_all(&dir).ok()?;
                let preview = dir.join(format!("new-{}.png", png.len()));
                std::fs::write(&preview, &png).ok()?;
                Some((preview, png))
            })
            .await
            .ok()
            .flatten();
            let _ = this.update(cx, |this, cx| {
                match made {
                    Some(icon) => this.icon = Some(icon),
                    None => toast::show(ToastKind::Error, t!("new_instance.bad_icon"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Creates an empty instance of the chosen version and loader build, then adds the picked mod sets.
    pub(super) fn create(&mut self, cx: &mut Context<Self>) {
        let Some(minecraft) = self.minecraft.clone() else {
            toast::show(ToastKind::Error, t!("new_instance.pick_version"), cx);
            cx.notify();
            return;
        };
        let Some(store) = AppState::global(cx).read(cx).store.clone() else {
            return;
        };
        let kind = LOADERS[self.loader];
        let name = self.custom_name(cx);
        let picked = self.loader_version.as_ref().map(ToString::to_string);
        let icon = self.icon.as_ref().map(|(_, png)| png.clone());
        let minecraft = minecraft.to_string();
        let projects: Vec<(&'static str, &'static str)> = self
            .picked_kits()
            .into_iter()
            .flat_map(|k| k.projects.iter().copied())
            .collect();
        let (tx, rx) = mpsc::unbounded_channel();
        self.run(
            t!("new_instance.creating").into(),
            async move {
                let loader = match kind {
                    Some(kind) => Some(Loader {
                        kind,
                        version: match picked {
                            Some(v) => v,
                            None => game_meta()
                                .loader_version(kind, &minecraft)
                                .await
                                .map_err(|e| e.to_string())?,
                        },
                    }),
                    None => None,
                };
                let id = store
                    .create(&name, &minecraft, loader)
                    .map_err(|e| e.to_string())?;
                if let Some(png) = icon {
                    store.set_icon(&id, &png).map_err(|e| e.to_string())?;
                }
                let mut failed = Vec::new();
                for (slug, title) in projects {
                    let _ = tx.send(t!("new_instance.adding", name = title).into());
                    let added = async {
                        let bench = Workbench::open(&store, &id).await?;
                        let plan = bench.add(slug).await?;
                        bench.apply(&plan).await?;
                        Ok::<_, LaunchError>(())
                    }
                    .await;
                    match added {
                        Ok(()) | Err(LaunchError::Resolve(ResolveError::AlreadyPresent { .. })) => {
                        }
                        Err(e) => {
                            tracing::warn!("cannot add {slug} to a new instance: {e}");
                            failed.push(title);
                        }
                    }
                }
                Ok((id, failed))
            },
            Some(rx),
            |_, (id, failed), cx| {
                if !failed.is_empty() {
                    moonglass::toast::show(
                        moonglass::toast::ToastKind::Error,
                        t!("new_instance.kits_failed", names = failed.join(", ")).to_string(),
                        cx,
                    );
                }
                AppState::global(cx).update(cx, |s, cx| {
                    s.reload_instances(cx);
                    s.navigate(Route::Instance(id), cx);
                });
                in_main_window(cx, moonglass::dialog::close);
            },
            cx,
        );
    }

    /// The aside's width: narrower as the window gets small.
    fn aside_width(&self) -> f32 {
        match self.main_width() {
            m if m < 700. => 240.,
            m if m < 780. => 264.,
            _ => 300.,
        }
    }

    /// The width the loader cards and the version grid have.
    fn left_width(&self) -> f32 {
        self.main_width() - self.aside_width() - 44.
    }

    /// The loaders as cards with a line on what each is for; three to a row when five do not fit.
    fn render_loaders(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let five = (self.left_width() - 4. * 8.) / 5. >= 84.;
        let cards = LOADERS.iter().enumerate().map(|(i, kind)| {
            let on = i == self.loader;
            v_flex()
                .id(("loader-card", i))
                .min_w_0()
                .min_h(px(76.))
                .p(px(10.))
                .gap(px(4.))
                .rounded(px(10.))
                .border_1()
                .cursor_pointer()
                .map(|d| {
                    if on {
                        d.border_color(c.accent).bg(c.accent.opacity(0.1))
                    } else {
                        d.border_color(c.border).bg(c.bg).hover(|s| s.bg(c.row))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.loader != i {
                        this.loader = i;
                        this.load_loader_versions(cx);
                    }
                }))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(loader_or_vanilla(*kind)),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c.muted)
                        .line_height(relative(1.35))
                        .child(loader_hint(*kind)),
                )
        });
        div()
            .grid()
            .grid_cols(if five { 5 } else { 3 })
            .gap(px(8.))
            .children(cards)
            .into_any_element()
    }

    /// The loader build, always in its place: it only greys out while loading or without a loader.
    fn render_loader_version(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let kind = LOADERS[self.loader];
        let recommended = self.loader_recommended.clone();
        let items = self
            .loader_versions
            .iter()
            .map(|v| {
                let label = if recommended.as_ref() == Some(v) {
                    t!("new_instance.recommended_build", version = v).to_string()
                } else {
                    v.to_string()
                };
                MenuItem::new(v.clone(), label)
            })
            .collect();
        let placeholder = match kind {
            None => t!("new_instance.no_loader_needed"),
            Some(_) if self.loader_loading => t!("new_instance.loading"),
            Some(kind) => t!("new_instance.no_builds", loader = loader_display(kind)),
        };
        let label = match kind {
            Some(kind) => t!("new_instance.loader_build", loader = loader_display(kind)),
            None => t!("new_instance.loader_build_any"),
        };
        let view = cx.entity().downgrade();
        let control = Dropdown::new(
            "loader-build",
            items,
            self.loader_version.clone(),
            move |v, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.loader_version = Some(v);
                    cx.notify();
                });
            },
        )
        .placeholder(placeholder)
        .disabled(self.loader_versions.is_empty())
        .searchable(&self.loader_search)
        .width(px(280f32.min(self.left_width() - 130.)));
        h_flex()
            .gap(px(10.))
            .child(
                div()
                    .w(px(120.))
                    .flex_none()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .child(label.to_string()),
            )
            .child(control)
            .into_any_element()
    }

    /// Every release, grouped by major version, in as many columns as fit.
    fn render_games(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        if self.releases.is_empty() {
            return div()
                .text_color(c.muted)
                .child(t!("new_instance.loading").to_string())
                .into_any_element();
        }
        let mut groups: Vec<(String, Vec<SharedString>)> = Vec::new();
        for release in &self.releases {
            let group = group_of(release);
            match groups.last_mut() {
                Some((name, items)) if *name == group => items.push(release.clone()),
                _ => groups.push((group, vec![release.clone()])),
            }
        }
        let columns = ((self.left_width() + 6.) / 78.).floor().clamp(3., 8.) as u16;
        let kind = LOADERS[self.loader];
        let newest = self.releases.first().cloned();
        let sections = groups.into_iter().enumerate().map(|(g, (name, items))| {
            let cells = items.into_iter().enumerate().map(|(i, version)| {
                let on = self.minecraft.as_ref() == Some(&version);
                let fits = self.supports(kind, &version);
                let tag: Option<(SharedString, gpui::Hsla)> = if !fits {
                    kind.map(|k| {
                        (
                            t!("new_instance.no_loader", loader = loader_display(k)).into(),
                            c.muted,
                        )
                    })
                } else if newest.as_ref() == Some(&version) {
                    Some((t!("new_instance.latest").into(), c.accent))
                } else {
                    None
                };
                let picked = version.clone();
                v_flex()
                    .id(SharedString::from(format!("mc-{g}-{i}")))
                    .h(px(44.))
                    .min_w_0()
                    .px(px(4.))
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .border_1()
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.border_color(c.accent).bg(c.accent.opacity(0.1))
                        } else {
                            d.border_color(c.border).bg(c.bg).hover(|s| s.bg(c.row))
                        }
                    })
                    .when(!fits, |d| d.opacity(0.45))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.minecraft.as_ref() != Some(&picked) {
                            this.minecraft = Some(picked.clone());
                            this.load_loader_versions(cx);
                        }
                    }))
                    .child(
                        div()
                            .max_w_full()
                            .whitespace_nowrap()
                            .truncate()
                            .font_family(cx.theme().mono.clone())
                            .when(!fits, |d| d.line_through())
                            .child(version),
                    )
                    .when_some(tag, |d, (text, color)| {
                        d.child(
                            div()
                                .max_w_full()
                                .truncate()
                                .text_size(px(10.))
                                .text_color(color)
                                .child(text),
                        )
                    })
            });
            v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .font_family(cx.theme().mono.clone())
                        .text_size(px(10.))
                        .text_color(c.muted)
                        .child(name.to_uppercase()),
                )
                .child(div().grid().grid_cols(columns).gap(px(6.)).children(cells))
        });
        v_flex().gap(px(12.)).children(sections).into_any_element()
    }

    /// A warning when the picked loader has no build for the picked game version.
    fn render_bad_combo(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = cx.theme().colors;
        let kind = LOADERS[self.loader]?;
        let mc = self
            .minecraft
            .as_ref()
            .filter(|mc| !self.supports(Some(kind), mc))?;
        Some(
            div()
                .px(px(11.))
                .py(px(9.))
                .rounded(px(8.))
                .bg(c.warn.opacity(0.12))
                .text_color(c.warn)
                .text_size(px(12.))
                .child(
                    t!(
                        "new_instance.bad_combo",
                        loader = loader_display(kind),
                        minecraft = mc
                    )
                    .to_string(),
                )
                .into_any_element(),
        )
    }

    fn render_aside(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let kind = LOADERS[self.loader];
        let tile: AnyElement = match &self.icon {
            Some((path, _)) => img(path.clone())
                .size(px(52.))
                .rounded(px(12.))
                .into_any_element(),
            None => div()
                .size(px(52.))
                .rounded(px(12.))
                .border_1()
                .border_dashed()
                .border_color(c.muted)
                .bg(c.panel)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(assets::loader_icon(kind), c.muted).size(px(22.)))
                .into_any_element(),
        };
        let summary = card(cx)
            .gap(px(12.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(
                        div()
                            .id("pick-icon")
                            .flex_none()
                            .cursor_pointer()
                            .rounded(px(12.))
                            .hover(|s| s.opacity(0.85))
                            .tooltip(moonglass::tooltip(t!("new_instance.pick_icon").into()))
                            .on_click(cx.listener(|this, _, window, cx| this.pick_icon(window, cx)))
                            .child(tile),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(14.))
                                    .truncate()
                                    .child(format!(
                                        "Minecraft {}",
                                        self.minecraft.clone().unwrap_or_default()
                                    )),
                            )
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .truncate()
                                    .child(self.loader_line()),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(5.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(t!("new_instance.name").to_string()),
                    )
                    .child(TextField::new(&self.name)),
            )
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .child(t!("new_instance.icon_hint").to_string()),
                    )
                    .when(self.icon.is_some(), |row| {
                        row.child(
                            Button::new("clear-icon")
                                .ghost()
                                .label(t!("new_instance.clear_icon"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.icon = None;
                                    cx.notify();
                                })),
                        )
                    }),
            );
        let extra: AnyElement = match kind {
            Some(kind) => {
                let rows = KITS.iter().enumerate().map(|(i, kit)| {
                    let fits = kit.loaders.contains(&kind);
                    let on = fits && self.kits.contains(kit.key);
                    let names = kit
                        .projects
                        .iter()
                        .map(|(_, name)| *name)
                        .collect::<Vec<_>>()
                        .join(", ");
                    let hint = if fits {
                        names.clone()
                    } else {
                        t!(
                            "new_instance.kit_unavailable",
                            loader = loader_display(kind)
                        )
                        .to_string()
                    };
                    let key = kit.key;
                    h_flex()
                        .id(("kit-row", i))
                        .gap(px(8.))
                        .px(px(12.))
                        .h(px(34.))
                        .when(i > 0, |r| r.border_t_1().border_color(c.border))
                        .tooltip(moonglass::tooltip(names.into()))
                        .child(
                            div().flex_none().child(
                                Checkbox::new(("kit", i), on)
                                    .disabled(!fits)
                                    .label(kit_label(key))
                                    .on_change(cx.listener(move |this, on: &bool, _, cx| {
                                        if *on {
                                            this.kits.insert(key);
                                        } else {
                                            this.kits.remove(key);
                                        }
                                        cx.notify();
                                    })),
                            ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_right()
                                .text_size(px(11.))
                                .text_color(c.muted)
                                .child(hint),
                        )
                });
                v_flex()
                    .gap(px(8.))
                    .child(heading(t!("new_instance.kits").into(), cx))
                    .child(
                        v_flex()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(c.border)
                            .bg(c.bg)
                            .children(rows),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .line_height(relative(1.45))
                            .child(t!("new_instance.kits_about").to_string()),
                    )
                    .into_any_element()
            }
            None => div()
                .text_size(px(12.))
                .text_color(c.muted)
                .line_height(relative(1.5))
                .child(t!("new_instance.vanilla_about").to_string())
                .into_any_element(),
        };
        v_flex()
            .id("scratch-aside")
            .w(px(self.aside_width()))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .px(px(20.))
            .py(px(16.))
            .gap(px(16.))
            .border_l_1()
            .border_color(c.border)
            .child(summary)
            .child(extra)
            .into_any_element()
    }

    pub(super) fn render_scratch(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let left = v_flex()
            .id("scratch-main")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .pl(px(24.))
            .pr(px(20.))
            .pt(px(16.))
            .pb(px(20.))
            .gap(px(18.))
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(heading(t!("new_instance.loader").into(), cx))
                    .child(self.render_loaders(cx))
                    .child(div().mt(px(2.)).child(self.render_loader_version(cx))),
            )
            .child(
                v_flex()
                    .gap(px(10.))
                    .child(heading(t!("new_instance.minecraft_version").into(), cx))
                    .children(self.render_bad_combo(cx))
                    .child(self.render_games(cx)),
            );
        h_flex()
            .flex_1()
            .min_h_0()
            .items_start()
            .border_t_1()
            .border_color(c.border)
            .child(left)
            .child(self.render_aside(cx))
            .into_any_element()
    }
}
