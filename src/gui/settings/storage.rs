use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, FontWeight, Hsla, IntoElement, ParentElement as _, SharedString,
    Styled as _, Window, div, px, relative, rgb,
};
use rust_i18n::t;

use super::{SettingsView, card, card_title, prefs, row, segmented, write};
use crate::gui::common::labels;
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Button, ButtonSize, IconName, Switch, W_SEMIBOLD, h_flex, v_flex};

/// A folder the launcher keeps, shown with its size on the Folders page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Folder {
    Instances,
    Store,
    Runtime,
    Cache,
    /// Logs and crash reports of earlier launches, spread over the instances' folders.
    Logs,
    Config,
}

const FOLDERS: [Folder; 6] = [
    Folder::Instances,
    Folder::Runtime,
    Folder::Store,
    Folder::Cache,
    Folder::Logs,
    Folder::Config,
];

/// The game folders of every instance, for the Logs row.
fn game_dirs() -> Vec<PathBuf> {
    let Ok(store) = riven_launch::instances::Instances::default_location() else {
        return Vec::new();
    };
    store
        .list()
        .unwrap_or_default()
        .into_iter()
        .map(|(id, _)| store.game_dir(&id))
        .collect()
}

/// What the Runtime row counts: shared game downloads and Java, all straight under the data folder.
const RUNTIME: [&str; 5] = ["java", "libraries", "assets", "versions", "packs"];

impl Folder {
    fn path(self) -> Option<PathBuf> {
        let data = riven_sync::data_dir();
        match self {
            Folder::Instances => data.map(|d| d.join("instances")),
            Folder::Store => data.map(|d| d.join("store")),
            Folder::Runtime => data,
            Folder::Cache => data.map(|d| d.join("cache")),
            Folder::Logs => None,
            Folder::Config => riven_sync::config_dir(),
        }
    }

    fn title(self) -> String {
        match self {
            Folder::Instances => t!("folders.instances"),
            Folder::Store => t!("folders.store"),
            Folder::Runtime => t!("folders.runtime"),
            Folder::Cache => t!("folders.cache"),
            Folder::Logs => t!("folders.logs"),
            Folder::Config => t!("folders.config"),
        }
        .into()
    }

    fn hint(self) -> String {
        match self {
            Folder::Instances => t!("folders.instances_hint"),
            Folder::Store => t!("folders.store_hint"),
            Folder::Runtime => t!("folders.runtime_hint"),
            Folder::Cache => t!("folders.cache_hint"),
            Folder::Logs => t!("folders.logs_hint"),
            Folder::Config => t!("folders.config_hint"),
        }
        .into()
    }

    /// Its color on the usage bar and beside its name.
    fn color(self, cx: &App) -> Hsla {
        let c = cx.theme().colors;
        match self {
            Folder::Instances => c.accent,
            Folder::Runtime => c.ok,
            Folder::Store => c.warn,
            Folder::Cache => rgb(0xf08c6a).into(),
            Folder::Logs => rgb(0xc39af0).into(),
            Folder::Config => c.muted,
        }
    }

    fn size(self) -> u64 {
        if self == Folder::Logs {
            return game_dirs()
                .iter()
                .flat_map(|d| riven_launch::instances::logs::old(d))
                .map(|f| std::fs::metadata(&f.path).map_or(0, |m| m.len()))
                .sum();
        }
        let Some(path) = self.path() else {
            return 0;
        };
        match self {
            Folder::Runtime => RUNTIME.iter().map(|d| dir_size(&path.join(d))).sum(),
            // Windows and macOS keep data and settings in one folder; only its own files are settings.
            Folder::Config if riven_sync::data_dir().as_ref() == Some(&path) => {
                std::fs::read_dir(&path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .map(|e| e.metadata().map_or(0, |m| m.len()))
                    .sum()
            }
            _ => dir_size(&path),
        }
    }
}

fn dir_size(path: &Path) -> u64 {
    riven_launch::dir_size(path)
}

impl SettingsView {
    pub(super) fn measure(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let sizes =
                runtime::blocking(|| FOLDERS.iter().map(|&f| (f, f.size())).collect::<Vec<_>>())
                    .await
                    .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.sizes = Some(sizes);
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_cache(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = Folder::Cache.path()
            && let Err(e) = std::fs::remove_dir_all(&dir)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("cannot clear {}: {e}", dir.display());
        }
        self.measure(cx);
    }

    /// Deletes earlier launches' logs, leaving the instances whose game runs alone.
    fn clear_logs(&mut self, cx: &mut Context<Self>) {
        let state = AppState::global(cx).read(cx);
        let running: Vec<PathBuf> = state
            .store
            .iter()
            .flat_map(|store| {
                state
                    .sessions
                    .iter()
                    .filter(|(_, s)| s.busy())
                    .map(|(id, _)| store.game_dir(id))
            })
            .collect();
        cx.spawn(async move |this, cx| {
            let _ = runtime::blocking(move || {
                for dir in game_dirs().iter().filter(|d| !running.contains(d)) {
                    for log in riven_launch::instances::logs::old(dir) {
                        if let Err(e) = std::fs::remove_file(&log.path) {
                            tracing::warn!("cannot delete {}: {e}", log.path.display());
                        }
                    }
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| this.measure(cx));
        })
        .detach();
    }

    fn sweep_store(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let swept = runtime::blocking(|| {
                let store = riven_sync::Store::default_location()
                    .ok_or(riven_launch::LaunchError::NoDir("data"))?;
                riven_launch::instances::Instances::default_location()?.sweep_store(
                    &store,
                    &[],
                    false,
                )
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match swept {
                    Ok(Ok(swept)) => moonglass::toast::show(
                        moonglass::toast::ToastKind::Success,
                        t!(
                            "folders.swept",
                            files = swept.files,
                            size = labels::human_size(swept.bytes)
                        ),
                        cx,
                    ),
                    Ok(Err(e)) => moonglass::toast::show(
                        moonglass::toast::ToastKind::Error,
                        e.to_string(),
                        cx,
                    ),
                    Err(_) => {}
                }
                this.measure(cx);
            });
        })
        .detach();
    }

    /// Asks before clearing the cache or old logs, then clears them.
    fn confirm_clear(&self, folder: Folder, window: &mut Window, cx: &mut Context<Self>) {
        let (title, body) = match folder {
            Folder::Cache => (
                t!("confirm.clear_cache_title"),
                t!("confirm.clear_cache_body"),
            ),
            _ => (
                t!("confirm.clear_logs_title"),
                t!("confirm.clear_logs_body"),
            ),
        };
        let view = cx.entity().downgrade();
        dialog::confirm(
            title,
            body,
            t!("folders.clear"),
            move |_, cx| {
                let _ = view.update(cx, |this, cx| match folder {
                    Folder::Cache => this.clear_cache(cx),
                    _ => this.clear_logs(cx),
                });
            },
            window,
            cx,
        );
    }

    pub(super) fn storage(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let view = cx.entity().downgrade();
        let data = riven_sync::data_dir();
        let open_data = data.clone();
        let sizes = self.sizes.clone();
        let size_of = |folder: Folder| {
            sizes
                .as_ref()
                .and_then(|s| s.iter().find(|(f, _)| *f == folder))
                .map(|(_, n)| *n)
        };
        let total: u64 = sizes.iter().flatten().map(|(_, n)| n).sum();
        let shown = |n: Option<u64>| n.map_or_else(|| "…".into(), labels::human_size);

        let segments = FOLDERS.iter().filter_map(|&folder| {
            let n = size_of(folder)?;
            let share = if total > 0 {
                n as f32 / total as f32
            } else {
                0.
            };
            Some(
                div()
                    .h_full()
                    .flex_none()
                    .w(relative(share))
                    .min_w(px(if n > 0 { 3. } else { 0. }))
                    .bg(folder.color(cx)),
            )
        });
        let used =
            v_flex()
                .gap(px(14.))
                .px(px(20.))
                .py(px(18.))
                .child(
                    h_flex()
                        .items_end()
                        .gap(px(16.))
                        .child(
                            v_flex()
                                .flex_none()
                                .child(card_title(t!("settings.used")))
                                .child(
                                    div()
                                        .mt(px(4.))
                                        .text_size(px(30.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(sizes.as_ref().map_or_else(
                                            || "…".into(),
                                            |_| labels::human_size(total),
                                        )),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .justify_end()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(mono.clone())
                                        .text_size(px(12.))
                                        .text_color(c.muted)
                                        .child(
                                            data.as_ref()
                                                .map(|p| p.display().to_string())
                                                .unwrap_or_default(),
                                        ),
                                )
                                .child(
                                    Button::new("open-data")
                                        .icon(IconName::Folder)
                                        .label(t!("folders.open"))
                                        .disabled(data.is_none())
                                        .on_click(move |_, _, cx| {
                                            if let Some(p) = &open_data {
                                                let _ = std::fs::create_dir_all(p);
                                                cx.open_with_system(p);
                                            }
                                        }),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .h(px(14.))
                        .gap(px(2.))
                        .rounded(px(7.))
                        .overflow_hidden()
                        .bg(c.panel)
                        .children(segments),
                );

        let tiles = FOLDERS.iter().map(|&folder| {
            let path = folder.path();
            let clearable = matches!(folder, Folder::Cache | Folder::Logs);
            let view = view.clone();
            v_flex()
                .gap(px(4.))
                .px(px(16.))
                .py(px(14.))
                .rounded(px(12.))
                .border_1()
                .border_color(super::edge(cx))
                .bg(super::card_bg(cx))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .size(px(8.))
                                .flex_none()
                                .rounded(px(4.))
                                .bg(folder.color(cx)),
                        )
                        .child(
                            div()
                                .font_weight(W_SEMIBOLD)
                                .truncate()
                                .child(folder.title()),
                        ),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .font_family(mono.clone())
                        .text_size(px(18.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(shown(size_of(folder))),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .truncate()
                        .child(folder.hint()),
                )
                .child(
                    h_flex()
                        .gap(px(6.))
                        .mt(px(10.))
                        .when_some(path, |row, path| {
                            row.child(
                                Button::new(SharedString::from(format!("open-{}", folder as u8)))
                                    .outline()
                                    .size(ButtonSize::Xs)
                                    .label(t!("folders.open"))
                                    .on_click(move |_, _, cx| {
                                        let _ = std::fs::create_dir_all(&path);
                                        cx.open_with_system(&path);
                                    }),
                            )
                        })
                        .when(clearable, |row| {
                            row.child(
                                Button::new(SharedString::from(format!("clear-{}", folder as u8)))
                                    .outline()
                                    .size(ButtonSize::Xs)
                                    .label(t!("folders.clear"))
                                    .on_click(move |_, window, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            this.confirm_clear(folder, window, cx)
                                        });
                                    }),
                            )
                        }),
                )
        });
        let grid = div().grid().grid_cols(3).gap(px(12.)).children(tiles);

        let sweep = row(
            t!("folders.unused").to_string(),
            Some(t!("folders.sweep_hint").into()),
            Button::new("sweep-store")
                .label(t!("folders.sweep_unused"))
                .on_click(move |_, window, cx| {
                    let view = view.clone();
                    dialog::confirm(
                        t!("confirm.sweep_store_title"),
                        t!("confirm.sweep_store_body"),
                        t!("folders.sweep"),
                        move |_, cx| {
                            let _ = view.update(cx, |this, cx| this.sweep_store(cx));
                        },
                        window,
                        cx,
                    );
                }),
            cx,
        );
        let (backups, copies) = {
            let p = prefs(cx);
            (p.backup_worlds, p.backup_copies)
        };
        let backup = row(
            t!("folders.backups_before").to_string(),
            Some(t!("folders.backups_hint").into()),
            Switch::new("backup-worlds", backups)
                .large()
                .accessible(t!("folders.backups_before").to_string())
                .on_change(|v, _, cx| write(cx, |s| s.backup_worlds = v)),
            cx,
        );
        let mut maintenance = vec![
            self.mark("sweep", sweep, cx),
            self.mark("backups", backup, cx),
        ];
        if backups {
            const KEEP: [u32; 3] = [3, 5, 10];
            maintenance.push(
                row(
                    t!("folders.backups_keep").to_string(),
                    None,
                    segmented(
                        "backup-copies",
                        KEEP.iter()
                            .map(|n| SharedString::from(n.to_string()))
                            .collect(),
                        KEEP.iter().position(|n| *n == copies).unwrap_or(0),
                        |i, _, cx| write(cx, |s| s.backup_copies = KEEP[i]),
                        cx,
                    ),
                    cx,
                )
                .into_any_element(),
            );
        }
        vec![
            self.mark("used", card(12., vec![used.into_any_element()], cx), cx),
            self.mark("folders", grid, cx),
            card(12., maintenance, cx).into_any_element(),
        ]
    }
}
