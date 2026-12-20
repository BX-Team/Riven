use gpui::{
    AnyElement, App, Context, FontWeight, IntoElement, ParentElement as _, SharedString,
    Styled as _, div, px, relative,
};
use riven_format::{Loader, LoaderKind};
use riven_launch::LaunchError;
use riven_launch::instances::own::Migration;
use rust_i18n::t;

use super::InstanceSettings;
use crate::gui::common::state::{AppState, Route, in_main_window};
use crate::gui::common::{labels, meta, runtime};
use crate::gui::settings::{card, row};
use crate::gui::widgets::problem;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, Switch, h_flex, v_flex};

/// Names listed before the rest is only counted.
const SHOWN_NAMES: usize = 8;

/// A picked Minecraft or loader, waiting for the player to agree to what it does to the mods.
pub(super) struct Move {
    minecraft: String,
    loader: Option<Loader>,
    /// What happens to the mods, or why it could not be found out.
    plan: Result<Box<Migration>, SharedString>,
    switch_off: bool,
    copy: bool,
}

fn name_list(names: &[String]) -> String {
    let shown = names[..names.len().min(SHOWN_NAMES)].join(", ");
    match names.len().saturating_sub(SHOWN_NAMES) {
        0 => shown,
        n => t!("instance_settings.move_more", names = shown, n = n).into(),
    }
}

impl InstanceSettings {
    /// Looks up the loader's newest build for a picked version and what the version does to the mods;
    /// with mods to move, the player decides first.
    pub(super) fn change_version(
        &mut self,
        minecraft: String,
        loader: Option<LoaderKind>,
        cx: &mut Context<Self>,
    ) {
        self.moving = None;
        self.version_error = None;
        cx.notify();
        if self.changing_version {
            return;
        }
        if self.busy(cx) {
            self.version_error = Some(t!("instance.delete_running").into());
            return;
        }
        let same = minecraft == self.instance.minecraft
            && loader == self.instance.loader.as_ref().map(|l| l.kind);
        self.changing_version = true;
        let (store, id) = (self.store.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let mc = minecraft.clone();
            let found = runtime::spawn(async move {
                let loader = match loader {
                    Some(kind) => {
                        let version = meta::game_meta()
                            .loader_version(kind, &mc)
                            .await
                            .map_err(|e| e.to_string())?;
                        Some(Loader { kind, version })
                    }
                    None => None,
                };
                let plan = if same {
                    None
                } else {
                    Some(
                        Migration::plan(&store, &id, mc, loader.clone())
                            .await
                            .map_err(|e| problem::content_error(&e)),
                    )
                };
                Ok::<_, String>((loader, plan))
            })
            .await
            .unwrap_or_else(|_| Err("cancelled".into()));
            let _ = this.update(cx, |this, cx| {
                this.changing_version = false;
                match found {
                    Ok((loader, None)) => this.set_version(minecraft, loader, cx),
                    Ok((loader, Some(Ok(plan)))) if plan.is_empty() => {
                        this.set_version(minecraft, loader, cx)
                    }
                    Ok((loader, Some(plan))) => {
                        this.moving = Some(Move {
                            minecraft,
                            loader,
                            plan: plan.map(Box::new).map_err(Into::into),
                            switch_off: true,
                            copy: false,
                        });
                    }
                    Err(e) => this.version_error = Some(e.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Writes the version alone, leaving the mods as they are.
    pub(super) fn set_version(
        &mut self,
        minecraft: String,
        loader: Option<Loader>,
        cx: &mut Context<Self>,
    ) {
        let saved = self.store.load(&self.id).and_then(|mut fresh| {
            fresh.minecraft = minecraft;
            fresh.loader = loader;
            self.store.save(&self.id, &fresh)
        });
        if let Err(e) = saved {
            self.version_error = Some(e.to_string().into());
            cx.notify();
            return;
        }
        self.save(cx);
        self.load_builds(cx);
    }

    fn apply_move(&mut self, cx: &mut Context<Self>) {
        if self.busy(cx) {
            self.version_error = Some(t!("instance.delete_running").into());
            cx.notify();
            return;
        }
        let Some(moving) = self.moving.take() else {
            return;
        };
        let plan = match moving.plan {
            Ok(plan) => plan,
            Err(_) => return self.set_version(moving.minecraft, moving.loader, cx),
        };
        let copy = moving.copy.then(|| {
            let target = if moving.minecraft == self.instance.minecraft {
                labels::loader_or_vanilla(moving.loader.as_ref().map(|l| l.kind)).to_string()
            } else {
                moving.minecraft
            };
            format!("{} {target}", self.instance.name)
        });
        self.version_error = None;
        self.changing_version = true;
        cx.notify();
        let (store, id) = (self.store.clone(), self.id.clone());
        let switch_off = moving.switch_off;
        cx.spawn(async move |this, cx| {
            let from = id.clone();
            let moved =
                runtime::spawn(async move { plan.apply(&store, &from, copy, switch_off).await })
                    .await
                    .unwrap_or_else(|_| Err(LaunchError::Interrupted("cancelled".into())));
            // The window may be closed by now; the list and the mods tab still have to follow.
            cx.update(|cx| {
                AppState::global(cx).update(cx, |s, cx| {
                    *s.revisions.entry(id.clone()).or_default() += 1;
                    s.reload_instances(cx);
                })
            });
            let _ = this.update(cx, |this, cx| {
                this.changing_version = false;
                match moved {
                    Ok(new_id) if new_id != id => {
                        in_main_window(cx, move |window, cx| {
                            moonglass::dialog::close(window, cx);
                            AppState::global(cx)
                                .update(cx, |s, cx| s.navigate(Route::Instance(new_id), cx));
                        });
                    }
                    Ok(_) => {
                        this.save(cx);
                        this.load_builds(cx);
                    }
                    Err(e) => this.version_error = Some(e.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the picked version does to the mods, with the choices and the buttons under it.
    pub(super) fn render_move(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let moving = self.moving.as_ref()?;
        let c = cx.theme().colors;
        let target = format!(
            "Minecraft {} · {}",
            moving.minecraft,
            labels::loader_or_vanilla(moving.loader.as_ref().map(|l| l.kind))
        );
        let line = |text: String, cx: &App| {
            div()
                .text_color(cx.theme().colors.text2)
                .line_height(relative(1.45))
                .child(text)
        };
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        match &moving.plan {
            Err(e) => lines.push(line(
                t!("instance_settings.move_failed", error = e).into(),
                cx,
            )),
            Ok(plan) => {
                let mut list = |text: std::borrow::Cow<'_, str>, names: &[String]| {
                    if !names.is_empty() {
                        lines.push(line(format!("{text}: {}", name_list(names)), cx));
                    }
                };
                list(t!("instance_settings.move_added"), &plan.added());
                list(t!("instance_settings.move_stranded"), &plan.stranded);
                list(t!("instance_settings.move_dependents"), &plan.dependents);
                list(t!("instance_settings.move_unknown"), &plan.unknown);
                if plan.updated() > 0 {
                    lines.insert(
                        0,
                        line(
                            t!("instance_settings.move_updated", n = plan.updated()).into(),
                            cx,
                        ),
                    );
                }
                if !plan.stranded.is_empty() {
                    let view = cx.entity().downgrade();
                    rows.push(
                        row(
                            t!("instance_settings.move_switch_off").to_string(),
                            Some(t!("instance_settings.move_switch_off_hint").into()),
                            Switch::new("move-switch-off", moving.switch_off)
                                .large()
                                .accessible(t!("instance_settings.move_switch_off"))
                                .on_change(move |on, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        if let Some(moving) = &mut this.moving {
                                            moving.switch_off = on;
                                        }
                                        cx.notify();
                                    });
                                }),
                            cx,
                        )
                        .into_any_element(),
                    );
                }
                let view = cx.entity().downgrade();
                rows.push(
                    row(
                        t!("instance_settings.move_copy").to_string(),
                        Some(t!("instance_settings.move_copy_hint").into()),
                        Switch::new("move-copy", moving.copy)
                            .large()
                            .accessible(t!("instance_settings.move_copy"))
                            .on_change(move |on, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    if let Some(moving) = &mut this.moving {
                                        moving.copy = on;
                                    }
                                    cx.notify();
                                });
                            }),
                        cx,
                    )
                    .into_any_element(),
                );
            }
        }
        let action = if moving.plan.is_ok() {
            t!("instance_settings.move_apply")
        } else {
            t!("instance_settings.move_version_only")
        };
        let summary = v_flex()
            .gap(px(8.))
            .px(px(18.))
            .py(px(14.))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text)
                    .child(t!("instance_settings.move_title", target = target).to_string()),
            )
            .children(lines);
        let buttons = h_flex()
            .justify_end()
            .gap(px(8.))
            .px(px(18.))
            .py(px(12.))
            .child(
                Button::new("move-cancel")
                    .outline()
                    .size(ButtonSize::Md)
                    .label(t!("common.cancel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.moving = None;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("move-apply")
                    .primary()
                    .size(ButtonSize::Md)
                    .label(action)
                    .on_click(cx.listener(|this, _, _, cx| this.apply_move(cx))),
            );
        let mut all = vec![summary.into_any_element()];
        all.append(&mut rows);
        all.push(buttons.into_any_element());
        Some(card(12., all, cx).into_any_element())
    }
}
