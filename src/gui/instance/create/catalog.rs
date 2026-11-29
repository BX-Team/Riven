use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::gui::widgets::markdown::{self, Described};
use futures_util::{StreamExt as _, stream};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px, relative, uniform_list,
};
use riven_format::LoaderKind;
use riven_sources::{Channel, Hit, Version};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::{
    Fetched, LOADERS, NewInstance, Prepared, card, fetch_icon_png, modrinth, prepare_mrpack,
};
use crate::gui::common::labels::loader_display;
use crate::gui::common::runtime;
use crate::gui::common::time;
use crate::gui::instance::mods;
use crate::gui::widgets::filters::{
    FILTER_MIN, FILTER_WIDTH, categories_picker, category_label, sort_dropdown,
};
use crate::gui::widgets::modrinth::{PARALLEL_ICONS, RESULTS, SEARCH_DELAY, compact, logo};
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::{self, ToastKind};
use moonglass::{
    Button, Dropdown, IconName, MenuItem, Tabs, TextField, Tone, chip, h_flex, icon, motion,
    scrollbar, v_flex,
};

const LIST_WIDTH: f32 = 412.;
const ROW_HEIGHT: f32 = 78.;

/// A Modrinth loader name as people write it.
fn pretty_loader(name: &str) -> String {
    match name {
        "neoforge" => "NeoForge".into(),
        "fabric" => "Fabric".into(),
        "quilt" => "Quilt".into(),
        "forge" => "Forge".into(),
        other => other.to_owned(),
    }
}

fn loaders_line(loaders: &[String]) -> String {
    loaders
        .iter()
        .map(|l| pretty_loader(l))
        .collect::<Vec<_>>()
        .join(" · ")
}

impl NewInstance {
    /// Searches Modrinth modpacks shortly after typing stops; empty lists them in the chosen order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.search_serial += 1;
        let serial = self.search_serial;
        let query = self.query.read(cx).value().trim().to_string();
        let filter = self.filter.clone();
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
            let (hits, total) = match found {
                Ok(found) => found,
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
            let wanted: Vec<(String, String)> = hits
                .iter()
                .filter(|h| !h.id.is_empty())
                .filter_map(|h| Some((h.id.clone(), h.icon_url.clone()?)))
                .collect();
            let current = this.update(cx, |this, cx| {
                if this.search_serial != serial {
                    return false;
                }
                this.searching = false;
                let kept = this
                    .focus
                    .as_ref()
                    .is_some_and(|f| hits.iter().any(|h| h.id == f.id));
                let first = hits.first().cloned();
                this.hits = hits;
                this.total = total;
                if !kept {
                    match first {
                        Some(hit) => this.show(hit, cx),
                        None => this.focus = None,
                    }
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

    fn set_filter(
        &mut self,
        change: impl FnOnce(&mut riven_sources::Filter),
        cx: &mut Context<Self>,
    ) {
        let before = self.filter.clone();
        change(&mut self.filter);
        if self.filter != before {
            self.version = None;
            self.search(cx);
        }
    }

    /// Shows a modpack on the right, fetching its page and versions the first time.
    pub(super) fn show(&mut self, hit: Hit, cx: &mut Context<Self>) {
        let id = hit.id.clone();
        if self.focus.as_ref().map(|f| &f.id) != Some(&id) {
            self.version = None;
            self.pack_loader = None;
        }
        self.focus = Some(hit);
        cx.notify();
        if !self.pages.contains_key(&id) {
            self.pages.insert(id.clone(), Fetched::Loading);
            let project = id.clone();
            cx.spawn(async move |this, cx| {
                let key = project.clone();
                let page =
                    runtime::spawn(async move { modrinth().page(&key).await.map(Described::new) })
                        .await
                        .ok()
                        .and_then(Result::ok);
                let _ = this.update(cx, |this, cx| {
                    let page = page.map_or(Fetched::Failed, |p| Fetched::Ready(Rc::new(p)));
                    this.pages.insert(project, page);
                    cx.notify();
                });
            })
            .detach();
        }
        if !self.versions.contains_key(&id) {
            self.versions.insert(id.clone(), Fetched::Loading);
            cx.spawn(async move |this, cx| {
                let key = id.clone();
                let versions =
                    runtime::spawn(async move { modrinth().project_versions(&key).await })
                        .await
                        .ok()
                        .and_then(Result::ok);
                let _ = this.update(cx, |this, cx| {
                    let versions = versions.map_or(Fetched::Failed, |v| Fetched::Ready(Rc::new(v)));
                    this.versions.insert(id, versions);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Every loader the focused pack has versions for, in the order they first appear.
    fn pack_loaders(&self) -> Vec<String> {
        let Some(Fetched::Ready(versions)) =
            self.focus.as_ref().and_then(|h| self.versions.get(&h.id))
        else {
            return Vec::new();
        };
        let mut all: Vec<String> = Vec::new();
        for loader in versions.iter().flat_map(|v| &v.loaders) {
            if !all.contains(loader) {
                all.push(loader.clone());
            }
        }
        all
    }

    /// The loader the focused pack is shown for: the picked one, the filter's, else its first.
    fn shown_loader(&self) -> Option<String> {
        let all = self.pack_loaders();
        self.pack_loader
            .clone()
            .filter(|l| all.contains(l))
            .or_else(|| {
                let wanted = self.filter.loader.map(riven_sources::loader_name)?;
                all.iter().find(|l| *l == wanted).cloned()
            })
            .or_else(|| all.first().cloned())
    }

    /// The focused pack's versions for the shown loader and, when it has some, the filtered game version.
    fn fitting_versions(&self) -> Vec<Version> {
        let Some(Fetched::Ready(versions)) =
            self.focus.as_ref().and_then(|h| self.versions.get(&h.id))
        else {
            return Vec::new();
        };
        let loader = self.shown_loader();
        let for_loader: Vec<&Version> = versions
            .iter()
            .filter(|v| loader.as_ref().is_none_or(|l| v.loaders.contains(l)))
            .collect();
        let for_game: Vec<&Version> = match &self.filter.minecraft {
            Some(mc) => for_loader
                .iter()
                .copied()
                .filter(|v| v.game_versions.contains(mc))
                .collect(),
            None => Vec::new(),
        };
        if for_game.is_empty() {
            for_loader
        } else {
            for_game
        }
        .into_iter()
        .cloned()
        .collect()
    }

    /// The focused modpack's picked version, else the newest release that fits, else the newest that fits.
    pub(super) fn picked_version(&self) -> Option<Version> {
        let fitting = self.fitting_versions();
        match &self.version {
            Some(id) => fitting.into_iter().find(|v| v.id == id.as_ref()),
            None => fitting
                .iter()
                .find(|v| v.channel == Channel::Release)
                .or(fitting.first())
                .cloned(),
        }
    }

    pub(super) fn catalog_summary(&self) -> String {
        match self.picked_version() {
            Some(v) => [
                v.number.clone(),
                v.game_versions.last().cloned().unwrap_or_default(),
                loaders_line(&v.loaders),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
            None => t!("new_instance.nothing_picked").to_string(),
        }
    }

    pub(super) fn install_modrinth(&mut self, cx: &mut Context<Self>) {
        let (Some(hit), Some(version)) = (self.focus.clone(), self.picked_version()) else {
            return;
        };
        let Some(url) = version.primary_file().and_then(|f| f.url.clone()) else {
            toast::show(ToastKind::Error, t!("new_instance.no_file"), cx);
            cx.notify();
            return;
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let stem = format!("{}-{}", hit.id, version.id);
        let icon_url = hit.icon_url.clone();
        let typed = self.pack_name.read(cx).value().trim().to_string();
        let name = if typed.is_empty() {
            hit.title.clone()
        } else {
            typed
        };
        let modrinth = riven_format::ModrinthPack {
            project: hit.id,
            version: version.id,
        };
        self.run(
            t!("new_instance.preparing").into(),
            async move {
                let (release, source) = prepare_mrpack(url, stem, tx).await?;
                let icon = fetch_icon_png(icon_url).await;
                Ok(Prepared {
                    release,
                    source,
                    icon,
                    title: None,
                    modrinth: Some(modrinth),
                    github: None,
                })
            },
            Some(rx),
            move |this, prepared, cx| this.finish(prepared, Some(name), cx),
            cx,
        );
    }

    fn render_hit(&self, ix: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = cx.theme().colors;
        let hit = self.hits.get(ix)?;
        let focused = self.focus.as_ref().is_some_and(|f| f.id == hit.id);
        let shown = hit.clone();
        let game = hit.game_versions.last().cloned();
        Some(
            div()
                .h(px(ROW_HEIGHT))
                .py(px(2.))
                .child(
                    h_flex()
                        .id(("pack-hit", ix))
                        .size_full()
                        .gap(px(12.))
                        .px(px(10.))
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
                        .on_click(cx.listener(move |this, _, _, cx| this.show(shown.clone(), cx)))
                        .child(logo(self.icons.get(&hit.id), 44., cx))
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
                                                .child(hit.author.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(c.text2)
                                        .truncate()
                                        .child(hit.description.clone()),
                                )
                                .child(
                                    h_flex()
                                        .gap(px(6.))
                                        .mt(px(2.))
                                        .when_some(game, |r, g| r.child(chip(g, Tone::Muted, cx)))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(c.text2)
                                                .truncate()
                                                .child(loaders_line(&hit.loaders)),
                                        )
                                        .child(div().flex_1())
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(11.))
                                                .text_color(c.muted)
                                                .child(format!("↓ {}", compact(hit.downloads))),
                                        ),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn list_width(&self) -> f32 {
        (self.main_width() * 0.5).clamp(280., LIST_WIDTH)
    }

    fn render_filters(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        // Three filters and the reset button share the row; the sort sits beside the search.
        let filter = ((self.main_width() - 48. - 16. - 96.) / 3.).clamp(FILTER_MIN, FILTER_WIDTH);
        let view = cx.entity().downgrade();
        let any_version: SharedString = "".into();
        let versions: Vec<MenuItem> = std::iter::once(MenuItem::new(
            any_version.clone(),
            t!("filters.any_version"),
        ))
        .chain(
            self.releases
                .iter()
                .map(|v| MenuItem::new(v.clone(), v.clone())),
        )
        .collect();
        let version = {
            let view = view.clone();
            Dropdown::new(
                "catalog-version",
                versions,
                Some(
                    self.filter
                        .minecraft
                        .clone()
                        .map_or(any_version, SharedString::from),
                ),
                move |picked, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.set_filter(
                            |f| f.minecraft = (!picked.is_empty()).then(|| picked.to_string()),
                            cx,
                        )
                    });
                },
            )
            .searchable(&self.game_search)
            .width(px(filter))
        };
        let loader_value = |kind: Option<LoaderKind>| -> SharedString {
            kind.map_or("", riven_sources::loader_name).into()
        };
        let loaders: Vec<MenuItem> = LOADERS
            .iter()
            .map(|kind| {
                MenuItem::new(
                    loader_value(*kind),
                    match kind {
                        Some(kind) => loader_display(*kind).into(),
                        None => t!("filters.any_loader"),
                    },
                )
            })
            .collect();
        let loader = {
            let view = view.clone();
            Dropdown::new(
                "catalog-loader",
                loaders,
                Some(loader_value(self.filter.loader)),
                move |picked, _, cx| {
                    let kind = LOADERS
                        .into_iter()
                        .flatten()
                        .find(|k| riven_sources::loader_name(*k) == picked.as_ref());
                    let _ = view.update(cx, |this, cx| this.set_filter(|f| f.loader = kind, cx));
                },
            )
            .width(px(filter))
        };
        let categories = {
            let view = view.clone();
            categories_picker(
                "catalog-categories",
                &self.categories,
                &self.filter.categories,
                filter,
                move |picked, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.set_filter(|f| f.categories = picked, cx)
                    });
                },
                cx,
            )
        };
        let sort = sort_dropdown(
            "catalog-sort",
            self.filter.sort,
            filter,
            move |sort, _, cx| {
                let _ = view.update(cx, |this, cx| this.set_filter(|f| f.sort = sort, cx));
            },
        );
        let filtered = self.filter.minecraft.is_some()
            || self.filter.loader.is_some()
            || !self.filter.categories.is_empty();
        v_flex()
            .flex_none()
            .gap(px(10.))
            .px(px(24.))
            .pb(px(12.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        TextField::new(&self.query)
                            .leading(IconName::Search)
                            .clearable()
                            .flex_1(),
                    )
                    .child(sort),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(version)
                    .child(loader)
                    .child(categories)
                    .child(div().flex_1())
                    .when(filtered, |row| {
                        row.child(
                            Button::new("catalog-reset")
                                .ghost()
                                .label(t!("filters.reset"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_filter(
                                        |f| {
                                            f.minecraft = None;
                                            f.loader = None;
                                            f.categories.clear();
                                        },
                                        cx,
                                    )
                                })),
                        )
                    })
                    .text_color(c.text),
            )
            .into_any_element()
    }

    pub(super) fn render_catalog(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let list: AnyElement = if self.hits.is_empty() {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .text_color(c.muted)
                .map(|col| {
                    if self.searching {
                        col.child(
                            h_flex()
                                .gap(px(8.))
                                .child(motion::spinner(
                                    icon(IconName::Loader, c.muted).size(px(14.)),
                                    cx,
                                ))
                                .child(t!("add_mods.searching").to_string()),
                        )
                    } else {
                        col.child(t!("new_instance.no_packs").to_string())
                    }
                })
                .into_any_element()
        } else {
            v_flex()
                .size_full()
                .child(
                    div()
                        .flex_none()
                        .px(px(8.))
                        .pb(px(4.))
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(t!("new_instance.packs_found", n = compact(self.total)).to_string()),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list(
                                "pack-hits",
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
                        .child(scrollbar(&self.scroll)),
                )
                .into_any_element()
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .child(self.render_filters(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .border_t_1()
                    .border_color(c.border)
                    .child(
                        div()
                            .w(px(self.list_width()))
                            .flex_none()
                            .h_full()
                            .pt(px(10.))
                            .pb(px(6.))
                            .pl(px(16.))
                            .pr(px(4.))
                            .border_r_1()
                            .border_color(c.border)
                            .child(list),
                    )
                    .child(
                        v_flex()
                            .id("pack-details")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .px(px(20.))
                            .pt(px(16.))
                            .pb(px(20.))
                            .gap(px(14.))
                            .child(self.render_pack_details(cx)),
                    ),
            )
            .into_any_element()
    }

    fn render_pack_details(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let Some(hit) = &self.focus else {
            return div()
                .pt(px(80.))
                .text_center()
                .text_color(c.muted)
                .child(t!("new_instance.pick_pack").to_string())
                .into_any_element();
        };
        let page = match self.pages.get(&hit.id) {
            Some(Fetched::Ready(page)) => Some(page.clone()),
            _ => None,
        };
        let picked = self.picked_version();
        let stats = match &page {
            Some(page) => {
                let updated = riven_launch::parse_rfc3339(&page.updated)
                    .map(|secs| time::ago(std::time::UNIX_EPOCH + Duration::from_secs(secs)));
                let mut parts = vec![
                    format!("↓ {}", compact(page.downloads)),
                    format!("♥ {}", compact(page.followers)),
                ];
                parts.extend(updated.map(|u| t!("add_mods.updated", when = u).to_string()));
                parts.join(" · ")
            }
            None => format!("↓ {}", compact(hit.downloads)),
        };
        let slug = hit.slug.clone();
        let head = h_flex()
            .gap(px(14.))
            .child(logo(self.icons.get(&hit.id), 60., cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(16.))
                            .line_height(relative(1.3))
                            .child(hit.title.clone()),
                    )
                    .child(
                        div()
                            .mt(px(3.))
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(format!("{} · {stats}", hit.author)),
                    ),
            )
            .child(
                Button::new("pack-open")
                    .outline()
                    .icon(IconName::ExternalLink)
                    .tooltip(t!("add_mods.open_page"))
                    .on_click(move |_, _, cx| {
                        cx.open_url(&format!("https://modrinth.com/modpack/{slug}"))
                    }),
            );
        v_flex()
            .gap(px(14.))
            .child(head)
            .child(
                div()
                    .text_color(c.text2)
                    .line_height(relative(1.5))
                    .child(hit.description.clone()),
            )
            .child(self.render_pack_card(hit, picked.as_ref(), cx))
            .when_some(page, |col, page| {
                col.when(!page.categories.is_empty(), |col| {
                    col.child(h_flex().flex_wrap().gap(px(6.)).children(
                        page.categories.iter().map(|cat| {
                            div()
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(5.))
                                .bg(c.row)
                                .text_size(px(11.))
                                .text_color(c.text2)
                                .child(category_label(cat))
                        }),
                    ))
                })
                .child(div().h(px(1.)).bg(c.border))
                .children(markdown::view(&page.about, cx))
            })
            .into_any_element()
    }

    /// The pack's version, its loader when it has several, and what the version is for.
    fn render_pack_card(
        &self,
        hit: &Hit,
        picked: Option<&Version>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let label = |text: SharedString| div().text_size(px(12.)).text_color(c.muted).child(text);
        let versions = self.versions.get(&hit.id).cloned();
        let fitting = self.fitting_versions();
        let picker: AnyElement = match versions {
            Some(Fetched::Ready(_)) if !fitting.is_empty() => {
                let items = fitting
                    .iter()
                    .map(|v| {
                        let mut parts = vec![v.number.clone()];
                        parts.extend(v.game_versions.last().cloned());
                        parts.push(loaders_line(&v.loaders));
                        if v.channel != Channel::Release {
                            parts.push(format!("{:?}", v.channel).to_lowercase());
                        }
                        MenuItem::new(v.id.clone(), parts.join(" · "))
                    })
                    .collect();
                let view = cx.entity().downgrade();
                Dropdown::new(
                    "pack-version",
                    items,
                    picked.map(|v| v.id.clone().into()),
                    move |id, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.version = Some(id);
                            cx.notify();
                        });
                    },
                )
                .width(px(self.main_width() - self.list_width() - 70.))
                .into_any_element()
            }
            Some(Fetched::Failed) | Some(Fetched::Ready(_)) => div()
                .text_color(c.warn)
                .child(t!("new_instance.no_versions").to_string())
                .into_any_element(),
            _ => h_flex()
                .gap(px(8.))
                .text_color(c.muted)
                .child(motion::spinner(
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(t!("new_instance.loading_versions").to_string())
                .into_any_element(),
        };
        let loaders = self.pack_loaders();
        let shown = self.shown_loader();
        let fact = |name: SharedString, value: String, mono: bool| {
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(11.)).text_color(c.muted).child(name))
                .child(
                    div()
                        .mt(px(3.))
                        .truncate()
                        .when(mono, |d| d.font_family(cx.theme().mono.clone()))
                        .child(value),
                )
        };
        card(cx)
            .gap(px(12.))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(label(t!("new_instance.pack_version").into()))
                    .child(picker),
            )
            .when(loaders.len() > 1, |card| {
                let view = cx.entity().downgrade();
                let picked_ix = shown
                    .as_ref()
                    .and_then(|l| loaders.iter().position(|x| x == l))
                    .unwrap_or(0);
                let names: Vec<SharedString> =
                    loaders.iter().map(|l| pretty_loader(l).into()).collect();
                let all = loaders.clone();
                card.child(
                    v_flex()
                        .gap(px(6.))
                        .child(label(t!("new_instance.pack_loaders").into()))
                        .child(
                            h_flex().child(div().p(px(3.)).rounded(px(8.)).bg(c.panel).child(
                                Tabs::new("pack-loader", names, picked_ix, move |ix, _, cx| {
                                    let loader = all.get(ix).cloned();
                                    let _ = view.update(cx, |this, cx| {
                                        this.pack_loader = loader;
                                        this.version = None;
                                        cx.notify();
                                    });
                                }),
                            )),
                        ),
                )
            })
            .when(
                picked.is_some_and(|v| v.channel != Channel::Release),
                |card| {
                    card.child(
                        h_flex()
                            .items_start()
                            .gap(px(8.))
                            .px(px(11.))
                            .py(px(9.))
                            .rounded(px(8.))
                            .bg(c.warn.opacity(0.12))
                            .text_color(c.warn)
                            .text_size(px(12.))
                            .line_height(relative(1.45))
                            .child(icon(IconName::Alert, c.warn).size(px(14.)).flex_none())
                            .child(t!("new_instance.beta_pack").to_string()),
                    )
                },
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(fact(
                        "Minecraft".into(),
                        picked
                            .and_then(|v| v.game_versions.last().cloned())
                            .unwrap_or_else(|| "—".into()),
                        true,
                    ))
                    .child(fact(
                        t!("new_instance.loader").into(),
                        picked
                            .map(|v| loaders_line(&v.loaders))
                            .filter(|l| !l.is_empty())
                            .unwrap_or_else(|| "—".into()),
                        false,
                    ))
                    .child(fact(
                        t!("new_instance.downloads").into(),
                        compact(hit.downloads),
                        false,
                    )),
            )
            .into_any_element()
    }
}

/// A pack's own name, as the footer's name field suggests it.
pub(super) fn pack_title(this: &NewInstance) -> Option<String> {
    this.focus.as_ref().map(|h| h.title.clone())
}
