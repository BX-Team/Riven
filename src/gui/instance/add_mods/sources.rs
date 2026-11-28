use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Styled as _, Window, div, px, relative,
};
use riven_format::Kind;
use rust_i18n::t;

use super::{AddMods, Host, Job, copy};
use crate::gui::common::pick;
use crate::gui::widgets::dialog;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, IconName, TextField, h_flex, v_flex};

impl AddMods {
    pub(super) fn add_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().trim().to_string();
        if link.is_empty() {
            return;
        }
        self.run(Job::Link(link.clone()), link, window, cx);
    }

    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, extensions) = match self.kind {
            Kind::Mod => (t!("pick.mods"), pick::JARS),
            _ => (t!("pick.archives"), pick::ARCHIVES),
        };
        cx.spawn_in(window, async move |this, cx| {
            let paths = pick::files(name, extensions, true).await;
            if paths.is_empty() {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.run(Job::Files(paths), "files".into(), window, cx)
            });
        })
        .detach();
    }

    pub(super) fn render_link(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let busy = self.installing.is_some();
        v_flex()
            .gap(px(12.))
            .max_w(px(620.))
            .child(dialog::field(
                t!("add_mods.link"),
                TextField::new(&self.link),
                cx,
            ))
            .child(
                div()
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(match self.host {
                        Host::Project(_) => t!("add_content.dev.link_about").into(),
                        Host::Instance { .. } => copy(self.kind, "link_about"),
                    }),
            )
            .child(
                h_flex().child(
                    Button::new("add-link")
                        .primary()
                        .icon(IconName::Plus)
                        .label(if busy {
                            t!("add_mods.installing")
                        } else {
                            t!("add_mods.install")
                        })
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| this.add_link(window, cx))),
                ),
            )
            .into_any_element()
    }

    pub(super) fn render_file(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let busy = self.installing.is_some();
        v_flex()
            .gap(px(12.))
            .max_w(px(620.))
            .child(
                div()
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(match self.host {
                        Host::Project(_) => t!("add_content.dev.file_about").into(),
                        Host::Instance { .. } => copy(self.kind, "file_about"),
                    }),
            )
            .child(
                h_flex().child(
                    Button::new("pick-files")
                        .primary()
                        .icon(IconName::Folder)
                        .label(if busy {
                            t!("add_mods.installing")
                        } else {
                            t!("add_mods.pick")
                        })
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| this.pick_files(window, cx))),
                ),
            )
            .into_any_element()
    }
}
