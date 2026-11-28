use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, Context, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use riven_format::{Loader, LoaderKind};
use rust_i18n::t;

use super::InstanceSettings;
use crate::gui::common::labels;
use crate::gui::common::meta;
use crate::gui::common::pick;
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::widgets::tiles;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    self, Button, Dropdown, IconName, MenuItem, Section, TextField, h_flex, setting_row,
};

const LOADERS: [Option<LoaderKind>; 5] = [
    None,
    Some(LoaderKind::NeoForge),
    Some(LoaderKind::Fabric),
    Some(LoaderKind::Quilt),
    Some(LoaderKind::Forge),
];

impl InstanceSettings {
    pub(super) fn load_builds(&mut self, cx: &mut Context<Self>) {
        self.builds.clear();
        let Some(loader) = self.instance.loader.clone() else {
            return;
        };
        let minecraft = self.instance.minecraft.clone();
        cx.spawn(async move |this, cx| {
            let builds = runtime::spawn(async move {
                meta::game_meta()
                    .loader_versions(loader.kind, &minecraft)
                    .await
            })
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.builds = builds.into_iter().map(Into::into).collect();
                cx.notify();
            });
        })
        .detach();
    }

    /// Replaces the instance's icon with a picked image, or removes it.
    fn pick_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (store, id) = (self.store.clone(), self.id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let paths = pick::files(t!("pick.images"), pick::IMAGES, false).await;
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let saved = runtime::blocking(move || {
                let png = std::fs::read(&path)
                    .ok()
                    .and_then(|b| crate::gui::instance::mods::instance_icon(&b))
                    .ok_or_else(|| t!("new_instance.bad_icon").to_string())?;
                store.set_icon(&id, &png).map_err(|e| e.to_string())
            })
            .await
            .unwrap_or_else(|_| Err("cancelled".into()));
            let _ = this.update(cx, |this, cx| {
                this.icon_error = saved.as_ref().err().map(|e| e.clone().into());
                cx.notify();
                if saved.is_ok() {
                    AppState::global(cx).update(cx, |s, cx| s.reload_instances(cx));
                }
            });
        })
        .detach();
    }

    pub(super) fn load_releases(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let releases = runtime::spawn(async { meta::game_meta().minecraft_releases().await })
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.releases = releases.into_iter().map(Into::into).collect();
                cx.notify();
            });
        })
        .detach();
    }

    /// Switches Minecraft or the loader, looking up the loader's newest build for that version.
    fn change_version(
        &mut self,
        minecraft: String,
        loader: Option<LoaderKind>,
        cx: &mut Context<Self>,
    ) {
        self.changing_version = true;
        self.version_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mc = minecraft.clone();
            let found = runtime::spawn(async move {
                match loader {
                    Some(kind) => meta::game_meta()
                        .loader_version(kind, &mc)
                        .await
                        .map(|version| Some(Loader { kind, version }))
                        .map_err(|e| e.to_string()),
                    None => Ok(None),
                }
            })
            .await
            .unwrap_or_else(|_| Err("cancelled".into()));
            let _ = this.update(cx, |this, cx| {
                this.changing_version = false;
                match found {
                    Ok(loader) => {
                        this.instance.minecraft = minecraft;
                        this.instance.loader = loader;
                        this.save(cx);
                        this.load_builds(cx);
                    }
                    Err(e) => {
                        this.version_error = Some(e.into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn render_general(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let played = AppState::global(cx)
            .read(cx)
            .instance(&self.id)
            .and_then(labels::played);
        let version: AnyElement = if self.from_pack {
            div()
                .text_color(c.muted)
                .child(format!(
                    "{} · {}",
                    labels::loader_label(&self.instance),
                    t!("instance_settings.set_by_pack")
                ))
                .into_any_element()
        } else {
            let loader = LOADERS
                .iter()
                .position(|l| *l == self.instance.loader.as_ref().map(|l| l.kind))
                .unwrap_or(0);
            let versions = self
                .releases
                .iter()
                .map(|r| MenuItem::new(r.clone(), r.clone()))
                .collect();
            let loaders = LOADERS
                .iter()
                .enumerate()
                .map(|(i, l)| MenuItem::new(i.to_string(), labels::loader_or_vanilla(*l)))
                .collect();
            let pick_mc = cx.entity().downgrade();
            let pick_loader = pick_mc.clone();
            let pick_build = pick_mc.clone();
            let builds: Vec<MenuItem> = self
                .builds
                .iter()
                .map(|b| MenuItem::new(b.clone(), b.clone()))
                .collect();
            let build = self.instance.loader.as_ref().map(|l| l.version.clone());
            let current_loader = self.instance.loader.as_ref().map(|l| l.kind);
            let current_mc = self.instance.minecraft.clone();
            h_flex()
                .gap(px(8.))
                .child(
                    Dropdown::new(
                        "instance-minecraft",
                        versions,
                        Some(self.instance.minecraft.clone().into()),
                        move |v, _, cx| {
                            let _ = pick_mc.update(cx, |this, cx| {
                                this.change_version(v.to_string(), current_loader, cx)
                            });
                        },
                    )
                    .width(px(150.))
                    .placeholder(self.instance.minecraft.clone())
                    .searchable(&self.search),
                )
                .child(
                    Dropdown::new(
                        "instance-loader",
                        loaders,
                        Some(loader.to_string().into()),
                        move |v, _, cx| {
                            let kind = LOADERS[v.parse().unwrap_or(0)];
                            let mc = current_mc.clone();
                            let _ = pick_loader
                                .update(cx, |this, cx| this.change_version(mc, kind, cx));
                        },
                    )
                    .width(px(150.)),
                )
                .when_some(build, |row, build| {
                    row.child(
                        Dropdown::new(
                            "instance-loader-build",
                            builds,
                            Some(build.clone().into()),
                            move |v, _, cx| {
                                let _ = pick_build.update(cx, |this, cx| {
                                    if let Some(loader) = &mut this.instance.loader {
                                        loader.version = v.to_string();
                                        this.save(cx);
                                    }
                                });
                            },
                        )
                        .width(px(150.))
                        .placeholder(build),
                    )
                })
                .into_any_element()
        };
        let loader_hint = match (&self.instance.loader, self.changing_version) {
            (_, true) => Some(t!("instance_settings.looking_up").into()),
            (Some(_), false) if !self.from_pack => Some(t!("instance_settings.loader_pick").into()),
            _ => None,
        };
        let icon_path = AppState::global(cx).read(cx).icons.get(&self.id).cloned();
        let has_icon = icon_path.is_some();
        let pack_icon = self.store.has_pack_icon(&self.id);
        let icon_row = h_flex()
            .gap(px(10.))
            .child(tiles::instance_tile(
                &self.instance.name,
                icon_path.as_ref(),
                40.,
                8.,
                cx,
            ))
            .when(pack_icon, |row| {
                row.child(
                    div()
                        .text_color(c.muted)
                        .child(t!("instance_settings.icon_from_pack").to_string()),
                )
            })
            .when(!pack_icon, |row| {
                row.child(
                    Button::new("instance-icon-pick")
                        .icon(IconName::Image)
                        .label(t!("instance_settings.icon_change"))
                        .on_click(cx.listener(|this, _, window, cx| this.pick_icon(window, cx))),
                )
            })
            .when(has_icon && !pack_icon, |row| {
                let (store, id) = (self.store.clone(), self.id.clone());
                row.child(
                    Button::new("instance-icon-clear")
                        .ghost()
                        .icon(IconName::Close)
                        .tooltip(t!("new_instance.clear_icon"))
                        .on_click(move |_, _, cx| {
                            if let Err(e) = store.clear_icon(&id) {
                                tracing::warn!("{e}");
                            }
                            AppState::global(cx).update(cx, |s, cx| s.reload_instances(cx));
                        }),
                )
            });
        let id = self.id.clone();
        let dir = self.store.dir(&self.id);
        Section::new()
            .row(setting_row(
                t!("new_instance.name").to_string(),
                None,
                TextField::new(&self.name).w(px(308.)),
                cx,
            ))
            .row(
                setting_row(
                    t!("instance_settings.version").to_string(),
                    loader_hint,
                    version,
                    cx,
                )
                .when_some(self.version_error.clone(), |row, e| {
                    row.child(div().text_color(c.warn).child(e))
                }),
            )
            .row(
                setting_row(t!("new_instance.icon").to_string(), None, icon_row, cx)
                    .when_some(self.icon_error.clone(), |row, e| {
                        row.child(div().text_color(c.warn).child(e))
                    }),
            )
            .row(setting_row(
                t!("instance_settings.played").to_string(),
                None,
                div().text_color(c.text2).child(
                    played.unwrap_or_else(|| t!("instance_settings.never_played").to_string()),
                ),
                cx,
            ))
            .row(
                h_flex()
                    .gap(px(8.))
                    .px(px(18.))
                    .py(px(14.))
                    .child(
                        Button::new("instance-open-folder")
                            .icon(IconName::Folder)
                            .label(t!("instance.open_folder"))
                            .on_click(move |_, _, cx| cx.open_with_system(&dir)),
                    )
                    .child({
                        let id = id.clone();
                        Button::new("instance-duplicate")
                            .icon(IconName::Copy)
                            .label(t!("instance.duplicate"))
                            .on_click(move |_, _, cx| {
                                AppState::global(cx)
                                    .update(cx, |s, cx| s.duplicate_instance(&id, cx))
                            })
                    }),
            )
            .into_any_element()
    }
}
