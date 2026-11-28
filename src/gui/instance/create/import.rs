use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, ExternalPaths, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, Window, div, px,
};
use riven_format::Release;
use riven_sync::update::{self};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::{
    Mode, NewInstance, Prepared, chips, fetch_icon_png, import_stage, packs_dir, prepare_mrpack,
    side_panel,
};
use crate::gui::common::labels::loader_display;
use crate::gui::common::pick;
use crate::gui::common::state::{AppState, Route};
use crate::gui::widgets::dialog::field;
use crate::gui::widgets::help;
use crate::gui::widgets::tiles;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, IconName, Switch, TextField, h_flex, icon, v_flex};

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

impl NewInstance {
    pub(super) fn check_link(&mut self, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().trim().to_string();
        if link.is_empty() {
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
                self.run(
                    t!("new_instance.importing").into(),
                    async move {
                        tokio::task::spawn_blocking(move || {
                            riven_launch::import::prism::import(&store, &path)
                                .map_err(|e| e.to_string())
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    None,
                    |_, id, cx| {
                        AppState::global(cx).update(cx, |s, cx| {
                            s.reload_instances(cx);
                            s.navigate(Route::Instance(id), cx);
                            s.close_modal(cx);
                        })
                    },
                    cx,
                );
            }
            _ => {
                self.error = Some(t!("new_instance.bad_file").into());
                cx.notify();
            }
        }
    }

    pub(super) fn render_import(&self, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let busy = self.busy.is_some();
        let link = v_flex()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .bg(c.bg)
            .child(
                h_flex()
                    .gap(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon(IconName::ExternalLink, c.text2))
                    .child(t!("new_instance.link").to_string())
                    .child(help::button(
                        "help-install-link",
                        "cli/installing#riven-install",
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(TextField::new(&self.link).flex_1())
                    .child(
                        Button::new("check-link")
                            .label(t!("new_instance.check"))
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.check_link(cx))),
                    ),
            )
            .child(chips(
                ["Modrinth", "GitHub", ".mrpack", "packwiz", "Riven"],
                cx,
            ));
        let or = h_flex()
            .gap(px(10.))
            .text_size(px(12.))
            .text_color(c.muted)
            .child(div().flex_1().h(px(1.)).bg(c.border))
            .child(t!("new_instance.or").to_string())
            .child(div().flex_1().h(px(1.)).bg(c.border));
        let drop = v_flex()
            .id("pack-drop")
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .p(px(16.))
            .rounded(px(10.))
            .border_1()
            .border_dashed()
            .border_color(c.border)
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.border_color(c.accent).bg(c.accent.opacity(0.06))
            })
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                if let Some(path) = paths.paths().first() {
                    this.open_file(path.clone(), cx);
                }
            }))
            .child(
                div()
                    .size(px(48.))
                    .rounded(px(12.))
                    .bg(c.sel)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(IconName::Upload, c.muted).size(px(22.))),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("new_instance.drop_here").to_string()),
            )
            .child(
                Button::new("pick-pack-file")
                    .icon(IconName::Folder)
                    .label(t!("new_instance.pick_file"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.pick_file(window, cx))),
            )
            .child(chips([".riven", ".mrpack", "Prism Launcher", "MultiMC"], cx).justify_center());
        let left = v_flex()
            .flex_1()
            .min_w_0()
            .h(px(height))
            .gap(px(12.))
            .child(link)
            .child(or)
            .child(drop);
        let right = side_panel(height, cx)
            .gap(px(14.))
            .map(|col| match &self.prepared {
                Some(prepared) => {
                    col.child(self.render_release(&prepared.release, cx))
                        .child(field(
                            t!("new_instance.name"),
                            TextField::new(&self.name),
                            cx,
                        ))
                }
                None => col.child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_center()
                        .text_color(c.muted)
                        .child(t!("new_instance.import_empty").to_string()),
                ),
            });
        h_flex()
            .items_start()
            .gap(px(16.))
            .h(px(height))
            .child(left)
            .child(right)
            .into_any_element()
    }

    /// A checked release: name, version, game and its optional parts as switches.
    fn render_release(&self, release: &Release, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let view = cx.entity().downgrade();
        let loader = format!(
            "Minecraft {} · {} {}",
            release.minecraft,
            loader_display(release.loader.kind),
            release.loader.version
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
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .bg(c.bg)
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(tiles::instance_tile(&release.name, None, 40., 8., cx))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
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
                                    .text_color(c.muted)
                                    .child(format!(
                                        "{loader} · {}",
                                        t!("new_instance.files", n = release.files.len())
                                    )),
                            ),
                    ),
            )
            .when(!release.groups.is_empty(), |card| {
                card.child(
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
}
