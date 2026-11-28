use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::gui::widgets::markdown::{self, Described};
use futures_util::{StreamExt as _, stream};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, relative, uniform_list,
};
use riven_sources::{Hit, Version};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::{
    Fetched, HIT_HEIGHT, NewInstance, PARALLEL_ICONS, Prepared, RESULTS, SEARCH_DELAY, SIDE_WIDTH,
    fetch_icon_png, logo, modrinth, prepare_mrpack, side_panel,
};
use crate::gui::common::runtime;
use crate::gui::common::time;
use crate::gui::instance::mods;
use crate::gui::widgets::dialog::field;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    Button, Dropdown, IconName, MenuItem, TextField, h_flex, icon, motion, scrollbar, v_flex,
};

fn compact(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f32 / 1e3),
        _ => format!("{:.1}M", n as f32 / 1e6),
    }
}

fn pretty_loader(name: &str) -> String {
    match name {
        "neoforge" => "NeoForge".into(),
        "fabric" => "Fabric".into(),
        "quilt" => "Quilt".into(),
        "forge" => "Forge".into(),
        other => other.to_owned(),
    }
}

/// "1.21.1 · Fabric" for a hit or version.
fn target_label(game_versions: &[String], loaders: &[String]) -> String {
    let mut parts: Vec<String> = game_versions.last().cloned().into_iter().collect();
    parts.extend(loaders.iter().map(|l| pretty_loader(l)));
    parts.join(" · ")
}

impl NewInstance {
    /// Searches Modrinth modpacks shortly after typing stops; empty lists popular ones.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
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
                runtime::spawn(
                    async move { modrinth().search_modpacks(&query, None, RESULTS).await },
                )
                .await
                .unwrap_or_else(|_| Ok(vec![]));
            let hits = match found {
                Ok(hits) => hits,
                Err(e) => {
                    let _ = this.update(cx, |this, cx| {
                        if this.search_serial == serial {
                            this.searching = false;
                            this.error = Some(e.to_string().into());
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

    /// Shows a modpack on the right, fetching its page and versions the first time.
    pub(super) fn show(&mut self, hit: Hit, cx: &mut Context<Self>) {
        let id = hit.id.clone();
        if self.focus.as_ref().map(|f| &f.id) != Some(&id) {
            self.version = None;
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

    /// The focused modpack's picked version, the newest when none was picked.
    pub(super) fn picked_version(&self) -> Option<Version> {
        let hit = self.focus.as_ref()?;
        let Some(Fetched::Ready(versions)) = self.versions.get(&hit.id) else {
            return None;
        };
        match &self.version {
            Some(id) => versions.iter().find(|v| v.id == id.as_ref()).cloned(),
            None => versions.first().cloned(),
        }
    }

    pub(super) fn install_modrinth(&mut self, cx: &mut Context<Self>) {
        let (Some(hit), Some(version)) = (self.focus.clone(), self.picked_version()) else {
            return;
        };
        let Some(url) = version.primary_file().and_then(|f| f.url.clone()) else {
            self.error = Some(t!("new_instance.no_file").into());
            cx.notify();
            return;
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let stem = format!("{}-{}", hit.id, version.id);
        let icon_url = hit.icon_url.clone();
        let title = hit.title.clone();
        let modrinth = riven_format::ModrinthPack {
            project: hit.id.clone(),
            version: version.id.clone(),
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
            move |this, prepared, cx| this.finish(prepared, Some(title), cx),
            cx,
        );
    }

    fn render_hit(&self, ix: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = cx.theme().colors;
        let hit = self.hits.get(ix)?;
        let focused = self.focus.as_ref().is_some_and(|f| f.id == hit.id);
        let shown = hit.clone();
        let target = target_label(&hit.game_versions, &hit.loaders);
        Some(
            h_flex()
                .id(("pack-hit", ix))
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
                .when(!target.is_empty(), |r| {
                    r.child(
                        div()
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(10.))
                            .bg(c.row)
                            .text_size(px(11.))
                            .text_color(c.text2)
                            .child(target),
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
                        "packs-spinner",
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
                        "pack-hits",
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
            .child(side_panel(height, cx).child(self.render_pack_details(cx)))
            .into_any_element()
    }

    fn render_pack_details(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let Some(hit) = &self.focus else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.muted)
                .child(t!("new_instance.pick_pack").to_string())
                .into_any_element();
        };
        let page = match self.pages.get(&hit.id) {
            Some(Fetched::Ready(page)) => Some(page.clone()),
            _ => None,
        };
        let versions = self.versions.get(&hit.id).cloned();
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
        let version_picker: AnyElement = match versions {
            Some(Fetched::Ready(list)) if !list.is_empty() => {
                let items = list
                    .iter()
                    .map(|v| {
                        let label = format!(
                            "{} · {}",
                            v.number,
                            target_label(&v.game_versions, &v.loaders)
                        );
                        MenuItem::new(v.id.clone(), label)
                    })
                    .collect();
                let view = cx.entity().downgrade();
                Dropdown::new(
                    "pack-version",
                    items,
                    picked.as_ref().map(|v| v.id.clone().into()),
                    move |id, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.version = Some(id);
                            cx.notify();
                        });
                    },
                )
                .width(px(SIDE_WIDTH - 16.))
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
                    "versions-spinner",
                    icon(IconName::Loader, c.muted).size(px(14.)),
                    cx,
                ))
                .child(t!("new_instance.loading_versions").to_string())
                .into_any_element(),
        };
        let slug = hit.slug.clone();
        v_flex()
            .gap(px(12.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(logo(self.icons.get(&hit.id), 56., cx))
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
                                    .text_color(c.muted)
                                    .child(t!("add_mods.by", author = hit.author).to_string()),
                            )
                            .child(div().text_size(px(12.)).text_color(c.muted).child(stats)),
                    ),
            )
            .child(
                div()
                    .text_color(c.text2)
                    .line_height(relative(1.5))
                    .child(hit.description.clone()),
            )
            .child(field(t!("new_instance.version"), version_picker, cx))
            .child(
                h_flex().gap(px(8.)).child(
                    Button::new("pack-open")
                        .icon(IconName::ExternalLink)
                        .label(t!("add_mods.open_page"))
                        .on_click(move |_, _, cx| {
                            cx.open_url(&format!("https://modrinth.com/modpack/{slug}"))
                        }),
                ),
            )
            .when_some(page, |col, page| {
                col.child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(page.categories.iter().map(|cat| {
                            div()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(10.))
                                .bg(c.row)
                                .text_size(px(11.))
                                .text_color(c.text2)
                                .child(cat.clone())
                        })),
                )
                .child(div().h(px(1.)).bg(c.border))
                .children(markdown::view(&page.about, cx))
            })
            .into_any_element()
    }
}
