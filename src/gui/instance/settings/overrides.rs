use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div, px,
};
use riven_format::{JavaChoice, LaunchCommands, LaunchSettings};
use rust_i18n::t;

use super::{Group, Input, InstanceSettings};
use crate::gui::settings::launch::Tweak;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Switch, TextArea, TextField, W_SEMIBOLD, h_flex, v_flex};

impl InstanceSettings {
    pub(super) fn texts(&self, group: Group, cx: &App) -> Vec<String> {
        self.fields
            .iter()
            .filter(|f| f.group == group)
            .map(|f| f.input.value(cx))
            .collect()
    }

    pub(super) fn is_overridden(&self, group: Group) -> bool {
        let o = &self.instance.overrides;
        match group {
            Group::Memory => o.memory.is_some(),
            Group::Java => o.java.is_some(),
            Group::JvmArgs => o.jvm_args.is_some(),
            Group::Window => o.window.is_some(),
            Group::Commands => o.commands.is_some(),
        }
    }

    /// Starts overriding a group from the launcher's current value, or drops the override.
    fn toggle(
        &mut self,
        group: Group,
        on: bool,
        global: &LaunchSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let o = &mut self.instance.overrides;
        match group {
            Group::Memory => {
                o.memory = on.then_some(global.memory);
                let shown = o.memory.unwrap_or(global.memory);
                self.memory.update(cx, |m, cx| m.set(shown, window, cx));
            }
            Group::Java => o.java = on.then(|| global.java.clone()),
            Group::JvmArgs => o.jvm_args = on.then(|| global.jvm_args.clone()),
            Group::Window => o.window = on.then_some(global.window),
            Group::Commands => o.commands = on.then(|| global.commands.clone()),
        }
        self.save(cx);
    }

    fn inherited(group: Group, global: &LaunchSettings) -> String {
        match group {
            Group::Memory => format!("{}–{} MB", global.memory.min, global.memory.max),
            Group::Java => match &global.java {
                JavaChoice::Auto => t!("instance_settings.java_auto").into(),
                JavaChoice::Path { path } => path.clone(),
            },
            Group::JvmArgs if global.jvm_args.is_empty() => t!("instance_settings.none").into(),
            Group::JvmArgs => global.jvm_args.join(" "),
            Group::Window => format!("{}×{}", global.window.width, global.window.height),
            Group::Commands => {
                let c = &global.commands;
                if *c == LaunchCommands::default() {
                    t!("instance_settings.none").into()
                } else {
                    t!("instance_settings.custom").into()
                }
            }
        }
    }

    /// The single-line fields of a group side by side.
    fn field_row(&self, group: Group, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        h_flex()
            .flex_wrap()
            .items_start()
            .gap(px(16.))
            .children(self.fields.iter().filter(|f| f.group == group).map(|f| {
                let input = match &f.input {
                    Input::Line(s) => TextField::new(s).into_any_element(),
                    Input::Area(s) => TextArea::new(s).into_any_element(),
                };
                v_flex()
                    .flex_1()
                    .min_w(px(160.))
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(f.label.clone()),
                    )
                    .child(input)
            }))
            .into_any_element()
    }

    pub(super) fn render_group(
        &self,
        group: Group,
        title: SharedString,
        global: &LaunchSettings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let on = self.is_overridden(group);
        let global_for_toggle = global.clone();
        let view = cx.entity().downgrade();
        let label = |text: SharedString| div().text_size(px(12.)).text_color(c.muted).child(text);
        let body: AnyElement = match group {
            Group::Java => self.java.clone().into_any_element(),
            Group::Memory => self.memory.clone().into_any_element(),
            Group::JvmArgs | Group::Commands => v_flex()
                .gap(px(12.))
                .children(self.fields.iter().filter(|f| f.group == group).map(|f| {
                    let input = match &f.input {
                        Input::Area(s) => TextArea::new(s).into_any_element(),
                        Input::Line(s) => TextField::new(s).into_any_element(),
                    };
                    v_flex()
                        .gap(px(6.))
                        .child(label(f.label.clone()))
                        .child(input)
                }))
                .when(
                    group == Group::Commands && cfg!(target_os = "linux"),
                    |col| {
                        let commands = self.instance.overrides.commands.clone().unwrap_or_default();
                        col.children(Tweak::ALL.map(|tweak| {
                            let view = view.clone();
                            tweak
                                .switch("instance", &commands)
                                .label(tweak.title())
                                .on_change(move |on, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        if let Some(c) = &mut this.instance.overrides.commands {
                                            tweak.set(c, on);
                                        }
                                        this.save(cx);
                                    });
                                })
                        }))
                    },
                )
                .into_any_element(),
            Group::Window => {
                let fullscreen = self.instance.overrides.window.is_some_and(|w| w.fullscreen);
                let toggle = cx.entity().downgrade();
                v_flex()
                    .gap(px(14.))
                    .child(self.field_row(group, cx))
                    .child(
                        Switch::new("override-fullscreen", fullscreen)
                            .label(t!("settings.window_fullscreen").to_string())
                            .on_change(move |on, _, cx| {
                                let _ = toggle.update(cx, |this, cx| {
                                    if let Some(w) = &mut this.instance.overrides.window {
                                        w.fullscreen = on;
                                    }
                                    this.save(cx);
                                });
                            }),
                    )
                    .into_any_element()
            }
        };
        v_flex()
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .child(
                h_flex()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .when(on, |h| h.border_b_1().border_color(c.border))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(W_SEMIBOLD)
                            .text_size(px(14.))
                            .child(title.clone()),
                    )
                    .when(!on, |h| {
                        h.child(div().max_w(px(320.)).text_color(c.muted).truncate().child(
                            format!(
                                "{} {}",
                                t!("instance_settings.inherited"),
                                Self::inherited(group, global)
                            ),
                        ))
                    })
                    .child(
                        Switch::new(SharedString::from(format!("override-{}", group as u8)), on)
                            .label(t!("instance_settings.override").to_string())
                            .accessible(format!("{} {title}", t!("instance_settings.override")))
                            .on_change(move |on, window, cx| {
                                let global = global_for_toggle.clone();
                                let _ = view.update(cx, |this, cx| {
                                    this.toggle(group, on, &global, window, cx)
                                });
                            }),
                    ),
            )
            .when(on, |this| {
                this.child(div().px(px(16.)).py(px(12.)).child(body))
            })
    }

    pub(super) fn group_title(group: Group) -> SharedString {
        match group {
            Group::Memory => t!("settings.memory"),
            Group::Java => t!("instance_settings.java_runtime"),
            Group::JvmArgs => t!("settings.jvm_args"),
            Group::Window => t!("settings.window"),
            Group::Commands => t!("instance_settings.commands"),
        }
        .into()
    }
}
