use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px,
};
use riven_build::author::AuthorError;
use riven_build::author::pull::Drift;
use riven_build::import::Scope;
use riven_build::workspace::Workspace;
use rust_i18n::t;

use super::{cancel, close};
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::dev::DevView;
use crate::gui::widgets::dialog::{dialog_shell, open};
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, Dropdown, IconName, MenuItem, h_flex, v_flex};

/// "Take configs": files the test instance changed or created, copied back into `overrides/`.
pub struct PullConfigs {
    view: WeakEntity<DevView>,
    workspace: Option<Workspace>,
    game_dir: Option<PathBuf>,
    found: Option<Result<Vec<Drift>, SharedString>>,
    picked: Vec<bool>,
    /// Where new files go: `common` or `client`.
    new_scope: Scope,
}

impl PullConfigs {
    fn new(view: WeakEntity<DevView>, cx: &mut Context<Self>) -> Self {
        let workspace = view.upgrade().and_then(|v| v.read(cx).project.clone());
        let game_dir = view
            .upgrade()
            .and_then(|v| v.read(cx).test_instance())
            .and_then(|id| {
                let state = AppState::global(cx);
                let store = state.read(cx).store.clone()?;
                Some(store.game_dir(&id))
            });
        if let (Some(ws), Some(dir)) = (workspace.clone(), game_dir.clone()) {
            cx.spawn(async move |this, cx| {
                let found = runtime::blocking(move || riven_build::author::pull::drift(&ws, &dir))
                    .await
                    .unwrap_or_else(|_| Err(AuthorError::NoDataDir));
                let _ = this.update(cx, |this, cx| {
                    match found {
                        Ok(found) => {
                            this.picked = found.iter().map(|d| !d.new).collect();
                            this.found = Some(Ok(found));
                        }
                        Err(e) => this.found = Some(Err(e.to_string().into())),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        Self {
            view,
            workspace,
            game_dir,
            found: None,
            picked: Vec::new(),
            new_scope: Scope::Common,
        }
    }

    fn take(&mut self, cx: &mut Context<Self>) {
        let (Some(ws), Some(dir), Some(Ok(found))) = (&self.workspace, &self.game_dir, &self.found)
        else {
            return;
        };
        let picked: Vec<Drift> = found
            .iter()
            .zip(&self.picked)
            .filter(|(_, on)| **on)
            .map(|(d, _)| Drift {
                scope: if d.new && d.scope == Scope::Common {
                    self.new_scope
                } else {
                    d.scope
                },
                ..d.clone()
            })
            .collect();
        match riven_build::author::pull::take(ws, dir, &picked) {
            Ok(n) => {
                let _ = self.view.update(cx, |view, cx| {
                    view.refresh_tree(cx);
                    view.refresh_git(cx);
                    view.notice = Some(t!("dev.pulled", n = n).into());
                    cx.notify();
                });
                close(cx);
            }
            Err(e) => {
                self.found = Some(Err(e.to_string().into()));
                cx.notify();
            }
        }
    }
}

impl Render for PullConfigs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let c = theme.colors;
        let mono = theme.mono.clone();
        let count = self.picked.iter().filter(|p| **p).count();
        let body: AnyElement = match &self.found {
            None => div()
                .text_color(c.muted)
                .child(t!("dev.pull_reading").to_string())
                .into_any_element(),
            Some(Err(e)) => div().text_color(c.warn).child(e.clone()).into_any_element(),
            Some(Ok(found)) if found.is_empty() => div()
                .text_color(c.muted)
                .child(t!("dev.pull_none").to_string())
                .into_any_element(),
            Some(Ok(found)) => {
                let rows = found.iter().enumerate().map(|(i, d)| {
                    let on = self.picked.get(i).copied().unwrap_or(false);
                    let badge = if d.new {
                        t!("dev.pull_new").to_string()
                    } else {
                        d.scope.dir().to_owned()
                    };
                    h_flex()
                        .id(("pull-row", i))
                        .h(px(26.))
                        .px(px(8.))
                        .gap(px(10.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(|s| s.bg(c.row))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) = this.picked.get_mut(i) {
                                *p = !*p;
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .size(px(15.))
                                .flex_none()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(if on { c.accent } else { c.border })
                                .when(on, |d| d.bg(c.accent))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(on, |d| {
                                    d.child(
                                        moonglass::icon(IconName::Check, c.on_accent).size(px(11.)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(mono.clone())
                                .text_size(px(12.))
                                .child(d.path.to_string()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(if d.new { c.ok } else { c.warn })
                                .child(badge),
                        )
                });
                let all = found.len();
                let any_new = found.iter().any(|d| d.new);
                let view = cx.entity().downgrade();
                v_flex()
                    .gap(px(10.))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(
                                Button::new("pull-all")
                                    .size(ButtonSize::Xs)
                                    .label(t!("dev.pull_all"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.picked = vec![true; all];
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("pull-changed")
                                    .size(ButtonSize::Xs)
                                    .label(t!("dev.pull_changed"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(Ok(found)) = &this.found {
                                            this.picked = found.iter().map(|d| !d.new).collect();
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(div().flex_1())
                            .when(any_new, |row| {
                                row.child(
                                    div()
                                        .text_color(c.muted)
                                        .child(t!("dev.pull_new_to").to_string()),
                                )
                                .child(
                                    Dropdown::new(
                                        "pull-scope",
                                        vec![
                                            MenuItem::new("common", "common"),
                                            MenuItem::new("client", "client"),
                                        ],
                                        Some(self.new_scope.dir().into()),
                                        move |v, _, cx| {
                                            let _ = view.update(cx, |this, cx| {
                                                this.new_scope = if v.as_ref() == "client" {
                                                    Scope::Client
                                                } else {
                                                    Scope::Common
                                                };
                                                cx.notify();
                                            });
                                        },
                                    )
                                    .width(px(120.)),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .id("pull-list")
                            .max_h(px(360.))
                            .overflow_y_scroll()
                            .gap(px(1.))
                            .children(rows),
                    )
                    .into_any_element()
            }
        };
        let action = Button::new("pull-take")
            .primary()
            .size(ButtonSize::Md)
            .label(t!("dev.pull_take", n = count))
            .disabled(count == 0)
            .on_click(cx.listener(|this, _, _, cx| this.take(cx)));
        dialog_shell(
            t!("dev.pull"),
            t!("dev.pull_description"),
            body,
            vec![cancel(), action],
            cx,
        )
    }
}

pub fn open_pull(view: WeakEntity<DevView>, _: &mut Window, cx: &mut App) {
    let dialog = cx.new(|cx| PullConfigs::new(view, cx));
    open(dialog.into(), 620., cx);
}
