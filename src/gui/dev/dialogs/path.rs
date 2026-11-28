use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, WeakEntity, Window, div, px,
};
use gpui_base::input::{InputEvent, InputState};
use riven_build::workspace::{OVERRIDE_SIDES, OVERRIDES};
use rust_i18n::t;

use super::{cancel, close};
use crate::gui::common::pick;
use crate::gui::dev::DevView;
use crate::gui::widgets::dialog::{dialog_shell_help, field, open};
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    Button, ButtonSize, Dropdown, IconName, MenuItem, Tabs, TextField, h_flex, v_flex,
};

/// "New file" / "New folder": a side, a folder already there and a name.
pub struct NewPath {
    view: WeakEntity<DevView>,
    folder: bool,
    side: usize,
    /// Within the side; empty for its top.
    dir: String,
    /// Every folder of each side, relative to it.
    folders: [Vec<String>; 3],
    input: Entity<InputState>,
    error: Option<SharedString>,
    _input: Subscription,
}

impl NewPath {
    fn base(&self) -> String {
        let side = OVERRIDE_SIDES[self.side];
        if self.dir.is_empty() {
            format!("{OVERRIDES}/{side}")
        } else {
            format!("{OVERRIDES}/{side}/{}", self.dir)
        }
    }

    fn path(&self, cx: &App) -> String {
        let name = self
            .input
            .read(cx)
            .value()
            .trim()
            .trim_matches('/')
            .to_string();
        format!("{}/{name}", self.base())
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        if self.input.read(cx).value().trim().is_empty() {
            return;
        }
        let path = self.path(cx);
        let folder = self.folder;
        let result = self
            .view
            .update(cx, |view, cx| view.create_path(&path, folder, cx))
            .unwrap_or(Ok(()));
        match result {
            Ok(()) => close(cx),
            Err(e) => {
                self.error = Some(e.into());
                cx.notify();
            }
        }
    }

    /// Copies files from disk into the chosen folder.
    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let base = self.base();
        cx.spawn_in(window, async move |this, cx| {
            let paths = pick::files("", &[], true).await;
            if paths.is_empty() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                let result = this
                    .view
                    .update(cx, |view, cx| view.import_files(&paths, &base, cx))
                    .unwrap_or(Ok(()));
                match result {
                    Ok(()) => close(cx),
                    Err(e) => {
                        this.error = Some(e.into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

impl Render for NewPath {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let view = cx.entity().downgrade();
        let sides = Tabs::new(
            "new-path-side",
            vec![
                t!("dev.overrides_common").into(),
                t!("dev.overrides_client").into(),
                t!("dev.overrides_server").into(),
            ],
            self.side,
            {
                let view = view.clone();
                move |ix, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.side = ix;
                        if !this.folders[ix].contains(&this.dir) {
                            this.dir.clear();
                        }
                        cx.notify();
                    });
                }
            },
        );
        let folders: Vec<MenuItem> = std::iter::once(MenuItem::new("", t!("dev.top_folder")))
            .chain(
                self.folders[self.side]
                    .iter()
                    .map(|f| MenuItem::new(f.clone(), f.clone())),
            )
            .collect();
        let pick_dir = view.clone();
        let body = v_flex()
            .gap(px(12.))
            .child(field(t!("dev.new_side"), h_flex().child(sides), cx))
            .child(field(
                t!("dev.new_in"),
                Dropdown::new(
                    "new-path-dir",
                    folders,
                    Some(self.dir.clone().into()),
                    move |v, _, cx| {
                        let _ = pick_dir.update(cx, |this, cx| {
                            this.dir = v.to_string();
                            cx.notify();
                        });
                    },
                )
                .width(px(432.)),
                cx,
            ))
            .child(field(t!("dev.new_name"), TextField::new(&self.input), cx))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .font_family(cx.theme().mono.clone())
                    .child(self.path(cx)),
            )
            .when_some(self.error.clone(), |col, e| {
                col.child(div().text_color(c.warn).child(e))
            });
        let action = Button::new("new-path-create")
            .primary()
            .size(ButtonSize::Md)
            .label(t!("new_instance.create"))
            .disabled(self.input.read(cx).value().trim().is_empty())
            .on_click(cx.listener(|this, _, _, cx| this.create(cx)));
        let mut buttons = vec![cancel()];
        if !self.folder {
            buttons.insert(
                0,
                Button::new("new-path-import")
                    .ghost()
                    .size(ButtonSize::Md)
                    .icon(IconName::Upload)
                    .label(t!("dev.import_files"))
                    .on_click(cx.listener(|this, _, window, cx| this.import(window, cx))),
            );
        }
        buttons.push(action);
        let title = if self.folder {
            t!("dev.new_folder")
        } else {
            t!("dev.new_file")
        };
        dialog_shell_help(
            title,
            "cli/overview#the-project",
            t!("dev.new_path_hint"),
            body,
            buttons,
            cx,
        )
    }
}

/// Opens "New file" or "New folder" on the folder `start` (`overrides/<side>/<dir>/`).
pub fn open_new_path(
    view: WeakEntity<DevView>,
    start: String,
    folder: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let mut folders: [Vec<String>; 3] = Default::default();
    if let Some(ws) = view.upgrade().and_then(|v| v.read(cx).workspace()) {
        for entry in ws.overrides().unwrap_or_default() {
            if !entry.dir {
                continue;
            }
            let rest = entry.path.as_str().strip_prefix(OVERRIDES).unwrap_or("");
            let mut parts = rest.trim_start_matches('/').splitn(2, '/');
            let side = parts.next().unwrap_or("");
            if let (Some(ix), Some(dir)) =
                (OVERRIDE_SIDES.iter().position(|s| *s == side), parts.next())
            {
                folders[ix].push(dir.to_owned());
            }
        }
    }
    let rest = start
        .strip_prefix(OVERRIDES)
        .unwrap_or("")
        .trim_matches('/')
        .to_owned();
    let mut parts = rest.splitn(2, '/');
    let side = OVERRIDE_SIDES
        .iter()
        .position(|s| Some(*s) == parts.next())
        .unwrap_or(0);
    let dir = parts.next().unwrap_or("").to_owned();
    let dialog = cx.new(|cx| {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if folder { "config" } else { "options.txt" })
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        let _input =
            cx.subscribe(
                &input,
                |this: &mut NewPath, _, event: &InputEvent, cx| match event {
                    InputEvent::PressEnter { .. } => this.create(cx),
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    _ => {}
                },
            );
        NewPath {
            view,
            folder,
            side,
            dir,
            folders,
            input,
            error: None,
            _input,
        }
    });
    open(dialog.into(), 480., cx);
}
