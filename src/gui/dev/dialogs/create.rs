use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, PathPromptOptions,
    Render, SharedString, Styled as _, WeakEntity, Window, div, px,
};
use gpui_base::input::InputState;
use riven_build::author::AuthorError;
use riven_format::LoaderKind;
use rust_i18n::t;

use super::{cancel, close};
use crate::gui::common::labels;
use crate::gui::common::meta;
use crate::gui::common::runtime;
use crate::gui::dev::DevView;
use crate::gui::widgets::dialog::{dialog_shell, field, open};
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, Dropdown, IconName, MenuItem, h_flex, v_flex};

const LOADERS: [LoaderKind; 4] = [
    LoaderKind::NeoForge,
    LoaderKind::Fabric,
    LoaderKind::Quilt,
    LoaderKind::Forge,
];

/// "Create project": `riven init` in a chosen folder.
pub struct CreateProject {
    view: WeakEntity<DevView>,
    dir: Option<PathBuf>,
    search: Entity<InputState>,
    releases: Vec<SharedString>,
    minecraft: Option<SharedString>,
    loader: usize,
    busy: bool,
    error: Option<SharedString>,
}

impl CreateProject {
    fn new(view: WeakEntity<DevView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("new_instance.find_version").to_string())
        });
        cx.spawn(async move |this, cx| {
            let releases = runtime::spawn(async { meta::game_meta().minecraft_releases().await })
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.releases = releases.into_iter().map(Into::into).collect();
                this.minecraft = this.releases.first().cloned();
                cx.notify();
            });
        })
        .detach();
        Self {
            view,
            dir: None,
            search,
            releases: Vec::new(),
            minecraft: None,
            loader: 0,
            busy: false,
            error: None,
        }
    }

    fn pick_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("dev.pick_folder").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.dir = paths.into_iter().next();
                this.error = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.dir.clone() else {
            self.error = Some(t!("dev.pick_folder_first").into());
            cx.notify();
            return;
        };
        let minecraft = self.minecraft.as_ref().map(ToString::to_string);
        let loader = LOADERS[self.loader];
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let created = runtime::spawn(async move {
                riven_build::workspace::init(&dir, minecraft, loader, None).await
            })
            .await
            .unwrap_or_else(|_| Err(AuthorError::NoDataDir));
            let _ = this.update(cx, |this, cx| match created {
                Ok(ws) => {
                    let _ = this.view.update(cx, |view, cx| view.adopt(ws, cx));
                    close(cx);
                }
                Err(e) => {
                    this.busy = false;
                    this.error = Some(e.to_string().into());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for CreateProject {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let view = cx.entity().downgrade();
        let pick_loader = view.clone();
        let versions = self
            .releases
            .iter()
            .map(|r| MenuItem::new(r.clone(), r.clone()))
            .collect();
        let loaders = LOADERS
            .iter()
            .enumerate()
            .map(|(i, l)| MenuItem::new(i.to_string(), labels::loader_display(*l)))
            .collect();
        let width = px(432.);
        let folder = self
            .dir
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_else(|| t!("dev.no_folder").to_string());
        let body = v_flex()
            .gap(px(14.))
            .child(field(
                t!("dev.folder"),
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(if self.dir.is_some() { c.text } else { c.muted })
                            .child(folder),
                    )
                    .child(
                        Button::new("pick-folder")
                            .icon(IconName::Folder)
                            .label(t!("dev.choose"))
                            .on_click(cx.listener(|this, _, window, cx| this.pick_dir(window, cx))),
                    ),
                cx,
            ))
            .child(field(
                t!("new_instance.minecraft"),
                Dropdown::new(
                    "create-minecraft",
                    versions,
                    self.minecraft.clone(),
                    move |v, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.minecraft = Some(v);
                            cx.notify();
                        });
                    },
                )
                .width(width)
                .placeholder(t!("new_instance.loading").to_string())
                .searchable(&self.search),
                cx,
            ))
            .child(field(
                t!("new_instance.loader"),
                Dropdown::new(
                    "create-loader",
                    loaders,
                    Some(self.loader.to_string().into()),
                    move |v, _, cx| {
                        let _ = pick_loader.update(cx, |this, cx| {
                            this.loader = v.parse().unwrap_or(0);
                            cx.notify();
                        });
                    },
                )
                .width(width),
                cx,
            ))
            .when_some(self.error.clone(), |col, e| {
                col.child(div().text_color(c.warn).child(e))
            });
        let action = Button::new("create-project")
            .primary()
            .size(ButtonSize::Md)
            .disabled(self.busy)
            .label(if self.busy {
                t!("new_instance.creating")
            } else {
                t!("new_instance.create")
            })
            .on_click(cx.listener(|this, _, _, cx| this.create(cx)));
        dialog_shell(
            t!("dev.create"),
            t!("dev.create_description"),
            body,
            vec![cancel(), action],
            cx,
        )
    }
}

pub fn open_create(view: WeakEntity<DevView>, window: &mut Window, cx: &mut App) {
    let dialog = cx.new(|cx| CreateProject::new(view, window, cx));
    open(dialog.into(), 472., cx);
}
