use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, WeakEntity, Window, div, img, px,
};
use gpui_base::Popover;
use gpui_base::input::{InputEvent, InputState};
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::ToastKind;
use moonglass::{
    Button, ButtonSize, Dropdown, IconName, MenuItem, Switch, Tabs, TextField, Tone, UiText as _,
    W_SEMIBOLD, chip, h_flex, icon, v_flex,
};

use crate::data::{Hit, INSTANCES};
use crate::instance::Kind;
use crate::shell::app::{Demo, initials, unavailable};

const SORTS: [&str; 2] = ["Relevance", "Most downloaded"];

/// "249.9M" → 249 900 000, to order made-up results by downloads.
fn downloads(text: &str) -> f64 {
    let (number, scale) = match text.chars().last() {
        Some('M') => (&text[..text.len() - 1], 1e6),
        Some('K') => (&text[..text.len() - 1], 1e3),
        _ => (text, 1.),
    };
    number.parse::<f64>().unwrap_or(0.) * scale
}

/// The Add dialog over a made-up "Modrinth": queue projects of any kind, then install them together.
pub struct AddDialog {
    demo: WeakEntity<Demo>,
    instance: usize,
    kind: Kind,
    query: Entity<InputState>,
    filter: String,
    sort: usize,
    queue: Vec<(Kind, usize)>,
    _query: Subscription,
}

impl AddDialog {
    pub fn new(
        demo: WeakEntity<Demo>,
        instance: usize,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("Search {} or paste a link", kind.noun()))
        });
        query.update(cx, |s, cx| s.focus(window, cx));
        let _query = cx.subscribe(&query, |this, input, event, cx| {
            if let InputEvent::Change = event {
                this.filter = input.read(cx).value().to_lowercase();
                cx.notify();
            }
        });
        Self {
            demo,
            instance,
            kind,
            query,
            filter: String::new(),
            sort: 0,
            queue: Vec::new(),
            _query,
        }
    }

    fn installed(&self, kind: Kind, ix: usize, cx: &Context<Self>) -> bool {
        self.demo
            .upgrade()
            .is_some_and(|d| d.read(cx).has(self.instance, kind, kind.hits()[ix].name))
    }

    fn toggle(&mut self, ix: usize, cx: &mut Context<Self>) {
        let item = (self.kind, ix);
        match self.queue.iter().position(|q| *q == item) {
            Some(at) => {
                self.queue.remove(at);
            }
            None => self.queue.push(item),
        }
        cx.notify();
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        let queue = std::mem::take(&mut self.queue);
        let n = queue.len();
        let (demo, instance) = (self.demo.clone(), self.instance);
        let _ = demo.update(cx, |demo, cx| {
            for (kind, ix) in queue {
                demo.add(instance, kind, &kind.hits()[ix], cx);
            }
        });
        moonglass::toast::show(ToastKind::Success, format!("Installed {n}"), cx);
        cx.notify();
    }

    fn render_hit(&self, ix: usize, hit: &Hit, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let installed = self.installed(self.kind, ix, cx);
        let queued = self.queue.contains(&(self.kind, ix));
        let action = match (installed, queued) {
            (true, _) => Button::new(("hit-action", ix))
                .ghost()
                .icon(IconName::Check)
                .label("Installed")
                .disabled(true),
            (false, true) => Button::new(("hit-action", ix))
                .primary()
                .icon(IconName::Check)
                .label("Queued"),
            (false, false) => Button::new(("hit-action", ix))
                .outline()
                .icon(IconName::Plus)
                .label("Add"),
        }
        .w(px(118.))
        .on_click(cx.listener(move |this, _, _, cx| this.toggle(ix, cx)));
        h_flex()
            .id(("hit", ix))
            .gap(px(10.))
            .pl(px(10.))
            .pr(px(8.))
            .h(px(60.))
            .flex_none()
            .rounded(px(10.))
            .hover(|row| row.bg(c.row))
            .child(
                div()
                    .size(px(40.))
                    .flex_none()
                    .rounded(px(8.))
                    .bg(c.sel)
                    .child(img(hit.icon).size(px(40.)).rounded(px(8.))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .child(div().font_weight(W_SEMIBOLD).truncate().child(hit.name))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .child(format!("↓ {}", hit.downloads)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.text2)
                            .truncate()
                            .child(hit.summary),
                    ),
            )
            .child(action)
            .into_any_element()
    }

    fn render_queue(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let trigger = Button::new("queue-open")
            .outline()
            .size(ButtonSize::Md)
            .child(format!("Queue · {}", self.queue.len()))
            .child(icon(IconName::ChevronUp, c.muted).size(px(12.)));
        let items = self.queue.clone();
        let this = cx.entity().downgrade();
        Popover::new("queue")
            .anchor(Anchor::BottomRight)
            .offset(px(6.))
            .trigger(trigger)
            .content(move |_, _, cx| {
                let c = cx.theme().colors;
                let rows = items.iter().enumerate().map(|(i, (kind, ix))| {
                    let item = (*kind, *ix);
                    let this = this.clone();
                    h_flex()
                        .gap(px(8.))
                        .px(px(8.))
                        .h(px(32.))
                        .rounded(px(6.))
                        .child(chip(kind.noun().trim_end_matches('s'), Tone::Muted, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(kind.hits()[*ix].name),
                        )
                        .child(
                            Button::new(("queue-remove", i))
                                .ghost()
                                .size(ButtonSize::Xs)
                                .icon(IconName::Close)
                                .on_click(move |_, _, cx| {
                                    let _ = this.update(cx, |this, cx| {
                                        this.queue.retain(|q| *q != item);
                                        cx.notify();
                                    });
                                }),
                        )
                });
                v_flex()
                    .ui_text(cx)
                    .w(px(300.))
                    .p(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .children(rows)
            })
            .into_any_element()
    }
}

impl Render for AddDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = cx.theme().colors;
        let instance = &INSTANCES[self.instance];
        let line = match instance.loader {
            Some((loader, version)) => {
                format!("Minecraft {} · {loader} {version}", instance.minecraft)
            }
            None => format!("Minecraft {}", instance.minecraft),
        };
        let counts: Vec<SharedString> = match self.demo.upgrade() {
            Some(demo) => Kind::ALL
                .iter()
                .map(|k| {
                    demo.read(cx)
                        .rows(self.instance, *k)
                        .len()
                        .to_string()
                        .into()
                })
                .collect(),
            None => Vec::new(),
        };
        let view = cx.entity().downgrade();
        let tabs = Tabs::new(
            "add-kind",
            vec!["Mods".into(), "Resource packs".into(), "Shaders".into()],
            self.kind.index(),
            {
                let view = view.clone();
                move |ix, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.kind = Kind::ALL[ix];
                        let hint = format!("Search {} or paste a link", this.kind.noun());
                        this.query.update(cx, |s, cx| {
                            s.set_value("", window, cx);
                            s.set_placeholder(hint, window, cx);
                        });
                        cx.notify();
                    });
                }
            },
        )
        .counts(counts);
        let mut hits: Vec<(usize, &Hit)> = self
            .kind
            .hits()
            .iter()
            .enumerate()
            .filter(|(_, h)| self.filter.is_empty() || h.name.to_lowercase().contains(&self.filter))
            .collect();
        if self.sort == 1 {
            hits.sort_by(|a, b| downloads(b.1.downloads).total_cmp(&downloads(a.1.downloads)));
        }
        let rows: Vec<AnyElement> = hits
            .into_iter()
            .map(|(ix, hit)| self.render_hit(ix, hit, cx))
            .collect();
        let empty = rows.is_empty();
        let sort = Dropdown::new(
            "add-sort",
            SORTS
                .iter()
                .enumerate()
                .map(|(i, s)| MenuItem::new(i.to_string(), *s))
                .collect(),
            Some(self.sort.to_string().into()),
            move |picked, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.sort = picked.parse().unwrap_or(0);
                    cx.notify();
                });
            },
        )
        .width(px(160.));
        let demo = self.demo.clone();
        let footer_right: AnyElement = if self.queue.is_empty() {
            Button::new("add-done")
                .outline()
                .size(ButtonSize::Md)
                .label("Done")
                .on_click(move |_, _, cx| {
                    let _ = demo.update(cx, |demo, cx| demo.close_modal(cx));
                })
                .into_any_element()
        } else {
            h_flex()
                .gap(px(12.))
                .child(self.render_queue(cx))
                .child(
                    Button::new("install-queue")
                        .primary()
                        .size(ButtonSize::Md)
                        .icon(IconName::Download)
                        .label(format!("Install {}", self.queue.len()))
                        .on_click(cx.listener(|this, _, _, cx| this.install(cx))),
                )
                .into_any_element()
        };
        v_flex()
            .child(
                h_flex()
                    .gap(px(14.))
                    .pl(px(24.))
                    .pr(px(16.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .child(
                        moonglass::tile(initials(instance.name), 36., 8., cx)
                            .text_color(c.accent)
                            .text_size(px(12.)),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(16.))
                                    .truncate()
                                    .child(format!("Add to “{}”", instance.name)),
                            )
                            .child(
                                div()
                                    .mt(px(3.))
                                    .font_family(cx.theme().mono.clone())
                                    .text_size(px(11.))
                                    .text_color(c.muted)
                                    .child(line),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .p(px(3.))
                            .rounded(px(9.))
                            .border_1()
                            .border_color(c.border)
                            .bg(c.panel)
                            .child(tabs),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .px(px(24.))
                    .pb(px(12.))
                    .child(
                        TextField::new(&self.query)
                            .leading(IconName::Search)
                            .clearable()
                            .flex_1(),
                    )
                    .child(sort)
                    .child(
                        Switch::new("add-compat", true)
                            .label(format!("Only for {}", instance.minecraft)),
                    ),
            )
            .child(
                div()
                    .id("hits")
                    .h(px(400.))
                    .px(px(16.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(c.border)
                    .overflow_y_scroll()
                    .children(rows)
                    .when(empty, |list| {
                        list.child(
                            div()
                                .pt(px(40.))
                                .text_center()
                                .text_color(c.muted)
                                .child("Nothing found. Try other words."),
                        )
                    }),
            )
            .child(
                h_flex()
                    .h(px(62.))
                    .gap(px(12.))
                    .pl(px(24.))
                    .pr(px(20.))
                    .border_t_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .child(
                        Button::new("from-file")
                            .outline()
                            .size(ButtonSize::Md)
                            .icon(IconName::Folder)
                            .label("From file…")
                            .on_click(|_, _, cx| unavailable("Adding files", cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child("or drop a .zip or .jar onto this window"),
                    )
                    .child(footer_right),
            )
    }
}
