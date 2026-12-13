use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, Window, div, px, relative, rgb,
};
use riven_launch::instances::worlds::{self, Backup};
use rust_i18n::t;

use super::InstanceSettings;
use crate::gui::common::labels;
use crate::gui::common::runtime;
use crate::gui::common::time;
use crate::gui::settings::{card, card_title};
use crate::gui::widgets::dialog;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Button, ButtonSize, W_SEMIBOLD, h_flex, v_flex};

/// A folder of an instance, shown with its size on the Files page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Folder {
    Mods,
    Worlds,
    Backups,
    ResourcePacks,
    ShaderPacks,
    Screenshots,
    /// Logs and crash reports of earlier launches.
    Logs,
    Configs,
    /// Everything else in the instance folder: options, mod data, the game's own files.
    Other,
}

const FOLDERS: [Folder; 9] = [
    Folder::Mods,
    Folder::Worlds,
    Folder::Backups,
    Folder::ResourcePacks,
    Folder::ShaderPacks,
    Folder::Screenshots,
    Folder::Logs,
    Folder::Configs,
    Folder::Other,
];

impl Folder {
    /// Where it lives, under the instance folder.
    fn path(self, instance_dir: &Path, game_dir: &Path) -> Option<PathBuf> {
        match self {
            Folder::Mods => Some(game_dir.join("mods")),
            Folder::Worlds => Some(game_dir.join("saves")),
            Folder::Backups => Some(instance_dir.join("backups")),
            Folder::ResourcePacks => Some(game_dir.join("resourcepacks")),
            Folder::ShaderPacks => Some(game_dir.join("shaderpacks")),
            Folder::Screenshots => Some(game_dir.join("screenshots")),
            Folder::Logs => Some(game_dir.join("logs")),
            Folder::Configs => Some(game_dir.join("config")),
            Folder::Other => None,
        }
    }

    fn title(self) -> String {
        match self {
            Folder::Mods => t!("instance.tabs.mods"),
            Folder::Worlds => t!("instance.tabs.worlds"),
            Folder::Backups => t!("instance_settings.world_copies"),
            Folder::ResourcePacks => t!("instance.tabs.resourcepacks"),
            Folder::ShaderPacks => t!("instance.tabs.shaders"),
            Folder::Screenshots => t!("instance.tabs.screenshots"),
            Folder::Logs => t!("instance_settings.files_logs"),
            Folder::Configs => t!("instance.tabs.configs"),
            Folder::Other => t!("instance_settings.files_other"),
        }
        .into()
    }

    fn color(self, cx: &App) -> Hsla {
        let c = cx.theme().colors;
        match self {
            Folder::Mods => c.accent,
            Folder::Worlds => c.ok,
            Folder::Backups => c.ok.opacity(0.55),
            Folder::ResourcePacks => c.warn,
            Folder::ShaderPacks => rgb(0xc39af0).into(),
            Folder::Screenshots => rgb(0xf08c6a).into(),
            Folder::Logs => c.muted,
            Folder::Configs => rgb(0x5fb8c9).into(),
            Folder::Other => c.muted.opacity(0.5),
        }
    }

    fn clearable(self) -> bool {
        matches!(self, Folder::Backups | Folder::Screenshots | Folder::Logs)
    }
}

/// One measured folder: its size and how many things it holds, where that is worth saying.
#[derive(Clone)]
pub(super) struct Measured {
    folder: Folder,
    size: u64,
    count: Option<usize>,
}

/// What the Files page and the Overview's stats show, measured off the main thread.
#[derive(Default)]
pub(super) struct FilesPanel {
    pub(super) total: Option<u64>,
    folders: Vec<Measured>,
    /// Enabled mods, and how many of them the player added.
    pub(super) mods: Option<(usize, usize)>,
    /// World backups, newest first, with the world's name.
    backups: Vec<(String, String, Backup)>,
    backing_up: bool,
}

impl FilesPanel {
    pub(super) fn size(&self, folder: Folder) -> Option<u64> {
        self.folders
            .iter()
            .find(|m| m.folder == folder)
            .map(|m| m.size)
    }
}

struct Measurement {
    total: u64,
    folders: Vec<Measured>,
    mods: (usize, usize),
    backups: Vec<(String, String, Backup)>,
}

fn count_files(dir: &Path, keep: impl Fn(&str) -> bool) -> usize {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| e.file_name().to_str().is_some_and(&keep))
        .count()
}

fn measure(instance_dir: PathBuf, game_dir: PathBuf) -> Measurement {
    let total = riven_launch::dir_size(&instance_dir);
    let worlds = worlds::list_unsized(&game_dir);
    let mut backups: Vec<(String, String, Backup)> = worlds
        .iter()
        .flat_map(|w| {
            worlds::backups(&instance_dir, &w.folder)
                .into_iter()
                .map(|b| (w.folder.clone(), w.name.clone(), b))
        })
        .collect();
    backups.sort_by_key(|(_, _, b)| std::cmp::Reverse(b.created));
    let mut folders: Vec<Measured> = FOLDERS
        .iter()
        .filter_map(|&folder| {
            let path = folder.path(&instance_dir, &game_dir)?;
            let size = match folder {
                Folder::Logs => {
                    riven_launch::dir_size(&path)
                        + riven_launch::dir_size(&game_dir.join("crash-reports"))
                }
                _ => riven_launch::dir_size(&path),
            };
            let count = match folder {
                Folder::Worlds => Some(worlds.len()),
                Folder::Backups => Some(backups.len()),
                Folder::Screenshots => Some(count_files(&path, |_| true)),
                _ => None,
            };
            Some(Measured {
                folder,
                size,
                count,
            })
        })
        .collect();
    let known: u64 = folders.iter().map(|m| m.size).sum();
    folders.push(Measured {
        folder: Folder::Other,
        size: total.saturating_sub(known),
        count: None,
    });
    let enabled = count_files(&game_dir.join("mods"), |n| n.ends_with(".jar"));
    // Mods the pack did not install, whether added through Riven or dropped in by hand.
    let pack: std::collections::HashSet<String> = riven_sync::install::load_state(&game_dir)
        .ok()
        .flatten()
        .map(|s| s.files.into_keys().map(|p| p.to_string()).collect())
        .unwrap_or_default();
    let own = std::fs::read_dir(game_dir.join("mods"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|n| n.ends_with(".jar") && !pack.contains(&format!("mods/{n}")))
        .count();
    Measurement {
        total,
        folders,
        mods: (enabled, own),
        backups,
    }
}

impl InstanceSettings {
    /// Measures the instance's folders and lists its world backups in the background.
    pub(super) fn measure(&mut self, cx: &mut Context<Self>) {
        let (instance_dir, game_dir) = (self.store.dir(&self.id), self.store.game_dir(&self.id));
        cx.spawn(async move |this, cx| {
            let Ok(m) = runtime::blocking(move || measure(instance_dir, game_dir)).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let files = &mut this.files;
                files.total = Some(m.total);
                files.folders = m.folders;
                files.mods = Some(m.mods);
                files.backups = m.backups;
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs `job` off the main thread, then measures again; a failure shows as a toast.
    fn file_job(
        &mut self,
        job: impl FnOnce() -> Result<(), riven_launch::LaunchError> + Send + 'static,
        done: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = runtime::blocking(job).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Err(e)) => moonglass::toast::show(
                        moonglass::toast::ToastKind::Error,
                        e.to_string(),
                        cx,
                    ),
                    Ok(Ok(())) => {
                        if let Some(done) = done {
                            moonglass::toast::show(moonglass::toast::ToastKind::Success, done, cx)
                        }
                    }
                    Err(_) => {}
                }
                this.files.backing_up = false;
                this.measure(cx);
            });
        })
        .detach();
    }

    fn clear(&mut self, folder: Folder, cx: &mut Context<Self>) {
        let (instance_dir, game_dir) = (self.store.dir(&self.id), self.store.game_dir(&self.id));
        self.file_job(
            move || {
                let remove = |path: &Path| match std::fs::remove_file(path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        Err(riven_launch::LaunchError::Io {
                            path: path.to_owned(),
                            source: e,
                        })
                    }
                    _ => Ok(()),
                };
                match folder {
                    Folder::Logs => {
                        for log in riven_launch::instances::logs::old(&game_dir) {
                            remove(&log.path)?;
                        }
                    }
                    Folder::Screenshots => {
                        let dir = game_dir.join("screenshots");
                        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                            if entry.file_type().is_ok_and(|t| t.is_file()) {
                                remove(&entry.path())?;
                            }
                        }
                    }
                    Folder::Backups => {
                        let dir = instance_dir.join("backups");
                        if let Err(e) = std::fs::remove_dir_all(&dir)
                            && e.kind() != std::io::ErrorKind::NotFound
                        {
                            return Err(riven_launch::LaunchError::Io {
                                path: dir,
                                source: e,
                            });
                        }
                    }
                    _ => {}
                }
                Ok(())
            },
            None,
            cx,
        );
    }

    fn confirm_clear(&self, folder: Folder, window: &mut Window, cx: &mut Context<Self>) {
        let (title, body) = match folder {
            Folder::Logs => (
                t!("confirm.clear_instance_logs_title"),
                t!("confirm.clear_instance_logs_body"),
            ),
            Folder::Screenshots => (
                t!("confirm.clear_screenshots_title"),
                t!("confirm.clear_screenshots_body"),
            ),
            _ => (
                t!("confirm.clear_backups_title"),
                t!("confirm.clear_backups_body"),
            ),
        };
        let view = cx.entity().downgrade();
        dialog::confirm(
            title,
            body,
            t!("folders.clear"),
            move |_, cx| {
                let _ = view.update(cx, |this, cx| this.clear(folder, cx));
            },
            window,
            cx,
        );
    }

    fn back_up_all(&mut self, cx: &mut Context<Self>) {
        self.files.backing_up = true;
        cx.notify();
        let (instance_dir, game_dir) = (self.store.dir(&self.id), self.store.game_dir(&self.id));
        self.file_job(
            move || {
                for world in worlds::list_unsized(&game_dir) {
                    worlds::backup(&instance_dir, &game_dir, &world.folder)?;
                }
                Ok(())
            },
            Some(t!("worlds.backed_up").into()),
            cx,
        );
    }

    fn confirm_restore(
        &self,
        folder: String,
        backup: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity().downgrade();
        dialog::confirm(
            t!("worlds.restore"),
            t!("worlds.restore_body"),
            t!("worlds.restore"),
            move |_, cx| {
                let (folder, backup) = (folder.clone(), backup.clone());
                let _ = view.update(cx, |this, cx| {
                    let game_dir = this.store.game_dir(&this.id);
                    this.file_job(
                        move || worlds::restore(&game_dir, &folder, &backup),
                        Some(t!("worlds.restored").into()),
                        cx,
                    );
                });
            },
            window,
            cx,
        );
    }

    pub(super) fn render_files(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let files = &self.files;
        let busy = self.busy(cx);
        let total = files.total.unwrap_or(0);
        let (instance_dir, game_dir) = (self.store.dir(&self.id), self.store.game_dir(&self.id));
        let segments = files.folders.iter().filter(|m| m.size > 0).map(|m| {
            div()
                .h_full()
                .flex_none()
                .w(relative(m.size as f32 / total.max(1) as f32))
                .min_w(px(3.))
                .bg(m.folder.color(cx))
        });
        let used = v_flex()
            .gap(px(12.))
            .px(px(18.))
            .py(px(16.))
            .child(
                h_flex()
                    .items_end()
                    .gap(px(16.))
                    .child(
                        v_flex()
                            .flex_1()
                            .child(card_title(t!("settings.used")))
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(28.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(
                                        files.total.map_or_else(|| "…".into(), labels::human_size),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(instance_dir.display().to_string()),
                    ),
            )
            .child(
                h_flex()
                    .h(px(12.))
                    .gap(px(2.))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(c.panel)
                    .children(segments),
            );
        let view = cx.entity().downgrade();
        let rows: Vec<AnyElement> = files
            .folders
            .iter()
            .map(|m| {
                let folder = m.folder;
                let path = folder.path(&instance_dir, &game_dir);
                let note = match (folder, m.count) {
                    (Folder::Worlds, Some(n)) => t!("instance_settings.files_worlds", n = n).into(),
                    (Folder::Backups, Some(n)) => {
                        t!("instance_settings.files_backups", n = n).into()
                    }
                    (Folder::Screenshots, Some(n)) => {
                        t!("instance_settings.files_screenshots", n = n).into()
                    }
                    (Folder::Logs, _) => "logs/, crash-reports/".to_string(),
                    _ => path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| format!("{}/", n.to_string_lossy()))
                        .unwrap_or_default(),
                };
                let view = view.clone();
                h_flex()
                    .id(("files-row", folder as usize))
                    .h(px(40.))
                    .gap(px(12.))
                    .px(px(18.))
                    .hover(|d| d.bg(c.row))
                    .child(
                        div()
                            .size(px(8.))
                            .flex_none()
                            .rounded(px(4.))
                            .bg(folder.color(cx)),
                    )
                    .child(
                        div()
                            .w(px(160.))
                            .flex_none()
                            .font_weight(W_SEMIBOLD)
                            .truncate()
                            .child(folder.title()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(note),
                    )
                    .child(
                        div()
                            .w(px(76.))
                            .flex_none()
                            .text_right()
                            .font_family(mono.clone())
                            .text_size(px(12.))
                            .child(labels::human_size(m.size)),
                    )
                    // Fixed slots, so every row's Open and Clear line up whether it has them or not.
                    .child(h_flex().w(px(84.)).flex_none().justify_end().when_some(
                        path,
                        |slot, path| {
                            slot.child(
                                Button::new(("files-open", folder as usize))
                                    .outline()
                                    .size(ButtonSize::Xs)
                                    .label(t!("folders.open"))
                                    .on_click(move |_, _, cx| {
                                        let _ = std::fs::create_dir_all(&path);
                                        cx.open_with_system(&path);
                                    }),
                            )
                        },
                    ))
                    .child(h_flex().w(px(84.)).flex_none().justify_end().when(
                        folder.clearable(),
                        |slot| {
                            slot.child(
                                Button::new(("files-clear", folder as usize))
                                    .outline()
                                    .size(ButtonSize::Xs)
                                    .label(t!("folders.clear"))
                                    .disabled(busy || m.size == 0 && m.count.unwrap_or(0) == 0)
                                    .on_click(move |_, window, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            this.confirm_clear(folder, window, cx)
                                        });
                                    }),
                            )
                        },
                    ))
                    .into_any_element()
            })
            .collect();
        let has_worlds = files
            .folders
            .iter()
            .any(|m| m.folder == Folder::Worlds && m.count.is_some_and(|n| n > 0));
        let view = cx.entity().downgrade();
        let backups = files
            .backups
            .iter()
            .enumerate()
            .map(|(i, (folder, name, b))| {
                let label = if worlds::is_update_copy(&b.path) {
                    t!("instance_settings.backup_update", name = name).to_string()
                } else {
                    name.clone()
                };
                let (view, folder, path) = (view.clone(), folder.clone(), b.path.clone());
                h_flex()
                    .id(("files-backup", i))
                    .gap(px(12.))
                    .px(px(18.))
                    .py(px(9.))
                    .hover(|d| d.bg(c.row))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .child(div().min_w_0().truncate().child(label))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .child(format!("· {}", time::since(b.created))),
                            ),
                    )
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(labels::human_size(b.size)),
                    )
                    .child(
                        Button::new(("files-restore", i))
                            .outline()
                            .size(ButtonSize::Xs)
                            .label(format!("{}…", t!("worlds.restore")))
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                let (folder, path) = (folder.clone(), path.clone());
                                let _ = view.update(cx, |this, cx| {
                                    this.confirm_restore(folder, path, window, cx)
                                });
                            }),
                    )
                    .into_any_element()
            });
        let copies = card(12., vec![], cx)
            .child(
                h_flex()
                    .gap(px(12.))
                    .px(px(18.))
                    .py(px(14.))
                    .when(!files.backups.is_empty(), |d| {
                        d.border_b_1().border_color(c.border)
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(W_SEMIBOLD)
                                    .child(t!("instance_settings.world_copies").to_string()),
                            )
                            .child(
                                div()
                                    .mt(px(3.))
                                    .text_color(c.muted)
                                    .child(t!("instance_settings.world_copies_hint").to_string()),
                            ),
                    )
                    .child(
                        div().flex_none().child(
                            Button::new("files-back-up")
                                .label(t!("instance_settings.back_up_now"))
                                .loading(files.backing_up)
                                .disabled(!has_worlds || files.backing_up)
                                .on_click(cx.listener(|this, _, _, cx| this.back_up_all(cx))),
                        ),
                    ),
            )
            .children(backups);
        v_flex()
            .gap(px(14.))
            .child(card(12., vec![used.into_any_element()], cx))
            .child(card(12., vec![], cx).py(px(4.)).children(rows))
            .child(copies)
            .into_any_element()
    }
}
