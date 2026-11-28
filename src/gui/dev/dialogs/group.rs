use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, WeakEntity, Window, div, px,
};
use gpui_base::input::InputState;
use riven_build::author::{self};
use rust_i18n::t;

use super::{cancel, close};
use crate::gui::dev::DevView;
use crate::gui::widgets::dialog::{dialog_shell_help, field, open};
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, TextField, v_flex};

/// Creating a group, or changing an existing one's name, description and default.
pub struct GroupForm {
    view: WeakEntity<DevView>,
    existing: Option<String>,
    id: Entity<InputState>,
    name: Entity<InputState>,
    description: Entity<InputState>,
    default: bool,
    error: Option<SharedString>,
}

fn valid_group_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

impl GroupForm {
    fn submit(&mut self, cx: &mut Context<Self>) {
        let id = self.id.read(cx).value().trim().to_string();
        let name = self.name.read(cx).value().trim().to_string();
        let description = self.description.read(cx).value().trim().to_string();
        if !valid_group_id(&id) {
            self.error = Some(t!("dev.group_bad_id").into());
            cx.notify();
            return;
        }
        let group = riven_format::Group {
            name: if name.is_empty() { id.clone() } else { name },
            id,
            description: (!description.is_empty()).then_some(description),
            default: self.default,
        };
        let existing = self.existing.is_some();
        let failed = self
            .view
            .update(cx, |view, cx| {
                view.edit(
                    |p| {
                        if existing {
                            author::update_group(p, group)
                        } else {
                            author::add_group(p, group)
                        }
                    },
                    cx,
                );
                view.error.take()
            })
            .ok()
            .flatten();
        match failed {
            Some(e) => {
                self.error = Some(e);
                cx.notify();
            }
            None => close(cx),
        }
    }
}

impl Render for GroupForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let view = cx.entity().downgrade();
        let body = v_flex()
            .gap(px(14.))
            .when(self.existing.is_none(), |col| {
                col.child(field(t!("dev.group_id"), TextField::new(&self.id), cx))
            })
            .child(field(t!("dev.group_name"), TextField::new(&self.name), cx))
            .child(field(
                t!("dev.group_description"),
                TextField::new(&self.description),
                cx,
            ))
            .child(
                moonglass::Switch::new("group-form-default", self.default)
                    .label(t!("dev.group_default").to_string())
                    .on_change(move |on, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.default = on;
                            cx.notify();
                        });
                    }),
            )
            .when_some(self.error.clone(), |col, e| {
                col.child(div().text_color(c.warn).child(e))
            });
        let action = Button::new("group-save")
            .primary()
            .size(ButtonSize::Md)
            .label(if self.existing.is_some() {
                t!("dev.save")
            } else {
                t!("dev.group_add")
            })
            .on_click(cx.listener(|this, _, _, cx| this.submit(cx)));
        let title = if self.existing.is_some() {
            t!("dev.group_edit")
        } else {
            t!("dev.group_add")
        };
        dialog_shell_help(
            title,
            "cli/authoring#riven-group",
            t!("dev.groups_hint"),
            body,
            vec![cancel(), action],
            cx,
        )
    }
}

pub fn open_group(
    view: WeakEntity<DevView>,
    group: Option<riven_format::Group>,
    window: &mut Window,
    cx: &mut App,
) {
    let dialog = cx.new(|cx| {
        let values = [
            group.as_ref().map(|g| g.id.clone()).unwrap_or_default(),
            group.as_ref().map(|g| g.name.clone()).unwrap_or_default(),
            group
                .as_ref()
                .and_then(|g| g.description.clone())
                .unwrap_or_default(),
        ];
        let [id, name, description] =
            values.map(|value| cx.new(|cx| InputState::new(window, cx).default_value(value)));
        let first = if group.is_some() { &name } else { &id };
        first.update(cx, |s, cx| s.focus(window, cx));
        GroupForm {
            view,
            existing: group.as_ref().map(|g| g.id.clone()),
            default: group.as_ref().is_some_and(|g| g.default),
            id,
            name,
            description,
            error: None,
        }
    });
    open(dialog.into(), 460., cx);
}
