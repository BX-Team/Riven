use std::collections::HashSet;
use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    px, relative,
};
use gpui_base::input::{InputEvent, InputState};
use riven_build::release::ship::ExportKind;
use riven_launch::instances::export::{self, Contents, Job, Label, Part, Pick};
use rust_i18n::t;

use super::InstanceSettings;
use crate::gui::common::labels;
use crate::gui::common::pick;
use crate::gui::common::runtime;
use crate::gui::settings::{card, checkbox, edge, link};
use crate::gui::widgets::dialog;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    self, Button, ButtonSize, IconName, TextField, W_SEMIBOLD, h_flex, icon, motion, v_flex,
};

const KINDS: [ExportKind; 3] = [ExportKind::Riven, ExportKind::Mrpack, ExportKind::Prism];

/// The parts the list offers, in order; the pack's own files are always in.
const PARTS: [Part; 9] = [
    Part::Pack,
    Part::Mods,
    Part::Configs,
    Part::Options,
    Part::Servers,
    Part::Worlds,
    Part::ResourcePacks,
    Part::ShaderPacks,
    Part::Screenshots,
];

enum Run {
    Idle,
    Running(PathBuf),
    Done(PathBuf),
    Failed(String),
}

/// The Export page: a format, what goes in, how the pack is named, and the file being written.
pub(super) struct ExportPanel {
    kind: ExportKind,
    name: Entity<InputState>,
    version: Entity<InputState>,
    contents: Option<Contents>,
    scanning: bool,
    pick: Pick,
    run: Run,
    _subs: [Subscription; 2],
}

impl ExportPanel {
    pub(super) fn new(
        name: String,
        version: String,
        window: &mut Window,
        cx: &mut Context<InstanceSettings>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let version = cx.new(|cx| InputState::new(window, cx).default_value(version));
        let changed = |_: &mut InstanceSettings,
                       _: Entity<InputState>,
                       event: &InputEvent,
                       cx: &mut Context<InstanceSettings>| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        };
        let subs = [
            cx.subscribe(&name, changed),
            cx.subscribe(&version, changed),
        ];
        Self {
            kind: ExportKind::Riven,
            name,
            version,
            contents: None,
            scanning: false,
            pick: Pick {
                parts: HashSet::from([Part::Mods, Part::Configs, Part::Options, Part::Servers]),
                worlds: HashSet::new(),
            },
            run: Run::Idle,
            _subs: subs,
        }
    }

    fn label(&self, cx: &App) -> Label {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        Label {
            name: Some(text(&self.name))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "pack".into()),
            version: Some(text(&self.version))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "1.0.0".into()),
        }
    }
}

fn kind_title(kind: ExportKind) -> String {
    match kind {
        ExportKind::Riven => t!("instance_settings.export_riven"),
        ExportKind::Mrpack => t!("instance_settings.export_mrpack"),
        ExportKind::Prism => t!("instance_settings.export_prism"),
    }
    .into()
}

fn kind_hint(kind: ExportKind) -> String {
    match kind {
        ExportKind::Riven => t!("instance_settings.export_riven_hint"),
        ExportKind::Mrpack => t!("instance_settings.export_mrpack_hint"),
        ExportKind::Prism => t!("instance_settings.export_prism_hint"),
    }
    .into()
}

fn kind_ext(kind: ExportKind) -> &'static str {
    match kind {
        ExportKind::Riven => "riven",
        ExportKind::Mrpack => "mrpack",
        ExportKind::Prism => "zip",
    }
}

impl InstanceSettings {
    /// Sorts the instance's files into parts once, reading the pack's links first.
    pub(super) fn scan_export(&mut self, cx: &mut Context<Self>) {
        if self.export.contents.is_some() || self.export.scanning {
            return;
        }
        self.export.scanning = true;
        let source = self.pack.as_ref().map(|p| p.state.source.clone());
        let (store, id) = (self.store.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let links = match source {
                Some(source) => runtime::spawn(async move {
                    let files = riven_sync::Store::default_location()?;
                    riven_sync::update::preview(&files, &riven_sources::client(), &source, None)
                        .await
                        .ok()
                })
                .await
                .ok()
                .flatten()
                .map(|release| export::release_links(&release))
                .unwrap_or_default(),
                None => Default::default(),
            };
            let contents = runtime::blocking(move || export::scan(&store, &id, &links))
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.export.scanning = false;
                this.export.contents = Some(contents);
                cx.notify();
            });
        })
        .detach();
    }

    fn run_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(contents) = self.export.contents.clone() else {
            return;
        };
        let label = self.export.label(cx);
        let kind = self.export.kind;
        let suggested = export::file_name(&label, kind);
        let (store, id, instance) = (self.store.clone(), self.id.clone(), self.instance.clone());
        let pick = self.export.pick.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Some(out) = pick::save(kind_title(kind), kind_ext(kind), &suggested).await else {
                return;
            };
            let target = out.clone();
            let _ = this.update(cx, |this, cx| {
                this.export.run = Run::Running(target);
                cx.notify();
            });
            let written = runtime::blocking({
                let out = out.clone();
                move || {
                    let job = Job {
                        instance: &instance,
                        contents: &contents,
                        pick: &pick,
                        kind,
                        label: &label,
                    };
                    export::export(&store, &id, &job, &out)
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.export.run = match written {
                    Ok(Ok(())) => Run::Done(out),
                    Ok(Err(e)) => Run::Failed(e.to_string()),
                    Err(_) => Run::Idle,
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn render_formats(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        div()
            .grid()
            .grid_cols(3)
            .gap(px(10.))
            .children(KINDS.iter().enumerate().map(|(i, &kind)| {
                let on = self.export.kind == kind;
                v_flex()
                    .id(("export-kind", i))
                    .gap(px(6.))
                    .px(px(14.))
                    .py(px(12.))
                    .rounded(px(12.))
                    .border_1()
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(c.accent.opacity(0.12))
                                .border_color(c.accent.opacity(0.6))
                        } else {
                            d.bg(crate::gui::settings::card_bg(cx))
                                .border_color(edge(cx))
                                .hover(|d| d.bg(c.row))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.export.kind = kind;
                        this.export.run = Run::Idle;
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(div().size(px(14.)).flex_none().rounded(px(7.)).map(|d| {
                                if on {
                                    d.border_4().border_color(c.accent)
                                } else {
                                    d.border_1().border_color(c.muted)
                                }
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(W_SEMIBOLD)
                                    .child(kind_title(kind)),
                            )
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(11.))
                                    .text_color(c.muted)
                                    .child(format!(".{}", kind_ext(kind))),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .line_height(relative(1.45))
                            .child(kind_hint(kind)),
                    )
            }))
            .into_any_element()
    }

    fn part_label(&self, part: Part) -> (String, String) {
        let (title, hint) = match part {
            Part::Pack => (
                t!("instance_settings.part_pack"),
                t!("instance_settings.part_pack_hint"),
            ),
            Part::Mods if self.from_pack => (
                t!("instance_settings.part_own_mods"),
                t!("instance_settings.part_own_mods_hint"),
            ),
            Part::Mods => (t!("instance.tabs.mods"), "".into()),
            Part::Configs if self.from_pack => (
                t!("instance_settings.part_configs"),
                t!("instance_settings.part_configs_pack_hint"),
            ),
            Part::Configs => (
                t!("instance_settings.part_configs"),
                t!("instance_settings.part_configs_hint"),
            ),
            Part::Options => (
                t!("instance_settings.part_options"),
                t!("instance_settings.part_options_hint"),
            ),
            Part::Servers => (t!("instance_settings.part_servers"), "".into()),
            Part::Worlds => (t!("instance.tabs.worlds"), "".into()),
            Part::ResourcePacks => (t!("instance.tabs.resourcepacks"), "".into()),
            Part::ShaderPacks => (
                t!("instance.tabs.shaders"),
                if self.from_pack {
                    t!("instance_settings.part_shaders_hint")
                } else {
                    "".into()
                },
            ),
            Part::Screenshots => (t!("instance.tabs.screenshots"), "".into()),
        };
        (title.into(), hint.into())
    }

    fn render_parts(&self, contents: &Contents, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let kind = self.export.kind;
        let pick = &self.export.pick;
        let worlds = contents.worlds();
        let rows: Vec<AnyElement> = PARTS
            .iter()
            .filter_map(|&part| {
                let (size, count) = contents.part(part);
                if count == 0 {
                    return None;
                }
                let on = part == Part::Pack || pick.parts.contains(&part);
                // Worlds left out show their whole size, as picking them would add it.
                let inside = if part == Part::Worlds && !on {
                    size
                } else {
                    contents.carried_part(kind, part, pick)
                };
                let size_text = if inside == 0 && size > 0 && part != Part::Worlds {
                    t!("instance_settings.part_linked").to_string()
                } else {
                    labels::human_size(inside)
                };
                let (title, hint) = self.part_label(part);
                let hint = match part {
                    Part::Worlds => t!(
                        "instance_settings.part_worlds_hint",
                        picked = pick.worlds.len(),
                        total = worlds.len()
                    )
                    .to_string(),
                    Part::Pack | Part::Mods | Part::Screenshots if hint.is_empty() => {
                        t!("instance_settings.part_files", n = count).to_string()
                    }
                    Part::Pack | Part::Mods => {
                        format!("{hint} · {}", t!("instance_settings.part_files", n = count))
                    }
                    _ => hint,
                };
                let label = h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(div().flex_none().font_weight(W_SEMIBOLD).child(title))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(hint),
                    );
                let size_el = div()
                    .flex_none()
                    .font_family(mono.clone())
                    .text_size(px(12.))
                    .text_color(if on { c.text2 } else { c.muted })
                    .child(size_text);
                let head = if part == Part::Pack {
                    h_flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .size(px(14.))
                                .flex_none()
                                .rounded(px(3.))
                                .bg(c.accent.opacity(0.5))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(IconName::Check, c.on_accent).size(px(11.))),
                        )
                        .child(label)
                        .into_any_element()
                } else {
                    let view = cx.entity().downgrade();
                    let all: HashSet<String> = worlds.keys().cloned().collect();
                    checkbox(
                        ("export-part", part as usize),
                        on,
                        label,
                        move |checked, _, cx| {
                            let all = all.clone();
                            let _ = view.update(cx, |this, cx| {
                                let pick = &mut this.export.pick;
                                if checked {
                                    pick.parts.insert(part);
                                    if part == Part::Worlds && pick.worlds.is_empty() {
                                        pick.worlds = all;
                                    }
                                } else {
                                    pick.parts.remove(&part);
                                }
                                cx.notify();
                            });
                        },
                        cx,
                    )
                    .into_any_element()
                };
                let world_list = (part == Part::Worlds && on).then(|| {
                    v_flex()
                        .gap(px(2.))
                        .ml(px(44.))
                        .mr(px(18.))
                        .mb(px(8.))
                        .pl(px(12.))
                        .border_l_1()
                        .border_color(edge(cx))
                        .children(worlds.iter().enumerate().map(|(i, (folder, size))| {
                            let view = cx.entity().downgrade();
                            let picked = pick.worlds.contains(folder);
                            let name = folder.clone();
                            h_flex()
                                .gap(px(10.))
                                .py(px(4.))
                                .child(div().flex_1().child(checkbox(
                                    ("export-world", i),
                                    picked,
                                    div().child(folder.clone()),
                                    move |checked, _, cx| {
                                        let name = name.clone();
                                        let _ = view.update(cx, |this, cx| {
                                            if checked {
                                                this.export.pick.worlds.insert(name);
                                            } else {
                                                this.export.pick.worlds.remove(&name);
                                            }
                                            cx.notify();
                                        });
                                    },
                                    cx,
                                )))
                                .child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(12.))
                                        .text_color(c.muted)
                                        .child(labels::human_size(*size)),
                                )
                        }))
                });
                Some(
                    v_flex()
                        .child(
                            h_flex()
                                .gap(px(12.))
                                .px(px(18.))
                                .py(px(8.))
                                .hover(|d| d.bg(c.row))
                                .child(div().flex_1().min_w_0().child(head))
                                .child(size_el),
                        )
                        .children(world_list)
                        .into_any_element(),
                )
            })
            .collect();
        card(12., vec![], cx)
            .py(px(4.))
            .children(rows)
            .into_any_element()
    }

    pub(super) fn render_export(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        if self.instance.loader.is_none() {
            return card(12., vec![], cx)
                .px(px(18.))
                .py(px(16.))
                .text_color(c.muted)
                .child(t!("instance_settings.export_vanilla").to_string())
                .into_any_element();
        }
        let parts = match &self.export.contents {
            Some(contents) => self.render_parts(contents, cx),
            None => card(12., vec![], cx)
                .child(
                    h_flex()
                        .gap(px(8.))
                        .px(px(18.))
                        .py(px(14.))
                        .text_color(c.muted)
                        .child(motion::spinner(
                            icon(IconName::Loader, c.muted).size(px(13.)),
                            cx,
                        ))
                        .child(t!("instance_settings.export_scanning").to_string()),
                )
                .into_any_element(),
        };
        let heading = |title: String, note: Option<String>| {
            h_flex()
                .items_baseline()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(W_SEMIBOLD)
                        .text_color(c.text2)
                        .child(title),
                )
                .when_some(note, |row, note| {
                    row.child(div().text_size(px(12.)).text_color(c.muted).child(note))
                })
        };
        v_flex()
            .gap(px(16.))
            .child(self.render_formats(cx))
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(heading(
                        t!("instance_settings.export_what").into(),
                        Some(t!("instance_settings.export_never").into()),
                    ))
                    .child(parts),
            )
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(heading(t!("instance_settings.export_label").into(), None))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(div().flex_1().child(dialog::field(
                                t!("new_instance.name").to_string(),
                                TextField::new(&self.export.name),
                                cx,
                            )))
                            .child(
                                div().w(px(200.)).child(dialog::field(
                                    t!("instance_settings.version").to_string(),
                                    TextField::new(&self.export.version)
                                        .font_family(cx.theme().mono.clone()),
                                    cx,
                                )),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The bar under the Export page: the file's size and name, its progress, or where it went.
    pub(super) fn render_export_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let panel = &self.export;
        let label = panel.label(cx);
        let file = export::file_name(&label, panel.kind);
        let ready = panel.contents.is_some() && self.instance.loader.is_some();
        let running = matches!(panel.run, Run::Running(_));
        let file_name = |p: &PathBuf| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let status: AnyElement = match &panel.run {
            Run::Running(path) => h_flex()
                .flex_1()
                .gap(px(10.))
                .text_color(c.text2)
                .child(motion::spinner(
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(t!("instance_settings.export_running", file = file_name(path)).to_string())
                .into_any_element(),
            Run::Done(path) => {
                let dir = path.parent().map(PathBuf::from);
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .text_color(c.ok)
                    .child(icon(IconName::Check, c.ok).size(px(16.)))
                    .child(div().min_w_0().truncate().child(
                        t!("instance_settings.export_done", file = file_name(path)).to_string(),
                    ))
                    .when_some(dir, |row, dir| {
                        row.child(div().flex_none().child(link(
                            "export-show",
                            t!("instance_settings.export_show"),
                            move |_, cx| cx.open_with_system(&dir),
                            cx,
                        )))
                    })
                    .into_any_element()
            }
            Run::Failed(e) => div()
                .flex_1()
                .min_w_0()
                .text_color(c.warn)
                .line_height(relative(1.4))
                .child(e.clone())
                .into_any_element(),
            Run::Idle => {
                let summary = panel.contents.as_ref().map(|contents| {
                    let size = contents.carried(panel.kind, &panel.pick);
                    let linked = contents.linked(panel.kind, &panel.pick);
                    let worlds = if panel.pick.parts.contains(&Part::Worlds) {
                        panel.pick.worlds.len()
                    } else {
                        0
                    };
                    let mut notes = Vec::new();
                    if linked > 0 {
                        notes.push(t!("instance_settings.export_linked", n = linked).to_string());
                    }
                    if worlds > 0 {
                        notes.push(t!("instance_settings.export_worlds", n = worlds).to_string());
                    }
                    (labels::human_size(size), notes.join(" · "))
                });
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .child(
                                div().font_weight(W_SEMIBOLD).child(
                                    summary
                                        .as_ref()
                                        .map_or_else(|| "…".into(), |s| format!("≈ {}", s.0)),
                                ),
                            )
                            .when_some(summary.filter(|s| !s.1.is_empty()), |row, s| {
                                row.child(
                                    div()
                                        .text_color(c.muted)
                                        .truncate()
                                        .child(format!("· {}", s.1)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .truncate()
                            .font_family(mono)
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .child(file),
                    )
                    .into_any_element()
            }
        };
        h_flex()
            .flex_none()
            .gap(px(14.))
            .px(px(28.))
            .py(px(12.))
            .border_t_1()
            .border_color(c.border)
            .bg(c.panel)
            .child(status)
            .child(
                Button::new("export-run")
                    .primary()
                    .size(ButtonSize::Md)
                    .icon(IconName::Download)
                    .label(if matches!(panel.run, Run::Done(_)) {
                        t!("instance_settings.export_again")
                    } else {
                        t!("instance_settings.export_button")
                    })
                    .loading(running)
                    .disabled(!ready || running)
                    .on_click(cx.listener(|this, _, window, cx| this.run_export(window, cx))),
            )
            .into_any_element()
    }
}
