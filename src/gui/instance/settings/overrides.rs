use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div, px,
};
use riven_format::{JavaChoice, LaunchCommands, LaunchSettings};
use rust_i18n::t;

use super::{Group, InstanceSettings, launcher};
use crate::gui::common::state::AppState;
use crate::gui::settings::launch::{self as launch_settings, EnvRow};
use crate::gui::settings::{card_bg, edge, link};
use crate::gui::widgets::java_picker;
use crate::gui::widgets::memory_slider::amount;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Tabs, TextArea, TextField, W_SEMIBOLD, h_flex, v_flex};

/// The launcher-or-own switch, wide enough for both labels in bold.
const SWITCH_WIDTH: f32 = 230.;

impl InstanceSettings {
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

    /// Starts overriding a group from the launcher's current value, or drops the override;
    /// either way the fields show what now applies.
    pub(super) fn set_own(
        &mut self,
        group: Group,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_overridden(group) == on {
            return;
        }
        let global = launcher(cx);
        let set = |input: &gpui::Entity<gpui_base::input::InputState>,
                   value: String,
                   window: &mut Window,
                   cx: &mut Context<Self>| {
            input.update(cx, |s, cx| s.set_value(value, window, cx));
        };
        let o = &mut self.instance.overrides;
        match group {
            Group::Memory => {
                o.memory = on.then_some(global.memory);
                self.memory_max = global.memory.max;
                let max = global.memory.max as f32;
                self.memory.update(cx, |m, cx| m.set_value(max, window, cx));
            }
            Group::Java => {
                o.java = on.then(|| global.java.clone());
                let java = global.java;
                self.java.update(cx, |j, cx| j.show(java, cx));
            }
            Group::JvmArgs => {
                o.jvm_args = on.then(|| global.jvm_args.clone());
                let args = global.jvm_args.join(" ");
                self.jvm_args
                    .update(cx, |s, cx| s.set_value(args, window, cx));
            }
            Group::Window => {
                o.window = on.then_some(global.window);
                set(&self.width, global.window.width.to_string(), window, cx);
                set(&self.height, global.window.height.to_string(), window, cx);
            }
            Group::Commands => {
                o.commands = on.then(|| global.commands.clone());
                let c = &global.commands;
                let opt = |v: &Option<String>| v.clone().unwrap_or_default();
                set(&self.pre_launch, opt(&c.pre_launch), window, cx);
                set(&self.wrapper, opt(&c.wrapper), window, cx);
                set(&self.post_exit, opt(&c.post_exit), window, cx);
                self.env = c
                    .env
                    .iter()
                    .map(|(k, v)| EnvRow::new(k, v, Self::store_fields, window, cx))
                    .collect();
            }
        }
        self.edited = false;
        self.save(cx);
    }

    /// What the launcher sets for a group, as an inherited card's summary says it.
    fn inherited(group: Group, global: &LaunchSettings) -> String {
        match group {
            Group::Memory => format!(
                "{} – {}",
                amount(global.memory.min),
                amount(global.memory.max)
            ),
            Group::Java => match &global.java {
                JavaChoice::Auto => t!("instance_settings.java_auto").into(),
                JavaChoice::Path { path } => path.clone(),
            },
            Group::JvmArgs if global.jvm_args.is_empty() => t!("instance_settings.none").into(),
            Group::JvmArgs => global.jvm_args.join(" "),
            Group::Window if global.window.fullscreen => t!("settings.window_full").into(),
            Group::Window => format!("{} × {}", global.window.width, global.window.height),
            Group::Commands if global.commands == LaunchCommands::default() => {
                t!("instance_settings.none").into()
            }
            Group::Commands => t!("instance_settings.custom").into(),
        }
    }

    /// The summary beside an overriding card's title.
    fn own_summary(&self, group: Group, cx: &App) -> String {
        let o = &self.instance.overrides;
        match group {
            Group::Memory => t!(
                "instance_settings.memory_own",
                amount = amount(self.memory_max)
            )
            .into(),
            Group::Java => String::new(),
            Group::JvmArgs => {
                let n = self.jvm_args.read(cx).value().split_whitespace().count();
                if n == 0 {
                    t!("instance_settings.none").into()
                } else {
                    t!("instance_settings.args_count", n = n).into()
                }
            }
            Group::Window => match o.window {
                Some(w) if w.fullscreen => t!("settings.window_full").into(),
                _ => format!(
                    "{} × {}",
                    self.width.read(cx).value().trim(),
                    self.height.read(cx).value().trim()
                ),
            },
            Group::Commands => t!("instance_settings.commands_own").into(),
        }
    }

    fn group_title(group: Group) -> String {
        match group {
            Group::Memory => t!("settings.memory"),
            Group::Java => t!("instance_settings.java"),
            Group::JvmArgs => t!("settings.jvm_args"),
            Group::Window => t!("settings.window"),
            Group::Commands => t!("instance_settings.commands"),
        }
        .into()
    }

    /// "Like the launcher", in a dashed box, with a way to the launcher's own settings.
    fn inherited_box(&self, group: Group, global: &LaunchSettings, cx: &App) -> AnyElement {
        let c = cx.theme().colors;
        let what = match group {
            Group::Java if global.java == JavaChoice::Auto => {
                match riven_launch::java::required_major(&self.instance.minecraft) {
                    Some(major) => t!("instance_settings.java_auto_needs", major = major).into(),
                    None => Self::inherited(group, global),
                }
            }
            _ => Self::inherited(group, global),
        };
        h_flex()
            .gap(px(10.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_dashed()
            .border_color(edge(cx))
            .bg(c.panel)
            .text_color(c.muted)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(W_SEMIBOLD)
                            .text_color(c.text2)
                            .child(t!("instance_settings.like_launcher").to_string()),
                    )
                    .child(div().min_w_0().truncate().child(format!("— {what}"))),
            )
            .child(div().flex_none().text_size(px(12.)).child(link(
                SharedString::from(format!("launcher-settings-{}", group as u8)),
                t!("instance_settings.launcher_settings"),
                |_, cx| {
                    AppState::global(cx).update(cx, |s, cx| {
                        s.close_modal(cx);
                        s.open_launch_settings = true;
                        s.navigate(crate::gui::common::state::Route::Settings, cx);
                    })
                },
                cx,
            )))
            .into_any_element()
    }

    /// A group's card: its title and summary, the launcher-or-own switch, then what applies.
    fn group_card(
        &self,
        group: Group,
        badge: Option<String>,
        own: Option<AnyElement>,
        global: &LaunchSettings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let on = self.is_overridden(group);
        let summary = if on {
            self.own_summary(group, cx)
        } else if group == Group::Java {
            String::new()
        } else {
            t!(
                "instance_settings.inherited_summary",
                value = Self::inherited(group, global)
            )
            .into()
        };
        let view = cx.entity().downgrade();
        // A fixed width, so the selected tab's bolder label never shifts the switch.
        let switch = div()
            .flex_none()
            .w(px(SWITCH_WIDTH))
            .p(px(2.))
            .rounded(px(8.))
            .border_1()
            .border_color(edge(cx))
            .bg(c.panel)
            .child(
                Tabs::new(
                    SharedString::from(format!("own-{}", group as u8)),
                    vec![
                        t!("instance_settings.like_launcher").into(),
                        t!("instance_settings.own").into(),
                    ],
                    usize::from(on),
                    move |i, window, cx| {
                        let _ = view.update(cx, |this, cx| this.set_own(group, i == 1, window, cx));
                    },
                )
                .fill(),
            );
        let head = h_flex()
            .gap(px(10.))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(14.))
                            .font_weight(W_SEMIBOLD)
                            .child(Self::group_title(group)),
                    )
                    .when_some(badge, |row, badge| {
                        row.child(
                            div()
                                .flex_none()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .bg(c.sel)
                                .text_size(px(11.))
                                .text_color(c.text2)
                                .child(badge),
                        )
                    })
                    .when(!summary.is_empty(), |row| {
                        row.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(c.muted)
                                .child(summary),
                        )
                    }),
            )
            .child(switch);
        let body = match (on, own) {
            (true, Some(own)) => Some(own),
            (false, _) if group == Group::Java => Some(self.inherited_box(group, global, cx)),
            _ => None,
        };
        v_flex()
            .gap(px(12.))
            .px(px(18.))
            .py(px(14.))
            .rounded(px(12.))
            .border_1()
            .border_color(if on { c.accent.opacity(0.45) } else { edge(cx) })
            .bg(card_bg(cx))
            .child(head)
            .children(body)
            .into_any_element()
    }

    fn java_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let (_, scanning) = java_picker::found(cx);
        v_flex()
            .gap(px(10.))
            .mx(px(-10.))
            .child(launch_settings::java_list(
                "instance-java",
                &self.java,
                &self.java_scroll,
                &[],
                None,
                cx,
            ))
            .child(
                h_flex()
                    .gap(px(8.))
                    .px(px(10.))
                    .child(div().flex_1().child(self.java.clone()))
                    .child(launch_settings::rescan_button(
                        "instance-rescan-java",
                        scanning,
                    )),
            )
            .into_any_element()
    }

    fn memory_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let min = self.instance.overrides.memory.map_or(0, |m| m.min);
        launch_settings::memory_bar(
            "instance-memory",
            &self.memory,
            self.memory_max,
            min,
            window,
            cx,
        )
    }

    fn window_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(game) = self.instance.overrides.window else {
            return div().into_any_element();
        };
        let view = cx.entity().downgrade();
        let parts = launch_settings::window_parts(
            "instance-window",
            &self.width,
            &self.height,
            game,
            Rc::new(move |w, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.instance.overrides.window = Some(w);
                    this.save(cx);
                });
            }),
            window,
            cx,
        );
        h_flex()
            .gap(px(20.))
            .child(parts.screen)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .child(parts.size)
                    .child(parts.fullscreen),
            )
            .into_any_element()
    }

    fn commands_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let field = |n: u32, label: String, input: &gpui::Entity<gpui_base::input::InputState>| {
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(5.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(format!("{n} · {label}")),
                )
                .child(TextField::new(input).font_family(mono.clone()))
        };
        let memory = self.instance.overrides.resolve(&launcher(cx)).memory;
        let wrapper = self.wrapper.read(cx).value().trim().to_string();
        let command = [
            wrapper,
            format!(
                "java -Xms{}M -Xmx{}M … net.minecraft.client.main.Main",
                memory.min, memory.max
            ),
        ]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        let view = cx.entity().downgrade();
        let added = view.clone();
        v_flex()
            .gap(px(10.))
            .child(
                h_flex()
                    .items_start()
                    .gap(px(8.))
                    .child(field(
                        1,
                        t!("instance_settings.pre_launch").into(),
                        &self.pre_launch,
                    ))
                    .child(field(2, t!("settings.wrapper").into(), &self.wrapper))
                    .child(field(
                        3,
                        t!("instance_settings.post_exit").into(),
                        &self.post_exit,
                    )),
            )
            .child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_dashed()
                    .border_color(edge(cx))
                    .bg(c.panel)
                    .font_family(mono.clone())
                    .text_size(px(11.5))
                    .text_color(c.muted)
                    .truncate()
                    .child(command),
            )
            .child(launch_settings::env_block(
                "instance",
                &self.env,
                move |window, cx| {
                    let _ = added.update(cx, |this, cx| {
                        this.env
                            .push(EnvRow::new("", "", Self::store_fields, window, cx));
                        cx.notify();
                    });
                },
                Rc::new(move |i, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.env.remove(i);
                        this.store_fields(cx);
                    });
                }),
                cx,
            ))
            .into_any_element()
    }

    /// The Java and Launch pages: a card per override group.
    pub(super) fn render_overrides(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let global = launcher(cx);
        let cards: Vec<AnyElement> = self
            .page
            .groups()
            .iter()
            .map(|&group| {
                let on = self.is_overridden(group);
                let (badge, own) = match group {
                    Group::Java => (
                        riven_launch::java::required_major(&self.instance.minecraft)
                            .map(|m| t!("instance_settings.java_needs", major = m).to_string()),
                        on.then(|| self.java_body(cx)),
                    ),
                    Group::Memory => (None, on.then(|| self.memory_body(window, cx))),
                    Group::JvmArgs => (
                        None,
                        on.then(|| TextArea::new(&self.jvm_args).into_any_element()),
                    ),
                    Group::Window => (None, on.then(|| self.window_body(window, cx))),
                    Group::Commands => (None, on.then(|| self.commands_body(cx))),
                };
                self.group_card(group, badge, own, &global, cx)
            })
            .collect();
        v_flex().gap(px(14.)).children(cards).into_any_element()
    }
}
