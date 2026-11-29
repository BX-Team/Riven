use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use riven_format::{Loader, LoaderKind};
use rust_i18n::t;

use super::{InstanceSettings, files};
use crate::gui::common::labels;
use crate::gui::common::meta;
use crate::gui::common::pick;
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::common::time;
use crate::gui::widgets::dialog;
use crate::gui::widgets::tiles;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    self, Button, Dropdown, IconName, MenuItem, TextField, W_SEMIBOLD, h_flex, icon, v_flex,
};

/// Folders of the game folder the Overview opens, when they exist.
const FOLDERS: [&str; 5] = ["mods", "config", "saves", "screenshots", "logs"];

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

    /// The icon, name and version over the stats, folders and quick actions.
    fn render_hero(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let icon_path = AppState::global(cx).read(cx).icons.get(&self.id).cloned();
        let pack_icon = self.store.has_pack_icon(&self.id);
        let tile = tiles::instance_tile(&self.instance.name, icon_path.as_ref(), 72., 14., cx);
        let tile: AnyElement = if pack_icon {
            tile
        } else {
            div()
                .id("instance-icon-pick")
                .flex_none()
                .rounded(px(14.))
                .cursor_pointer()
                .hover(|d| d.opacity(0.85))
                .tooltip(moonglass::tooltip(
                    t!("instance_settings.icon_change").into(),
                ))
                .on_click(cx.listener(|this, _, window, cx| this.pick_icon(window, cx)))
                .child(tile)
                .into_any_element()
        };
        let chip = |text: String, accent: bool| {
            div()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(5.))
                .font_family(mono.clone())
                .text_size(px(11.))
                .map(|d| {
                    if accent {
                        d.bg(c.accent.opacity(0.16)).text_color(c.accent)
                    } else {
                        d.bg(c.sel).text_color(c.text2)
                    }
                })
                .child(text)
        };
        let versions: AnyElement = if self.from_pack {
            let pack = self
                .pack
                .as_ref()
                .map(|p| (p.state.version.clone(), p.channel.clone()));
            h_flex()
                .flex_wrap()
                .gap(px(6.))
                .child(chip(
                    format!("Minecraft {}", self.instance.minecraft),
                    false,
                ))
                .when_some(self.instance.loader.clone(), |row, l| {
                    row.child(chip(
                        format!("{} {}", labels::loader_display(l.kind), l.version),
                        false,
                    ))
                })
                .when_some(pack, |row, (version, channel)| {
                    let text = if channel.is_empty() {
                        t!("instance_settings.pack_chip", version = version).to_string()
                    } else {
                        t!(
                            "instance_settings.pack_chip_channel",
                            version = version,
                            channel = channel
                        )
                        .to_string()
                    };
                    row.child(chip(text, true))
                })
                .child(
                    div()
                        .ml(px(4.))
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(t!("instance_settings.set_by_pack").to_string()),
                )
                .into_any_element()
        } else {
            self.render_versions(cx)
        };
        crate::gui::settings::card(12., vec![], cx)
            .child(
                h_flex()
                    .gap(px(18.))
                    .px(px(20.))
                    .py(px(18.))
                    .child(tile)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(10.))
                            .child(dialog::field(
                                t!("new_instance.name").to_string(),
                                TextField::new(&self.name),
                                cx,
                            ))
                            .child(versions)
                            .when_some(self.version_error.clone(), |col, e| {
                                col.child(div().text_color(c.warn).child(e))
                            })
                            .when_some(self.icon_error.clone(), |col, e| {
                                col.child(div().text_color(c.warn).child(e))
                            }),
                    ),
            )
            .into_any_element()
    }

    /// Minecraft, the loader and its build, for an instance that is not a pack's.
    fn render_versions(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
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
        let has_icon = AppState::global(cx).read(cx).icons.contains_key(&self.id);
        let (store, id) = (self.store.clone(), self.id.clone());
        h_flex()
            .flex_wrap()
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
                .width(px(140.))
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
                        let _ =
                            pick_loader.update(cx, |this, cx| this.change_version(mc, kind, cx));
                    },
                )
                .width(px(130.)),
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
                    .width(px(140.))
                    .placeholder(build),
                )
            })
            .when(self.changing_version, |row| {
                row.child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(t!("instance_settings.looking_up").to_string()),
                )
            })
            .when(has_icon, |row| {
                row.child(
                    Button::new("instance-icon-clear")
                        .ghost()
                        .icon(IconName::Image)
                        .label(t!("new_instance.clear_icon"))
                        .on_click(move |_, _, cx| {
                            if let Err(e) = store.clear_icon(&id) {
                                tracing::warn!("{e}");
                            }
                            AppState::global(cx).update(cx, |s, cx| s.reload_instances(cx));
                        }),
                )
            })
            .into_any_element()
    }

    fn render_stats(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let instance = AppState::global(cx)
            .read(cx)
            .instance(&self.id)
            .cloned()
            .unwrap_or_else(|| self.instance.clone());
        let minutes = instance.play_seconds / 60;
        let played = match minutes {
            0 if instance.play_seconds == 0 => "—".to_string(),
            0 => t!("time.under_minute").into(),
            1..60 => t!("time.minutes", m = minutes).into(),
            // Past a hundred hours the minutes add nothing and no longer fit the tile.
            60..6000 => t!("time.hours_minutes", h = minutes / 60, m = minutes % 60).into(),
            _ => t!("instance_settings.stat_hours", h = minutes / 60).into(),
        };
        let last = instance
            .last_played
            .as_deref()
            .and_then(riven_launch::parse_rfc3339)
            .map(|secs| std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs));
        let files = &self.files;
        let mods = files.mods.map(|(on, own)| {
            let sub = match (self.from_pack, own) {
                (true, 0) => t!("instance_settings.stat_mods_pack").to_string(),
                (true, n) => t!("instance_settings.stat_mods_own", n = n).to_string(),
                (false, _) => String::new(),
            };
            (on.to_string(), sub)
        });
        let pending = || "…".to_string();
        let tiles = [
            (
                t!("instance_settings.stat_played").to_string(),
                played,
                String::new(),
            ),
            (
                t!("instance_settings.stat_last").to_string(),
                last.map(time::ago)
                    .unwrap_or_else(|| t!("instance_settings.never_played").into()),
                String::new(),
            ),
            (
                t!("instance_settings.stat_mods").to_string(),
                mods.as_ref().map_or_else(pending, |m| m.0.clone()),
                mods.map(|m| m.1).unwrap_or_default(),
            ),
            (
                t!("instance_settings.stat_disk").to_string(),
                files.total.map_or_else(pending, labels::human_size),
                files
                    .size(files::Folder::Worlds)
                    .filter(|n| *n > 0)
                    .map(|n| {
                        t!(
                            "instance_settings.stat_worlds",
                            size = labels::human_size(n)
                        )
                        .to_string()
                    })
                    .unwrap_or_default(),
            ),
        ];
        div()
            .grid()
            .grid_cols(4)
            .gap(px(10.))
            .children(tiles.into_iter().map(|(k, v, sub)| {
                crate::gui::settings::card(12., vec![], cx)
                    .px(px(14.))
                    .py(px(12.))
                    .child(div().text_size(px(12.)).text_color(c.muted).child(k))
                    .child(
                        div()
                            .mt(px(4.))
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(v),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .min_h(px(16.))
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .truncate()
                            .child(sub),
                    )
            }))
            .into_any_element()
    }

    fn render_folders(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let game = self.store.game_dir(&self.id);
        let mut folders: Vec<(String, std::path::PathBuf, bool)> = vec![(
            t!("instance_settings.folder_instance").into(),
            game.clone(),
            false,
        )];
        folders.extend(
            FOLDERS
                .iter()
                .map(|f| (f.to_string(), game.join(f), true))
                .filter(|(_, p, _)| p.is_dir()),
        );
        crate::gui::settings::section(
            t!("instance.open_folder").to_string(),
            h_flex()
                .flex_wrap()
                .gap(px(6.))
                .children(
                    folders
                        .into_iter()
                        .enumerate()
                        .map(|(i, (label, path, code))| {
                            Button::new(("instance-folder", i))
                                .outline()
                                .icon(IconName::Folder)
                                .label(label)
                                .when(code, |b| b.font_family(mono.clone()))
                                .text_color(c.text)
                                .on_click(move |_, _, cx| {
                                    let _ = std::fs::create_dir_all(&path);
                                    cx.open_with_system(&path);
                                })
                        }),
                ),
            cx,
        )
    }

    fn render_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let id = self.id.clone();
        let action = |key: &'static str,
                      icon_name: IconName,
                      title: String,
                      hint: String,
                      tail: Option<String>| {
            h_flex()
                .id(key)
                .gap(px(12.))
                .px(px(14.))
                .py(px(12.))
                .rounded(px(12.))
                .border_1()
                .border_color(crate::gui::settings::edge(cx))
                .bg(crate::gui::settings::card_bg(cx))
                .cursor_pointer()
                .hover(|d| d.bg(c.row))
                .child(
                    div()
                        .size(px(34.))
                        .flex_none()
                        .rounded(px(9.))
                        .bg(c.sel)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(icon_name, c.text2).size(px(16.))),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(W_SEMIBOLD).child(title))
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(hint),
                        ),
                )
                .when_some(tail, |row, tail| {
                    row.child(div().text_size(px(12.)).text_color(c.accent).child(tail))
                })
        };
        crate::gui::settings::section(
            t!("instance_settings.actions").to_string(),
            div()
                .grid()
                .grid_cols(2)
                .gap(px(10.))
                .child(
                    action(
                        "instance-action-export",
                        IconName::Upload,
                        t!("instance_settings.export_title").into(),
                        t!("instance_settings.export_action_hint").into(),
                        Some(t!("instance_settings.open_page").into()),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.show(super::Page::Export, cx))),
                )
                .child(
                    action(
                        "instance-action-duplicate",
                        IconName::Copy,
                        t!("instance.duplicate").into(),
                        t!("instance_settings.duplicate_hint").into(),
                        None,
                    )
                    .on_click(move |_, _, cx| {
                        AppState::global(cx).update(cx, |s, cx| {
                            s.close_modal(cx);
                            s.duplicate_instance(&id, cx)
                        })
                    }),
                ),
            cx,
        )
    }

    pub(super) fn render_overview(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .gap(px(16.))
            .child(self.render_hero(cx))
            .child(self.render_stats(cx))
            .child(self.render_folders(cx))
            .child(self.render_actions(cx))
            .into_any_element()
    }
}
