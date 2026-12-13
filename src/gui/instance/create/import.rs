use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use riven_format::Release;
use riven_launch::LaunchError;
use riven_launch::import::launchers::{self, Carry, Foreign};
use riven_sync::update::{self};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::{
    Mode, NewInstance, Prepared, card, chips, fetch_icon_png, heading, import_stage, packs_dir,
    prepare_mrpack,
};
use crate::gui::common::labels::loader_display;
use crate::gui::common::pick;
use crate::gui::common::state::{AppState, Route, in_main_window};
use crate::gui::instance::mods;
use crate::gui::widgets::help;
use crate::gui::widgets::modrinth::logo;
use crate::gui::widgets::tiles;
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::{self, ToastKind};
use moonglass::{
    Button, Checkbox, IconName, Switch, TextField, Tone, chip, h_flex, icon, motion, v_flex,
};

/// Copies a picked `.riven` next to converted packs, so the instance keeps working once the original is gone.
fn keep_archive(path: &std::path::Path) -> Result<String, String> {
    let dir = packs_dir()?;
    if path.parent() == Some(dir.as_path()) {
        return Ok(path.display().to_string());
    }
    let name = path
        .file_name()
        .ok_or_else(|| t!("new_instance.bad_file").to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let kept = dir.join(name);
    std::fs::copy(path, &kept).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(kept.display().to_string())
}

/// Reads the release a link, a `.riven` file or a converted `.mrpack` points at.
pub(super) async fn preview(source: String) -> Result<Release, String> {
    let store = riven_sync::Store::default_location()
        .ok_or_else(|| t!("new_instance.no_data_dir").to_string())?;
    update::preview(&store, &riven_sources::client(), &source, None)
        .await
        .map_err(|e| e.to_string())
}

/// `1.21.1 · NeoForge 21.1.236` for an instance of another launcher.
fn foreign_target(found: &Foreign) -> String {
    match &found.loader {
        Some(l) => format!(
            "{} · {} {}",
            found.minecraft,
            loader_display(l.kind),
            l.version
        ),
        None => found.minecraft.clone(),
    }
}

impl NewInstance {
    pub(super) fn check_link(&mut self, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().trim().to_string();
        if link.is_empty() {
            toast::show(ToastKind::Error, t!("new_instance.link_empty"), cx);
            cx.notify();
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        self.run(
            t!("new_instance.checking").into(),
            async move {
                let linked = riven_launch::modpack::resolve(&link, |stage| {
                    let _ = tx.send(import_stage(stage));
                })
                .await
                .map_err(|e| e.to_string())?;
                let release = preview(linked.source.clone()).await?;
                Ok(Prepared {
                    release,
                    source: linked.source,
                    icon: fetch_icon_png(linked.icon_url).await,
                    title: linked.title,
                    modrinth: linked.modrinth,
                    github: linked.github,
                })
            },
            Some(rx),
            |this, prepared, _| this.show_prepared(prepared),
            cx,
        );
    }

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let paths = pick::files(t!("pick.packs"), pick::PACKS, false).await;
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.open_file(path, cx));
        })
        .detach();
    }

    /// Reads a dropped or picked pack: `.riven`/`.mrpack` show their release, a Prism export becomes an instance.
    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.mode = Mode::Import;
        self.prepared = None;
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let shown = path.display().to_string();
        match ext.as_str() {
            "riven" => self.run(
                t!("new_instance.checking").into(),
                async move {
                    let release = preview(shown).await?;
                    Ok(Prepared {
                        release,
                        source: keep_archive(&path)?,
                        icon: None,
                        title: None,
                        modrinth: None,
                        github: None,
                    })
                },
                None,
                |this, prepared, _| this.show_prepared(prepared),
                cx,
            ),
            "mrpack" => {
                let (tx, rx) = mpsc::unbounded_channel();
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "pack".into());
                self.run(
                    t!("new_instance.preparing").into(),
                    async move {
                        let (release, source) = prepare_mrpack(shown, stem, tx).await?;
                        Ok(Prepared {
                            release,
                            source,
                            icon: None,
                            title: None,
                            modrinth: None,
                            github: None,
                        })
                    },
                    Some(rx),
                    |this, prepared, _| this.show_prepared(prepared),
                    cx,
                );
            }
            "zip" => {
                let Some(store) = AppState::global(cx).read(cx).store.clone() else {
                    return;
                };
                let file = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.run(
                    t!("new_instance.importing").into(),
                    async move {
                        tokio::task::spawn_blocking(move || {
                            riven_launch::import::prism::import(&store, &path).map_err(
                                |e| match e {
                                    LaunchError::BadArchive(_) => {
                                        t!("new_instance.not_prism", name = file).to_string()
                                    }
                                    e => e.to_string(),
                                },
                            )
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    None,
                    |_, id, cx| {
                        AppState::global(cx).update(cx, |s, cx| {
                            s.reload_instances(cx);
                            s.navigate(Route::Instance(id), cx);
                        });
                        in_main_window(cx, moonglass::dialog::close);
                    },
                    cx,
                );
            }
            _ => {
                toast::show(ToastKind::Error, t!("new_instance.bad_file"), cx);
                cx.notify();
            }
        }
    }

    /// Looks for instances in other launchers' usual folders and the ones the player picked.
    pub(super) fn scan_foreign(&mut self, cx: &mut Context<Self>) {
        let picked = self.foreign_roots.clone();
        self.run(
            t!("new_instance.scanning").into(),
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut roots = launchers::installed();
                    for root in picked {
                        if !roots.contains(&root) {
                            roots.push(root);
                        }
                    }
                    let mut found = Vec::new();
                    for (launcher, root) in roots {
                        match launchers::scan(launcher, &root) {
                            Ok(more) => found.extend(more),
                            Err(e) => tracing::warn!("{}: {e}", launcher.name()),
                        }
                    }
                    found
                })
                .await
                .map_err(|e| e.to_string())
            },
            None,
            |this, found, _| {
                this.foreign = Some(found);
                this.foreign_picked.clear();
            },
            cx,
        );
    }

    fn pick_launcher_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("new_instance.pick_launcher").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                match launchers::identify(&dir) {
                    Some(launcher) => {
                        this.foreign_roots.push((launcher, dir));
                        this.scan_foreign(cx);
                    }
                    None => toast::show(ToastKind::Error, t!("new_instance.not_launcher"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_foreign(&mut self, ix: usize, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if on {
            self.foreign_picked.insert(ix);
        } else {
            self.foreign_picked.remove(&ix);
        }
        let only = self.picked_foreign();
        if let [found] = only.as_slice() {
            let name = found.name.clone();
            // A hint, not a value: a value set before the field is first drawn is measured in gpui's default font.
            self.foreign_name.update(cx, |s, cx| {
                if !s.value().is_empty() {
                    s.set_value("", window, cx);
                }
                s.set_placeholder(name, window, cx);
            });
        }
        cx.notify();
    }

    fn picked_foreign(&self) -> Vec<Foreign> {
        let Some(found) = &self.foreign else {
            return Vec::new();
        };
        self.foreign_picked
            .iter()
            .filter_map(|ix| found.get(*ix).cloned())
            .collect()
    }

    /// Whether the library already has an instance named like `found`: it was likely imported before.
    fn already_here(found: &Foreign, cx: &gpui::App) -> bool {
        AppState::global(cx)
            .read(cx)
            .instances
            .iter()
            .any(|(_, i)| i.name.trim().eq_ignore_ascii_case(found.name.trim()))
    }

    pub(super) fn import_summary(&self) -> String {
        let total = self.foreign.as_ref().map_or(0, Vec::len);
        match (&self.prepared, self.foreign_picked.len()) {
            (Some(_), _) => t!("new_instance.summary_pack").to_string(),
            (None, 0) => t!("new_instance.summary_nothing").to_string(),
            (None, n) => t!("new_instance.summary_picked", n = n, total = total).to_string(),
        }
    }

    /// Copies the picked instances of other launchers into new ones, one after another.
    pub(super) fn import_foreign(&mut self, cx: &mut Context<Self>) {
        let picked = self.picked_foreign();
        if picked.is_empty() {
            return;
        }
        let Some(store) = AppState::global(cx).read(cx).store.clone() else {
            return;
        };
        let typed = self.foreign_name.read(cx).value().trim().to_string();
        let renamed = (picked.len() == 1 && !typed.is_empty()).then_some(typed);
        let carry = self.carry;
        let (tx, rx) = mpsc::unbounded_channel();
        self.run(
            t!("new_instance.importing").into(),
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut last = None;
                    for found in &picked {
                        let name = renamed.clone().unwrap_or_else(|| found.name.clone());
                        let mut shown = 0;
                        let id = launchers::import(&store, found, &name, carry, |done, total| {
                            let percent = done * 100 / total.max(1);
                            if percent != shown || done == 0 {
                                shown = percent;
                                let _ = tx.send(
                                    t!(
                                        "new_instance.copying",
                                        name = found.name,
                                        done = done,
                                        total = total
                                    )
                                    .into(),
                                );
                            }
                        })
                        .map_err(|e| e.to_string())?;
                        let png = found
                            .icon
                            .as_ref()
                            .and_then(|p| std::fs::read(p).ok())
                            .and_then(|b| mods::instance_icon(&b));
                        if let Some(png) = png
                            && let Err(e) = store.set_icon(&id, &png)
                        {
                            tracing::warn!("cannot keep the icon of `{id}`: {e}");
                        }
                        last = Some(id);
                    }
                    last.ok_or_else(String::new)
                })
                .await
                .map_err(|e| e.to_string())?
            },
            Some(rx),
            |_, id, cx| {
                AppState::global(cx).update(cx, |s, cx| {
                    s.reload_instances(cx);
                    s.navigate(Route::Instance(id), cx);
                });
                in_main_window(cx, moonglass::dialog::close);
            },
            cx,
        );
    }

    fn render_link(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let busy = self.busy.is_some();
        card(cx)
            .gap(px(10.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(TextField::new(&self.link).leading(IconName::Link).flex_1())
                    .child(
                        Button::new("check-link")
                            .label(t!("new_instance.check"))
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.check_link(cx))),
                    )
                    .child(
                        Button::new("pick-pack-file")
                            .outline()
                            .icon(IconName::Folder)
                            .label(t!("new_instance.pick_file"))
                            .disabled(busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.pick_file(window, cx)),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .child(t!("new_instance.understands").to_string()),
                    )
                    .child(chips(
                        [
                            "Modrinth",
                            "GitHub",
                            "packwiz",
                            ".mrpack",
                            ".riven",
                            "Prism / MultiMC .zip",
                        ],
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(help::button(
                        "help-install-link",
                        "cli/installing#riven-install",
                        cx,
                    )),
            )
            .when_some(self.prepared.as_ref(), |card, prepared| {
                card.child(self.render_release(&prepared.release, cx))
            })
            .into_any_element()
    }

    /// A checked release: name, version, game, its optional parts as switches and the new name.
    fn render_release(&self, release: &Release, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let view = cx.entity().downgrade();
        let line = format!(
            "{} · {} {} · {}",
            release.minecraft,
            loader_display(release.loader.kind),
            release.loader.version,
            t!("new_instance.files", n = release.files.len())
        );
        let groups = release.groups.iter().enumerate().map(|(i, g)| {
            let on = self.groups.get(&g.id).copied().unwrap_or(g.default);
            let id = g.id.clone();
            let view = view.clone();
            h_flex()
                .gap(px(12.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().child(g.name.clone()))
                        .when_some(g.description.clone(), |col, d| {
                            col.child(div().text_size(px(12.)).text_color(c.muted).child(d))
                        }),
                )
                .child(
                    Switch::new(SharedString::from(format!("group-{i}")), on)
                        .accessible(g.name.clone())
                        .on_change(move |on, _, cx| {
                            let id = id.clone();
                            let _ = view.update(cx, |this, cx| {
                                this.groups.insert(id, on);
                                cx.notify();
                            });
                        }),
                )
        });
        v_flex()
            .gap(px(12.))
            .p(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(c.accent.opacity(0.4))
            .bg(c.accent.opacity(0.08))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(tiles::instance_tile(&release.name, None, 44., 10., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(release.name.clone()),
                                    )
                                    .child(
                                        div().text_color(c.muted).child(release.version.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(12.))
                                    .text_color(c.accent)
                                    .child(line),
                            ),
                    )
                    .child(
                        Button::new("clear-prepared")
                            .ghost()
                            .icon(IconName::Close)
                            .tooltip(t!("new_instance.clear_pack"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.prepared = None;
                                cx.notify();
                            })),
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
            .when(!release.groups.is_empty(), |col| {
                col.child(
                    v_flex()
                        .gap(px(10.))
                        .pt(px(12.))
                        .border_t_1()
                        .border_color(c.border)
                        .children(groups),
                )
            })
            .into_any_element()
    }

    fn render_foreign(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let busy = self.busy.is_some();
        let header = h_flex()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .child(heading(t!("new_instance.from_launchers").into(), cx)),
            )
            .child(
                Button::new("rescan-launchers")
                    .ghost()
                    .icon(IconName::Refresh)
                    .tooltip(t!("new_instance.rescan"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.scan_foreign(cx))),
            )
            .child(
                Button::new("pick-launcher-dir")
                    .outline()
                    .label(t!("new_instance.add_launcher"))
                    .disabled(busy)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.pick_launcher_dir(window, cx)),
                    ),
            );
        let list: AnyElement = match &self.foreign {
            Some(found) if !found.is_empty() => {
                let rows = found.iter().enumerate().map(|(ix, found)| {
                    let on = self.foreign_picked.contains(&ix);
                    let here = Self::already_here(found, cx);
                    h_flex()
                        .id(("foreign", ix))
                        .gap(px(12.))
                        .px(px(12.))
                        .py(px(10.))
                        .cursor_pointer()
                        .when(ix > 0, |r| r.border_t_1().border_color(c.border))
                        .map(|r| {
                            if on {
                                r.bg(c.sel)
                            } else {
                                r.hover(|s| s.bg(c.row))
                            }
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_foreign(ix, !on, window, cx)
                        }))
                        .child(
                            Checkbox::new(("foreign-check", ix), on)
                                .accessible(found.name.clone())
                                .on_change(cx.listener(move |this, on: &bool, window, cx| {
                                    this.toggle_foreign(ix, *on, window, cx)
                                })),
                        )
                        .child(logo(found.icon.as_ref(), 36., cx))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(found.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(c.muted)
                                        .truncate()
                                        .child(foreign_target(found)),
                                ),
                        )
                        .when(here, |r| {
                            r.child(chip(t!("new_instance.already_here"), Tone::Warn, cx))
                        })
                        .child(chip(found.launcher.name(), Tone::Muted, cx))
                        .into_any_element()
                });
                v_flex()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.bg)
                    .overflow_hidden()
                    .children(rows)
                    .into_any_element()
            }
            Some(_) => div()
                .p(px(16.))
                .rounded(px(12.))
                .border_1()
                .border_dashed()
                .border_color(c.border)
                .text_color(c.muted)
                .line_height(relative(1.5))
                .child(t!("new_instance.no_foreign").to_string())
                .into_any_element(),
            None => h_flex()
                .gap(px(8.))
                .p(px(16.))
                .text_color(c.muted)
                .child(motion::spinner(
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(t!("new_instance.scanning").to_string())
                .into_any_element(),
        };
        let picked = self.picked_foreign();
        let repeated: Vec<&Foreign> = picked
            .iter()
            .filter(|f| Self::already_here(f, cx))
            .collect();
        let left = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(10.))
            .child(header)
            .child(list)
            .when(!repeated.is_empty(), |col| {
                let names = repeated
                    .iter()
                    .map(|f| f.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(t!("new_instance.already_copy", names = names).to_string()),
                )
            });
        // Beside the list while there is room for both, under it in a small window.
        let stacked = self.main_width() < 700.;
        let carry = self.render_carry(&picked, stacked, window, cx);
        if stacked {
            v_flex()
                .gap(px(16.))
                .child(left)
                .child(carry)
                .into_any_element()
        } else {
            h_flex()
                .items_start()
                .gap(px(16.))
                .child(left)
                .child(carry)
                .into_any_element()
        }
    }

    /// The name of a single picked instance and what comes along with it.
    fn render_carry(
        &self,
        picked: &[Foreign],
        stacked: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let carry = self.carry;
        let option = |id: &'static str,
                      label: SharedString,
                      hint: Option<&'static str>,
                      on: bool,
                      locked: bool,
                      set: fn(&mut Carry, bool),
                      cx: &mut Context<Self>| {
            h_flex()
                .gap(px(8.))
                .child(
                    div().flex_1().child(
                        Checkbox::new(id, on)
                            .disabled(locked)
                            .label(label)
                            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                                set(&mut this.carry, *on);
                                cx.notify();
                            })),
                    ),
                )
                .when_some(hint, |row, hint| {
                    row.child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .child(hint),
                    )
                })
        };
        let origin = match picked {
            [first, rest @ ..] if rest.iter().all(|f| f.launcher == first.launcher) => {
                Some(first.launcher.name())
            }
            _ => None,
        };
        card(cx)
            .map(|c| {
                if stacked {
                    c.w_full()
                } else {
                    c.w(px(270.)).flex_none()
                }
            })
            .gap(px(10.))
            .when(picked.len() == 1, |col| {
                col.child(
                    v_flex()
                        .gap(px(5.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(t!("new_instance.name_in_riven").to_string()),
                        )
                        .child(TextField::new(&self.foreign_name)),
                )
            })
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text2)
                    .child(t!("new_instance.carry").to_string()),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div().flex_1().child(
                            Checkbox::new("carry-mods", true)
                                .disabled(true)
                                .label(t!("new_instance.carry_mods")),
                        ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .child(t!("new_instance.carry_always").to_string()),
                    ),
            )
            .child(option(
                "carry-worlds",
                t!("new_instance.carry_worlds").into(),
                None,
                carry.worlds,
                false,
                |c, on| c.worlds = on,
                cx,
            ))
            .child(option(
                "carry-options",
                t!("new_instance.carry_options").into(),
                Some("options.txt"),
                carry.options,
                false,
                |c, on| c.options = on,
                cx,
            ))
            .child(option(
                "carry-servers",
                t!("new_instance.carry_servers").into(),
                None,
                carry.servers,
                false,
                |c, on| c.servers = on,
                cx,
            ))
            .child(option(
                "carry-screenshots",
                t!("new_instance.carry_screenshots").into(),
                None,
                carry.screenshots,
                false,
                |c, on| c.screenshots = on,
                cx,
            ))
            .child(
                div()
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(c.border)
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .line_height(relative(1.45))
                    .child(match origin {
                        Some(launcher) => {
                            t!("new_instance.carry_about", launcher = launcher).to_string()
                        }
                        None => t!("new_instance.carry_about_any").to_string(),
                    }),
            )
            .into_any_element()
    }

    pub(super) fn render_import(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .id("import-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(24.))
            .pb(px(20.))
            .gap(px(18.))
            .child(self.render_link(cx))
            .child(self.render_foreign(window, cx))
            .into_any_element()
    }
}
