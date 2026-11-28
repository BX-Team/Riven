use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
};
use rust_i18n::t;

use super::{SettingsView, prefs, write};
use crate::gui::common::labels;
use crate::gui::common::runtime;
use crate::gui::widgets::dialog;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Button, Section, Switch, W_SEMIBOLD, h_flex, setting_row, v_flex};

/// A folder the launcher keeps, shown with its size on the Folders page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Folder {
    Instances,
    Store,
    Runtime,
    Cache,
    Config,
}

const FOLDERS: [Folder; 5] = [
    Folder::Instances,
    Folder::Store,
    Folder::Runtime,
    Folder::Cache,
    Folder::Config,
];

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
            Folder::Config => riven_sync::config_dir(),
        }
    }

    fn title(self) -> String {
        match self {
            Folder::Instances => t!("folders.instances"),
            Folder::Store => t!("folders.store"),
            Folder::Runtime => t!("folders.runtime"),
            Folder::Cache => t!("folders.cache"),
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
            Folder::Config => t!("folders.config_hint"),
        }
        .into()
    }

    fn size(self) -> u64 {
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
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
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

    pub(super) fn folders(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let c = theme.colors;
        let mono = theme.mono.clone();
        let view = cx.entity().downgrade();
        let mut section = Section::new();
        for folder in FOLDERS {
            let path = folder.path();
            let size = self
                .sizes
                .as_ref()
                .and_then(|s| s.iter().find(|(f, _)| *f == folder))
                .map(|(_, n)| labels::human_size(*n));
            let open = path.clone();
            section = section.row(
                h_flex()
                    .gap(px(16.))
                    .px(px(18.))
                    .py(px(14.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                h_flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .font_weight(W_SEMIBOLD)
                                            .text_size(px(14.))
                                            .child(folder.title()),
                                    )
                                    .child(
                                        div()
                                            .text_color(c.muted)
                                            .child(size.unwrap_or_else(|| "…".into())),
                                    ),
                            )
                            .child(div().text_color(c.muted).child(folder.hint()))
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(12.))
                                    .text_color(c.text2)
                                    .truncate()
                                    .child(
                                        path.as_ref()
                                            .map(|p| p.display().to_string())
                                            .unwrap_or_default(),
                                    ),
                            ),
                    )
                    .when(folder == Folder::Cache, |row| {
                        let view = view.clone();
                        row.child(
                            Button::new("clear-cache")
                                .label(t!("folders.clear"))
                                .on_click(move |_, _, cx| {
                                    let view = view.clone();
                                    dialog::confirm(
                                        t!("confirm.clear_cache_title"),
                                        t!("confirm.clear_cache_body"),
                                        t!("folders.clear"),
                                        move |_, cx| {
                                            let _ =
                                                view.update(cx, |this, cx| this.clear_cache(cx));
                                        },
                                        cx,
                                    );
                                }),
                        )
                    })
                    .when(folder == Folder::Store, |row| {
                        let view = view.clone();
                        row.child(
                            Button::new("sweep-store")
                                .label(t!("folders.sweep"))
                                .on_click(move |_, _, cx| {
                                    let view = view.clone();
                                    dialog::confirm(
                                        t!("confirm.sweep_store_title"),
                                        t!("confirm.sweep_store_body"),
                                        t!("folders.sweep"),
                                        move |_, cx| {
                                            let _ =
                                                view.update(cx, |this, cx| this.sweep_store(cx));
                                        },
                                        cx,
                                    );
                                }),
                        )
                    })
                    .child(
                        Button::new(SharedString::from(format!("open-{}", folder as u8)))
                            .label(t!("folders.open"))
                            .disabled(path.is_none())
                            .on_click(move |_, _, cx| {
                                if let Some(p) = &open {
                                    let _ = std::fs::create_dir_all(p);
                                    cx.open_with_system(p);
                                }
                            }),
                    ),
            );
        }
        vec![section.into_any_element()]
    }

    pub(super) fn advanced(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let developer = prefs(cx).developer_mode;
        vec![
            Section::new()
                .row(setting_row(
                    t!("settings.developer_mode").to_string(),
                    Some(t!("settings.developer_mode_hint").into()),
                    Switch::new("developer", developer)
                        .large()
                        .accessible(t!("settings.developer_mode").to_string())
                        .on_change(|v, _, cx| write(cx, |s| s.developer_mode = v)),
                    cx,
                ))
                .into_any_element(),
        ]
    }
}
