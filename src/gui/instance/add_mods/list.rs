use std::path::PathBuf;
use std::rc::Rc;

use crate::gui::widgets::markdown::Described;
use crate::gui::widgets::modrinth::{PARALLEL_ICONS, RESULTS, SEARCH_DELAY, compact, logo};
use futures_util::{StreamExt as _, stream};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px, uniform_list,
};
use riven_sources::{Channel, DependencyKind, Filter, Hit, Source as _};
use rust_i18n::t;

use super::details::Shown;
use super::{AddMods, Fetched, Fit, Need, Page, State, modrinth, mods};
use crate::gui::common::runtime;
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::{self, ToastKind};
use moonglass::{Button, IconName, h_flex, icon, motion, scrollbar, v_flex};

const ROW_HEIGHT: f32 = 62.;
/// Projects whose versions and needs are looked up at once after a search.
const PARALLEL_FITS: usize = 4;

/// The best version's required projects for `project` on `target`, with all fitting versions.
async fn fit(project: String, target: riven_sources::Target) -> Option<Fit> {
    let modrinth = modrinth();
    let versions = modrinth.resolve(&project, &target).await.ok()?;
    let best = versions
        .iter()
        .find(|v| v.channel == Channel::Release)
        .or(versions.first());
    let ids: Vec<String> = best
        .map(|v| {
            v.dependencies
                .iter()
                .filter(|d| d.kind == DependencyKind::Required)
                .filter_map(|d| d.project.clone())
                .collect()
        })
        .unwrap_or_default();
    let needs = if ids.is_empty() {
        Vec::new()
    } else {
        modrinth
            .projects(&ids)
            .await
            .ok()?
            .into_iter()
            .map(|p| Need {
                project: p.id,
                title: p.title,
                kind: p.kind,
            })
            .collect()
    };
    Some(Fit {
        versions: std::sync::Arc::new(versions),
        needs: std::sync::Arc::new(needs),
    })
}

/// A label for the row's action: what pressing it does, or why it cannot.
pub(super) fn action_label(state: State) -> (SharedString, IconName) {
    match state {
        State::Add => (t!("add_content.add").into(), IconName::Plus),
        State::Queued => (t!("add_content.in_queue").into(), IconName::Check),
        State::Installed => (t!("add_mods.installed").into(), IconName::Check),
        State::Update => (t!("add_content.update").into(), IconName::Refresh),
        State::Incompatible => (t!("add_content.incompatible").into(), IconName::Close),
    }
}

impl AddMods {
    /// Searches Modrinth shortly after typing stops; an empty query lists projects in the chosen order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.target() else {
            self.hits.clear();
            cx.notify();
            return;
        };
        self.search_serial += 1;
        let serial = self.search_serial;
        let query = self.query.read(cx).value().trim().to_string();
        if super::as_link(&query).is_some() {
            self.searching = false;
            cx.notify();
            return;
        }
        let filter = Filter {
            kind: Some(self.kind),
            minecraft: self.compat.then(|| self.minecraft.clone()),
            loader: (self.kind == riven_format::Kind::Mod).then_some(target.loader),
            categories: self.picked_categories.clone(),
            sort: self.sort,
        };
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
                runtime::spawn(async move { modrinth().find(&query, &filter, RESULTS).await })
                    .await
                    .unwrap_or_else(|_| Ok((vec![], 0)));
            let hits = match found {
                Ok((hits, _)) => hits,
                Err(e) => {
                    let _ = this.update(cx, |this, cx| {
                        if this.search_serial == serial {
                            this.searching = false;
                            toast::show(ToastKind::Error, e.to_string(), cx);
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            let icons_wanted: Vec<(String, String)> = hits
                .iter()
                .filter_map(|h| Some((h.id.clone(), h.icon_url.clone()?)))
                .collect();
            let fits_wanted = this
                .update(cx, |this, cx| {
                    if this.search_serial != serial {
                        return None;
                    }
                    this.searching = false;
                    let kept = this
                        .focus
                        .as_ref()
                        .is_some_and(|f| hits.iter().any(|h| h.id == f.id));
                    let first = hits.first().cloned();
                    let wanted: Vec<String> = hits
                        .iter()
                        .filter(|h| this.fits_game(h) && !this.fits.contains_key(&h.id))
                        .map(|h| h.id.clone())
                        .collect();
                    for id in &wanted {
                        this.fits.insert(id.clone(), Fetched::Loading);
                    }
                    this.hits = hits;
                    if !kept {
                        match first {
                            Some(hit) => this.show(hit, cx),
                            None => this.focus = None,
                        }
                    }
                    cx.notify();
                    Some(wanted)
                })
                .ok()
                .flatten();
            let Some(fits_wanted) = fits_wanted else {
                return;
            };
            this.update(cx, |this, cx| this.fetch_fits(fits_wanted, target, cx))
                .ok();
            let Some(dir) = mods::cache_dir().map(|d| d.join("icons")) else {
                return;
            };
            let icons: Vec<(String, PathBuf)> = runtime::spawn(async move {
                stream::iter(icons_wanted)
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

    /// Looks up the fitting versions and needs of `projects`, a few at a time.
    fn fetch_fits(
        &mut self,
        projects: Vec<String>,
        target: riven_sources::Target,
        cx: &mut Context<Self>,
    ) {
        if projects.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let found: Vec<(String, Option<Fit>)> = runtime::spawn(async move {
                stream::iter(projects)
                    .map(|project| {
                        let target = target.clone();
                        async move {
                            let fit = fit(project.clone(), target).await;
                            (project, fit)
                        }
                    })
                    .buffer_unordered(PARALLEL_FITS)
                    .collect()
                    .await
            })
            .await
            .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                for (project, fit) in found {
                    this.fits
                        .insert(project, fit.map_or(Fetched::Failed, Fetched::Ready));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows a project on the right, fetching its page the first time.
    pub(super) fn show(&mut self, hit: Hit, cx: &mut Context<Self>) {
        let id = hit.id.clone();
        let wanted = self.fits_game(&hit) && !self.fits.contains_key(&id);
        self.focus = Some(hit);
        cx.notify();
        if wanted && let Some(target) = self.target() {
            self.fits.insert(id.clone(), Fetched::Loading);
            self.fetch_fits(vec![id.clone()], target, cx);
        }
        if self.pages.contains_key(&id) {
            return;
        }
        self.pages.insert(id.clone(), Fetched::Loading);
        cx.spawn(async move |this, cx| {
            let project = id.clone();
            let page =
                runtime::spawn(async move { modrinth().page(&project).await.map(Described::new) })
                    .await
                    .ok()
                    .and_then(Result::ok);
            let _ = this.update(cx, |this, cx| {
                let page = match page {
                    Some(page) => Fetched::Ready(Page(Rc::new(page))),
                    None => Fetched::Failed,
                };
                this.pages.insert(id, page);
                cx.notify();
            });
        })
        .detach();
    }

    /// Hands the details panel what it shows; it is drawn again only when that changed.
    pub(super) fn sync_details(&mut self, cx: &mut Context<Self>) {
        let shown = self.focus.as_ref().map(|hit| {
            let queued = self.queue.iter().find(|q| q.key == hit.id);
            let needs = match self.fits.get(&hit.id) {
                Some(Fetched::Ready(fit)) => fit
                    .needs
                    .iter()
                    .map(|n| {
                        let state = if self.installed.contains_key(&n.project) {
                            State::Installed
                        } else if self.queue.iter().any(|q| q.key == n.project) {
                            State::Queued
                        } else {
                            State::Add
                        };
                        (n.clone(), state)
                    })
                    .collect(),
                _ => Vec::new(),
            };
            Shown {
                hit: hit.clone(),
                icon: self.icons.get(&hit.id).cloned(),
                page: self.pages.get(&hit.id).cloned(),
                fit: self.fits.get(&hit.id).cloned(),
                state: self.state_of(hit),
                busy: self.installing,
                version: queued
                    .and_then(|q| q.version.clone())
                    .or_else(|| self.versions.get(&hit.id).cloned()),
                needs,
                newer: self
                    .installed
                    .get(&hit.id)
                    .and_then(|p| self.newer(&hit.id, p))
                    .map(|v| v.number.clone()),
                kind: self.kind,
                loader: self.loader.as_ref().map(|l| l.kind),
                minecraft: self.minecraft.clone(),
            }
        });
        let width = self.width - self.list_width();
        self.details.update(cx, |details, cx| {
            if details.shown != shown || details.width != width {
                details.shown = shown;
                details.width = width;
                cx.notify();
            }
        });
    }

    fn render_hit(&self, ix: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = cx.theme().colors;
        let hit = self.hits.get(ix)?;
        let state = self.state_of(hit);
        let focused = self.focus.as_ref().is_some_and(|f| f.id == hit.id);
        let missing = self.missing(&hit.id);
        let shown = hit.clone();
        let toggled = hit.clone();
        let (label, glyph) = action_label(state);
        let action = Button::new(("hit-action", ix))
            .icon(glyph)
            .label(label)
            .w(px(118.))
            .map(|b| match state {
                State::Add | State::Update => b.outline(),
                State::Queued => b.primary(),
                State::Installed | State::Incompatible => b.ghost().disabled(true),
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle(&toggled, cx)
            }));
        Some(
            div()
                .h(px(ROW_HEIGHT))
                .py(px(1.))
                .child(
                    h_flex()
                        .id(("hit", ix))
                        .size_full()
                        .gap(px(10.))
                        .pl(px(10.))
                        .pr(px(8.))
                        .rounded(px(10.))
                        .border_1()
                        .cursor_pointer()
                        .map(|r| {
                            if focused {
                                r.bg(c.sel).border_color(c.accent.opacity(0.45))
                            } else {
                                r.border_color(c.border.opacity(0.)).hover(|s| s.bg(c.row))
                            }
                        })
                        .when(state == State::Incompatible, |r| r.opacity(0.6))
                        .on_click(cx.listener(move |this, _, _, cx| this.show(shown.clone(), cx)))
                        .child(logo(self.icons.get(&hit.id), 40., cx))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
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
                        .when(!missing.is_empty() && state == State::Add, |r| {
                            let names = missing
                                .iter()
                                .map(|n| n.title.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            r.child(
                                div()
                                    .id(("hit-needs", ix))
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(c.warn)
                                    .tooltip(moonglass::tooltip(
                                        t!("add_content.needs_tip", names = names).into(),
                                    ))
                                    .child(
                                        t!("add_content.needs_short", n = missing.len())
                                            .to_string(),
                                    ),
                            )
                        })
                        .child(action),
                )
                .into_any_element(),
        )
    }

    pub(super) fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let list: AnyElement = if self.hits.is_empty() {
            h_flex()
                .size_full()
                .justify_center()
                .gap(px(8.))
                .px(px(16.))
                .text_center()
                .text_color(c.muted)
                .when(self.searching, |h| {
                    h.child(motion::spinner(
                        icon(IconName::Loader, c.muted).size(px(14.)),
                        cx,
                    ))
                    .child(t!("add_mods.searching").to_string())
                })
                .when(!self.searching, |h| {
                    h.child(t!("add_content.nothing").to_string())
                })
                .into_any_element()
        } else {
            div()
                .relative()
                .size_full()
                .child(
                    uniform_list(
                        "add-content-hits",
                        self.hits.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter_map(|ix| this.render_hit(ix, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .size_full()
                    .pr(px(8.))
                    .track_scroll(&self.scroll),
                )
                .child(scrollbar(&self.scroll))
                .into_any_element()
        };
        div()
            .w(px(self.list_width()))
            .flex_none()
            .h_full()
            .pl(px(16.))
            .pr(px(4.))
            .py(px(8.))
            .border_r_1()
            .border_color(c.border)
            .child(list)
            .into_any_element()
    }
}
