use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Axis, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    UniformListScrollHandle, Window, div, img, px, relative, uniform_list,
};
use gpui_base::Scrollbar;
use riven_format::Loader;
use rust_i18n::t;

use super::{LOADERS, NewInstance, side_panel};
use crate::gui::common::assets;
use crate::gui::common::labels::loader_display;
use crate::gui::common::labels::loader_or_vanilla;
use crate::gui::common::meta::game_meta;
use crate::gui::common::pick;
use crate::gui::common::runtime;
use crate::gui::common::state::{AppState, Route};
use crate::gui::instance::mods;
use crate::gui::widgets::dialog::field;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, IconName, TextField, h_flex, icon, scrollbar_overlay, v_flex};

impl NewInstance {
    /// Looks up the builds of the chosen loader for the chosen Minecraft.
    pub(super) fn load_loader_versions(&mut self, cx: &mut Context<Self>) {
        self.loader_serial += 1;
        self.loader_versions.clear();
        self.loader_version = None;
        self.loader_recommended = None;
        let (Some(kind), Some(minecraft)) = (LOADERS[self.loader], self.minecraft.clone()) else {
            self.loader_loading = false;
            cx.notify();
            return;
        };
        self.loader_loading = true;
        let serial = self.loader_serial;
        cx.spawn(async move |this, cx| {
            let found = runtime::spawn(async move {
                let meta = game_meta();
                let all = meta.loader_versions(kind, &minecraft).await?;
                let recommended = meta.loader_version(kind, &minecraft).await.ok();
                Ok::<_, riven_sources::Error>((all, recommended))
            })
            .await
            .ok()
            .and_then(Result::ok);
            let _ = this.update(cx, |this, cx| {
                if this.loader_serial != serial {
                    return;
                }
                this.loader_loading = false;
                if let Some((all, recommended)) = found {
                    this.loader_recommended = recommended.clone().map(Into::into);
                    this.loader_version =
                        recommended.or_else(|| all.first().cloned()).map(Into::into);
                    this.loader_versions = all.into_iter().map(Into::into).collect();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The name typed, else one made from the loader and the game version.
    fn custom_name(&self, minecraft: &str, cx: &App) -> String {
        let typed = self.name.read(cx).value().trim().to_string();
        match (typed.is_empty(), LOADERS[self.loader]) {
            (false, _) => typed,
            (true, Some(kind)) => format!("{} {minecraft}", loader_display(kind)),
            (true, None) => format!("Minecraft {minecraft}"),
        }
    }

    fn pick_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let paths = pick::files(t!("pick.images"), pick::IMAGES, false).await;
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let made = runtime::blocking(move || {
                let png = std::fs::read(&path)
                    .ok()
                    .and_then(|b| mods::instance_icon(&b))?;
                let dir = mods::cache_dir()?.join("icons");
                std::fs::create_dir_all(&dir).ok()?;
                let preview = dir.join(format!("new-{}.png", png.len()));
                std::fs::write(&preview, &png).ok()?;
                Some((preview, png))
            })
            .await
            .ok()
            .flatten();
            let _ = this.update(cx, |this, cx| {
                match made {
                    Some(icon) => this.icon = Some(icon),
                    None => this.error = Some(t!("new_instance.bad_icon").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Creates an empty instance of the chosen version and loader build.
    pub(super) fn create(&mut self, cx: &mut Context<Self>) {
        let Some(minecraft) = self.minecraft.clone() else {
            self.error = Some(t!("new_instance.pick_version").into());
            cx.notify();
            return;
        };
        let Some(store) = AppState::global(cx).read(cx).store.clone() else {
            return;
        };
        let kind = LOADERS[self.loader];
        let name = self.custom_name(&minecraft, cx);
        let picked = self.loader_version.as_ref().map(ToString::to_string);
        let icon = self.icon.as_ref().map(|(_, png)| png.clone());
        let minecraft = minecraft.to_string();
        self.run(
            t!("new_instance.creating").into(),
            async move {
                let loader = match kind {
                    Some(kind) => Some(Loader {
                        kind,
                        version: match picked {
                            Some(v) => v,
                            None => game_meta()
                                .loader_version(kind, &minecraft)
                                .await
                                .map_err(|e| e.to_string())?,
                        },
                    }),
                    None => None,
                };
                let id = store
                    .create(&name, &minecraft, loader)
                    .map_err(|e| e.to_string())?;
                if let Some(png) = icon {
                    store.set_icon(&id, &png).map_err(|e| e.to_string())?;
                }
                Ok(id)
            },
            None,
            |_, id, cx| {
                AppState::global(cx).update(cx, |s, cx| {
                    s.reload_instances(cx);
                    s.navigate(Route::Instance(id), cx);
                    s.close_modal(cx);
                })
            },
            cx,
        );
    }

    /// A list of versions to pick one from; `marked` gets a small tag beside it.
    #[allow(clippy::too_many_arguments)]
    fn version_list(
        &self,
        id: &'static str,
        items: Vec<SharedString>,
        picked: Option<SharedString>,
        marked: Option<(SharedString, SharedString)>,
        empty: SharedString,
        scroll: &UniformListScrollHandle,
        pick: impl Fn(&mut Self, SharedString, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let frame = div()
            .relative()
            .flex_1()
            .min_h_0()
            .rounded(px(8.))
            .border_1()
            .border_color(c.border)
            .bg(c.bg);
        if items.is_empty() {
            return frame
                .flex()
                .items_center()
                .justify_center()
                .p(px(12.))
                .text_center()
                .text_color(c.muted)
                .child(empty)
                .into_any_element();
        }
        let pick = Rc::new(pick);
        frame
            .child(
                uniform_list(
                    id,
                    items.len(),
                    cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                        let c = cx.theme().colors;
                        range
                            .map(|ix| {
                                let version = items[ix].clone();
                                let on = picked.as_ref() == Some(&version);
                                let tag = marked
                                    .as_ref()
                                    .filter(|(v, _)| *v == version)
                                    .map(|(_, tag)| tag.clone());
                                let pick = pick.clone();
                                let chosen = version.clone();
                                h_flex()
                                    .id((id, ix))
                                    .w_full()
                                    .h(px(30.))
                                    .px(px(10.))
                                    .gap(px(8.))
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .map(|r| {
                                        if on {
                                            r.bg(c.sel).font_weight(FontWeight::SEMIBOLD)
                                        } else {
                                            r.text_color(c.text2).hover(|s| s.bg(c.row))
                                        }
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        pick(this, chosen.clone(), cx);
                                        cx.notify();
                                    }))
                                    .child(div().flex_1().min_w_0().truncate().child(version))
                                    .when_some(tag, |r, tag| {
                                        r.child(
                                            div()
                                                .flex_none()
                                                .px(px(6.))
                                                .rounded(px(4.))
                                                .bg(c.row)
                                                .text_size(px(11.))
                                                .text_color(c.muted)
                                                .child(tag),
                                        )
                                    })
                                    .when(on, |r| r.child(icon(IconName::Check, c.accent)))
                                    .into_any_element()
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .size_full()
                .p(px(4.))
                .track_scroll(scroll),
            )
            .child(
                // Both lists come from this one call site, so each bar needs an id of its own.
                scrollbar_overlay(
                    scroll,
                    Scrollbar::vertical(scroll).id(SharedString::from(format!("{id}-bar"))),
                    &[Axis::Vertical],
                ),
            )
            .into_any_element()
    }

    /// The loaders as cards with their logos, one picked.
    fn render_loaders(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let cards = LOADERS.iter().enumerate().map(|(i, kind)| {
            let on = i == self.loader;
            h_flex()
                .id(("loader-card", i))
                .flex_1()
                .min_w_0()
                .h(px(44.))
                .px(px(12.))
                .gap(px(8.))
                .rounded(px(8.))
                .border_1()
                .cursor_pointer()
                .map(|d| {
                    if on {
                        d.border_color(c.accent)
                            .bg(c.accent.opacity(0.1))
                            .font_weight(FontWeight::SEMIBOLD)
                    } else {
                        d.border_color(c.border)
                            .text_color(c.text2)
                            .hover(|s| s.bg(c.row))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.loader != i {
                        this.loader = i;
                        this.load_loader_versions(cx);
                    }
                }))
                .child(
                    icon(
                        assets::loader_icon(*kind),
                        if on { c.accent } else { c.muted },
                    )
                    .size(px(18.)),
                )
                .child(div().truncate().child(loader_or_vanilla(*kind)))
        });
        h_flex().gap(px(8.)).children(cards).into_any_element()
    }

    pub(super) fn render_custom(&self, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let kind = LOADERS[self.loader];
        let query = self.mc_search.read(cx).value().trim().to_lowercase();
        let releases: Vec<SharedString> = self
            .releases
            .iter()
            .filter(|r| r.to_lowercase().contains(&query))
            .cloned()
            .collect();
        let releases_empty = if self.releases.is_empty() {
            t!("new_instance.loading")
        } else {
            t!("add_mods.nothing")
        };
        let label = |text: SharedString| {
            div()
                .flex_1()
                .text_size(px(12.))
                .text_color(c.muted)
                .child(text)
        };
        let minecraft = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .child(
                h_flex()
                    .h(px(32.))
                    .gap(px(10.))
                    .child(label(t!("new_instance.minecraft").into()))
                    .child(
                        TextField::new(&self.mc_search)
                            .leading(IconName::Search)
                            .clearable()
                            .w(px(200.)),
                    ),
            )
            .child(
                self.version_list(
                    "mc-release",
                    releases,
                    self.minecraft.clone(),
                    self.releases
                        .first()
                        .map(|v| (v.clone(), t!("new_instance.latest").into())),
                    releases_empty.into(),
                    &self.mc_scroll,
                    |this, v, cx| {
                        this.minecraft = Some(v);
                        this.load_loader_versions(cx);
                    },
                    cx,
                ),
            );
        let builds = kind.map(|kind| {
            let empty = if self.loader_loading {
                t!("new_instance.loading")
            } else {
                t!("new_instance.no_builds", loader = loader_display(kind))
            };
            v_flex()
                .w(px(310.))
                .flex_none()
                .gap(px(6.))
                .child(
                    h_flex()
                        .h(px(32.))
                        .child(label(t!("new_instance.loader_version").into())),
                )
                .child(
                    self.version_list(
                        "loader-build",
                        self.loader_versions.clone(),
                        self.loader_version.clone(),
                        self.loader_recommended
                            .clone()
                            .map(|v| (v, t!("new_instance.recommended").into())),
                        empty.into(),
                        &self.loader_scroll,
                        |this, v, _| this.loader_version = Some(v),
                        cx,
                    ),
                )
        });
        let left = v_flex()
            .flex_1()
            .min_w_0()
            .h(px(height))
            .gap(px(14.))
            .child(field(
                t!("new_instance.loader"),
                self.render_loaders(cx),
                cx,
            ))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap(px(12.))
                    .child(minecraft)
                    .children(builds),
            );
        let game = self.minecraft.clone().unwrap_or_default();
        let loader = match (kind, &self.loader_version) {
            (Some(kind), Some(v)) => format!("{} {v}", loader_display(kind)),
            _ => loader_or_vanilla(kind).to_string(),
        };
        let parts = [format!("Minecraft {game}"), loader];
        let tile = match &self.icon {
            Some((path, _)) => img(path.clone())
                .size(px(56.))
                .flex_none()
                .rounded(px(12.))
                .into_any_element(),
            None => div()
                .size(px(56.))
                .flex_none()
                .rounded(px(12.))
                .bg(c.sel)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(assets::loader_icon(kind), c.muted).size(px(24.)))
                .into_any_element(),
        };
        let summary = v_flex()
            .gap(px(14.))
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .bg(c.bg)
            .child(
                h_flex().gap(px(12.)).child(tile).child(
                    v_flex()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(15.))
                                .truncate()
                                .child(self.custom_name(&game, cx)),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .truncate()
                                .child(parts.join(" · ")),
                        ),
                ),
            )
            .child(field(
                t!("new_instance.name"),
                TextField::new(&self.name),
                cx,
            ))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("pick-icon")
                            .icon(IconName::Image)
                            .label(t!("new_instance.pick_icon"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.pick_icon(window, cx)),
                            ),
                    )
                    .when(self.icon.is_some(), |row| {
                        row.child(
                            Button::new("clear-icon")
                                .ghost()
                                .icon(IconName::Close)
                                .tooltip(t!("new_instance.clear_icon"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.icon = None;
                                    cx.notify();
                                })),
                        )
                    }),
            );
        let right = side_panel(height, cx)
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .child(t!("new_instance.result").to_string()),
            )
            .child(summary)
            .child(
                div()
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(t!("new_instance.description").to_string()),
            );
        h_flex()
            .items_start()
            .gap(px(16.))
            .h(px(height))
            .child(left)
            .child(right)
            .into_any_element()
    }
}
