use std::path::PathBuf;
use std::rc::Rc;

use crate::gui::widgets::markdown::Described;
use crate::gui::widgets::modrinth::{
    HIT_HEIGHT, PARALLEL_ICONS, RESULTS, SEARCH_DELAY, compact, logo,
};
use futures_util::{StreamExt as _, stream};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, uniform_list,
};
use riven_sources::{Hit, Source as _};
use rust_i18n::t;

use super::{AddMods, DETAILS_WIDTH, Job, Page, Shown, modrinth, mods};
use crate::gui::common::runtime;
use moonglass::theme::ActiveTheme as _;
use moonglass::{IconName, TextField, h_flex, icon, motion, scrollbar, v_flex};

impl AddMods {
    /// Searches Modrinth shortly after typing stops; an empty query lists popular mods.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.target.clone() else {
            return;
        };
        self.search_serial += 1;
        let serial = self.search_serial;
        let query = self.query.read(cx).value().trim().to_string();
        self.searching = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            if !matches!(
                this.read_with(cx, |this, _| this.search_serial == serial),
                Ok(true)
            ) {
                return;
            }
            let found =
                runtime::spawn(async move { modrinth().search(&query, &target, RESULTS).await })
                    .await
                    .unwrap_or_else(|_| Ok(vec![]));
            let hits = match found {
                Ok(hits) => hits,
                Err(e) => {
                    let _ = this.update(cx, |this, cx| {
                        if this.search_serial == serial {
                            this.searching = false;
                            this.status = Some((true, e.to_string().into()));
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            let wanted: Vec<(String, String)> = hits
                .iter()
                .filter_map(|h| Some((h.id.clone(), h.icon_url.clone()?)))
                .collect();
            let current = this.update(cx, |this, cx| {
                if this.search_serial != serial {
                    return false;
                }
                this.searching = false;
                let first = hits.first().cloned();
                this.hits = hits;
                if this.focus.is_none()
                    && let Some(hit) = first
                {
                    this.show(hit, cx);
                }
                cx.notify();
                true
            });
            if !matches!(current, Ok(true)) {
                return;
            }
            let Some(dir) = mods::cache_dir().map(|d| d.join("icons")) else {
                return;
            };
            let icons: Vec<(String, PathBuf)> = runtime::spawn(async move {
                stream::iter(wanted)
                    .map(|(id, url)| {
                        let dir = dir.clone();
                        async move { Some((id.clone(), mods::fetch_icon(&dir, &id, &url).await?)) }
                    })
                    .buffer_unordered(PARALLEL_ICONS)
                    .filter_map(|found| async move { found })
                    .collect()
                    .await
            })
            .await
            .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.icons.extend(icons);
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows a project on the right, fetching its page the first time.
    pub(super) fn show(&mut self, hit: Hit, cx: &mut Context<Self>) {
        let id = hit.id.clone();
        self.focus = Some(hit);
        cx.notify();
        if self.pages.contains_key(&id) {
            return;
        }
        self.pages.insert(id.clone(), Page::Loading);
        cx.spawn(async move |this, cx| {
            let project = id.clone();
            let page =
                runtime::spawn(async move { modrinth().page(&project).await.map(Described::new) })
                    .await
                    .ok()
                    .and_then(Result::ok);
            let _ = this.update(cx, |this, cx| {
                let page = match page {
                    Some(page) => Page::Ready(Rc::new(page)),
                    None => Page::Failed,
                };
                this.pages.insert(id, page);
                cx.notify();
            });
        })
        .detach();
    }

    /// Hands the details panel what it shows; it is drawn again only when that changed.
    pub(super) fn sync_details(&mut self, height: f32, cx: &mut Context<Self>) {
        let shown = self.focus.as_ref().map(|hit| Shown {
            hit: hit.clone(),
            icon: self.icons.get(&hit.id).cloned(),
            page: self.pages.get(&hit.id).cloned(),
            installed: self.installed.contains(&hit.id),
            installing: self.installing.as_deref() == Some(hit.id.as_str()),
            busy: self.installing.is_some(),
            selected: self.is_selected(&hit.id),
        });
        self.details.update(cx, |details, cx| {
            if details.shown != shown || details.height != height {
                details.shown = shown;
                details.height = height;
                cx.notify();
            }
        });
    }

    fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|h| h.id == id)
    }

    pub(super) fn toggle(&mut self, hit: &Hit, cx: &mut Context<Self>) {
        if self.installed.contains(&hit.id) {
            return;
        }
        match self.selected.iter().position(|h| h.id == hit.id) {
            Some(at) => {
                self.selected.remove(at);
            }
            None => self.selected.push(hit.clone()),
        }
        cx.notify();
    }

    pub(super) fn install_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let projects: Vec<(String, String)> = self
            .selected
            .iter()
            .map(|h| (h.id.clone(), h.title.clone()))
            .collect();
        if projects.is_empty() {
            return;
        }
        self.run(Job::Projects(projects), "selected".into(), window, cx);
    }

    fn checkbox(&self, ix: usize, hit: &Hit, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let installed = self.installed.contains(&hit.id);
        let on = installed || self.is_selected(&hit.id);
        let toggled = hit.clone();
        div()
            .id(("hit-check", ix))
            .size(px(18.))
            .flex_none()
            .rounded(px(5.))
            .border_1()
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match (installed, on) {
                (true, _) => d.border_color(c.border).bg(c.sel),
                (false, true) => d.border_color(c.accent).bg(c.accent),
                _ => d.border_color(c.border).hover(|s| s.border_color(c.accent)),
            })
            .when(on, |d| {
                d.child(
                    icon(
                        IconName::Check,
                        if installed { c.muted } else { c.on_accent },
                    )
                    .size(px(12.)),
                )
            })
            .when(!installed, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle(&toggled, cx)
                    }))
            })
            .into_any_element()
    }

    fn render_hit(&self, ix: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = cx.theme().colors;
        let hit = self.hits.get(ix)?;
        let installed = self.installed.contains(&hit.id);
        let focused = self.focus.as_ref().is_some_and(|f| f.id == hit.id);
        let shown = hit.clone();
        Some(
            h_flex()
                .id(("hit", ix))
                .w_full()
                .h(px(HIT_HEIGHT))
                .gap(px(12.))
                .px(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .map(|r| {
                    if focused {
                        r.bg(c.sel)
                    } else {
                        r.hover(|s| s.bg(c.row))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| this.show(shown.clone(), cx)))
                .child(self.checkbox(ix, hit, cx))
                .child(logo(self.icons.get(&hit.id), 36., cx))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .gap(px(6.))
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(hit.title.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(12.))
                                        .text_color(c.muted)
                                        .child(format!(
                                            "{} · ↓ {}",
                                            hit.author,
                                            compact(hit.downloads)
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c.text2)
                                .truncate()
                                .child(hit.description.clone()),
                        ),
                )
                .when(installed, |r| {
                    r.child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(c.ok)
                            .child(t!("add_mods.installed").to_string()),
                    )
                })
                .into_any_element(),
        )
    }

    pub(super) fn render_modrinth(&self, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let list: AnyElement = if self.hits.is_empty() {
            h_flex()
                .size_full()
                .justify_center()
                .gap(px(8.))
                .text_color(c.muted)
                .when(self.searching, |h| {
                    h.child(motion::spinner(
                        "hits-spinner",
                        icon(IconName::Loader, c.muted).size(px(14.)),
                        cx,
                    ))
                    .child(t!("add_mods.searching").to_string())
                })
                .when(!self.searching, |h| {
                    h.child(t!("add_mods.nothing").to_string())
                })
                .into_any_element()
        } else {
            div()
                .relative()
                .size_full()
                .child(
                    uniform_list(
                        "add-mods-hits",
                        self.hits.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter_map(|ix| this.render_hit(ix, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .size_full()
                    .pr(px(10.))
                    .track_scroll(&self.scroll),
                )
                .child(scrollbar(&self.scroll))
                .into_any_element()
        };
        h_flex()
            .items_start()
            .gap(px(16.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h(px(height))
                    .gap(px(10.))
                    .child(
                        TextField::new(&self.query)
                            .leading(IconName::Search)
                            .clearable(),
                    )
                    .child(div().flex_1().min_h_0().child(list)),
            )
            .child(
                self.details.clone().cached(
                    gpui::StyleRefinement::default()
                        .w(px(DETAILS_WIDTH))
                        .h(px(height)),
                ),
            )
            .into_any_element()
    }
}
