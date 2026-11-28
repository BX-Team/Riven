use std::collections::BTreeMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, FontWeight, IntoElement, ParentElement as _, SharedString,
    Styled as _, div, px, relative,
};
use riven_format::{Instance, Release, State};
use riven_sync::remote;
use riven_sync::update::Request;
use rust_i18n::t;

use super::InstanceSettings;
use crate::gui::common::runtime;
use crate::gui::common::session;
use crate::gui::common::state::AppState;
use crate::gui::widgets::dialog;
use crate::gui::widgets::help;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    self, Button, ButtonSize, Dropdown, IconName, MenuItem, Section, Switch, W_SEMIBOLD, h_flex,
    icon, motion, setting_row, v_flex,
};

const CHANNELS: [&str; 2] = ["stable", "beta"];

/// What the pack's channel serves now, looked up when the Pack page is first shown.
pub(super) enum Remote {
    Unchecked,
    Checking,
    Ready(Box<Release>),
    Failed(SharedString),
}

/// The pack an instance was installed from, and the changes to it waiting to be applied.
pub(super) struct PackPanel {
    pub(super) state: State,
    /// The instance, when its pack follows a Modrinth project or GitHub releases.
    pub(super) upstream: Option<Instance>,
    pub(super) channel: String,
    pub(super) groups: BTreeMap<String, bool>,
    pub(super) remote: Remote,
}

/// Asks before letting the player add mods to a pack instance.
pub fn confirm_unlock(id: String, cx: &mut App) {
    dialog::confirm(
        t!("confirm.unlock_title"),
        t!("confirm.unlock_body"),
        t!("confirm.unlock_action"),
        move |_, cx| set_own_mods(&id, true, cx),
        cx,
    );
}

fn set_own_mods(id: &str, on: bool, cx: &mut App) {
    let state = AppState::global(cx);
    let Some(store) = state.read(cx).store.clone() else {
        return;
    };
    match store.load(id) {
        Ok(mut instance) => {
            instance.own_mods = on;
            state.update(cx, |s, cx| s.save_instance(id, &instance, cx));
        }
        Err(e) => tracing::error!("{e}"),
    }
}

impl InstanceSettings {
    /// The pointer the pack is followed through, on the picked channel.
    fn pointer(pack: &PackPanel) -> String {
        remote::with_channel(&pack.state.source, &pack.channel)
            .unwrap_or_else(|| pack.state.source.clone())
    }

    /// Reads what the picked channel serves, for its version and optional groups.
    pub(super) fn check_pack(&mut self, cx: &mut Context<Self>) {
        let Some(pack) = &mut self.pack else {
            return;
        };
        pack.remote = Remote::Checking;
        let source = Self::pointer(pack);
        let upstream = pack.upstream.clone();
        let id = self.id.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = runtime::spawn(async move {
                let store = riven_sync::Store::default_location()
                    .ok_or_else(|| "no data directory".to_owned())?;
                let release =
                    riven_sync::update::preview(&store, &riven_sources::client(), &source, None)
                        .await
                        .map_err(|e| e.to_string())?;
                let newer = match upstream {
                    Some(instance) => Some(
                        riven_launch::modpack::newer(&instance)
                            .await
                            .map_err(|e| e.to_string())?,
                    ),
                    None => None,
                };
                Ok::<_, String>((release, newer))
            })
            .await
            .unwrap_or_else(|_| Err(String::new()));
            let _ = this.update(cx, |this, cx| {
                if let Ok((_, Some(newer))) = &found {
                    let newer = newer.clone();
                    AppState::global(cx).update(cx, |s, cx| {
                        match newer {
                            Some(version) => s.pack_updates.insert(
                                id,
                                crate::gui::common::session::PackUpdate::Upstream(version),
                            ),
                            None => s.pack_updates.remove(&id),
                        };
                        cx.notify();
                    });
                }
                if let Some(pack) = &mut this.pack {
                    pack.remote = match found {
                        Ok((release, _)) => {
                            for g in &release.groups {
                                pack.groups.entry(g.id.clone()).or_insert(g.default);
                            }
                            Remote::Ready(Box::new(release))
                        }
                        Err(e) => Remote::Failed(e.into()),
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Group switches that differ from what is installed, as `+id` / `-id`.
    fn group_changes(pack: &PackPanel) -> Vec<String> {
        pack.groups
            .iter()
            .filter(|(id, on)| pack.state.groups.get(*id) != Some(on))
            .map(|(id, on)| format!("{}{id}", if *on { "+" } else { "-" }))
            .collect()
    }

    /// Installs the pack again with the picked channel and groups, or its newer version.
    fn apply_pack(&mut self, cx: &mut Context<Self>) {
        let Some(pack) = &self.pack else {
            return;
        };
        let id = self.id.clone();
        if pack.upstream.is_some() && Self::group_changes(pack).is_empty() {
            AppState::global(cx).update(cx, |s, cx| {
                s.update_pack(&id, cx);
                s.close_modal(cx);
            });
            return;
        }
        let request = Request {
            source: Some(Self::pointer(pack)),
            groups: Self::group_changes(pack),
            ..Request::default()
        };
        AppState::global(cx).update(cx, |s, cx| {
            s.install_pack(&id, request, cx);
            moonglass::toast::show(
                moonglass::toast::ToastKind::Info,
                t!("instance_settings.pack_applying"),
                cx,
            );
            s.close_modal(cx);
        });
    }

    pub(super) fn render_pack(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let Some(pack) = &self.pack else {
            return div().into_any_element();
        };
        let busy = AppState::global(cx)
            .read(cx)
            .sessions
            .get(&self.id)
            .is_some_and(session::Session::busy);
        let view = cx.entity().downgrade();
        let upstream = pack.upstream.as_ref();
        let source = match (
            upstream.and_then(|i| i.modrinth.as_ref()),
            upstream.and_then(|i| i.github.as_ref()),
        ) {
            (Some(m), _) => format!("https://modrinth.com/modpack/{}", m.project),
            (None, Some(g)) => format!("https://github.com/{}/releases/tag/{}", g.repo, g.tag),
            _ => pack.state.source.trim_start_matches(r"\\?\").to_owned(),
        };
        let copy = source.clone();
        let channels: Vec<MenuItem> = CHANNELS
            .iter()
            .map(|c| (*c).to_owned())
            .chain(
                (!CHANNELS.contains(&pack.channel.as_str()) && !pack.channel.is_empty())
                    .then(|| pack.channel.clone()),
            )
            .map(|c| MenuItem::new(c.clone(), c))
            .collect();
        let has_channels = remote::channel_of(&pack.state.source).is_some();
        let latest = match (&pack.remote, &pack.upstream) {
            (Remote::Ready(_), Some(_)) => AppState::global(cx)
                .read(cx)
                .pack_updates
                .get(&self.id)
                .map(|v| v.version().to_owned()),
            (Remote::Ready(release), None) => Some(release.version.clone()),
            _ => None,
        };
        let newer = latest.as_ref().is_some_and(|v| *v != pack.state.version);
        let changes = !Self::group_changes(pack).is_empty()
            || remote::channel_of(&pack.state.source).is_some_and(|c| c != pack.channel);
        let status: AnyElement = match &pack.remote {
            Remote::Unchecked => div().into_any_element(),
            Remote::Checking => h_flex()
                .gap(px(8.))
                .text_color(c.muted)
                .child(motion::spinner(
                    "pack-check",
                    icon(IconName::Loader, c.muted).size(px(13.)),
                    cx,
                ))
                .child(t!("instance_settings.pack_checking").to_string())
                .into_any_element(),
            Remote::Failed(e) => div()
                .text_color(c.warn)
                .line_height(relative(1.4))
                .child(e.clone())
                .into_any_element(),
            Remote::Ready(_) if newer => div()
                .text_color(c.accent)
                .child(
                    t!(
                        "instance_settings.pack_newer",
                        version = latest.clone().unwrap_or_default()
                    )
                    .to_string(),
                )
                .into_any_element(),
            Remote::Ready(_) => div()
                .text_color(c.ok)
                .child(t!("instance_settings.pack_current").to_string())
                .into_any_element(),
        };
        let groups: Vec<AnyElement> = match &pack.remote {
            Remote::Ready(release) => release
                .groups
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    let on = pack.groups.get(&g.id).copied().unwrap_or(g.default);
                    let (id, view) = (g.id.clone(), view.clone());
                    h_flex()
                        .gap(px(12.))
                        .px(px(18.))
                        .py(px(12.))
                        .when(i > 0, |r| r.border_t_1().border_color(c.row))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(W_SEMIBOLD).child(g.name.clone()))
                                .when_some(g.description.clone(), |col, d| {
                                    col.child(div().text_size(px(12.)).text_color(c.muted).child(d))
                                }),
                        )
                        .child(
                            Switch::new(("pack-group", i), on)
                                .accessible(g.name.clone())
                                .on_change(move |on, _, cx| {
                                    let id = id.clone();
                                    let _ = view.update(cx, |this, cx| {
                                        if let Some(pack) = &mut this.pack {
                                            pack.groups.insert(id, on);
                                        }
                                        cx.notify();
                                    });
                                }),
                        )
                        .into_any_element()
                })
                .collect(),
            _ => Vec::new(),
        };
        let groups_ready = matches!(pack.remote, Remote::Ready(_));
        let own_mods = AppState::global(cx)
            .read(cx)
            .instance(&self.id)
            .is_some_and(|i| i.own_mods);
        let unlock_id = self.id.clone();
        let pick = view.clone();
        v_flex()
            .gap(px(14.))
            .child(
                Section::new()
                    .row(setting_row(
                        t!("instance_settings.pack_source").to_string(),
                        None,
                        h_flex()
                            .gap(px(6.))
                            .max_w(px(380.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(mono)
                                    .text_size(px(12.))
                                    .text_color(c.text2)
                                    .child(source),
                            )
                            .child(
                                moonglass::copy_button("pack-copy", move |_| copy.clone(), cx)
                                    .ghost()
                                    .size(ButtonSize::Xs),
                            ),
                        cx,
                    ))
                    .row(setting_row(
                        t!("instance_settings.pack_version").to_string(),
                        Some(if pack.upstream.is_some() {
                            t!("instance_settings.pack_version_modrinth").into()
                        } else {
                            t!("instance_settings.pack_version_hint").into()
                        }),
                        h_flex()
                            .gap(px(12.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(pack.state.version.clone()),
                            )
                            .child(status)
                            .child(
                                Button::new("pack-check-now")
                                    .icon(IconName::Refresh)
                                    .label(t!("instance_settings.pack_check"))
                                    .disabled(matches!(pack.remote, Remote::Checking))
                                    .on_click(cx.listener(|this, _, _, cx| this.check_pack(cx))),
                            ),
                        cx,
                    ))
                    .when(has_channels, |section| {
                        section.row(setting_row(
                            t!("instance_settings.pack_channel").to_string(),
                            Some(t!("instance_settings.pack_channel_hint").into()),
                            h_flex()
                                .gap(px(8.))
                                .child(
                                    Dropdown::new(
                                        "pack-channel",
                                        channels,
                                        Some(pack.channel.clone().into()),
                                        move |v, _, cx| {
                                            let _ = pick.update(cx, |this, cx| {
                                                if let Some(pack) = &mut this.pack {
                                                    pack.channel = v.to_string();
                                                }
                                                this.check_pack(cx);
                                            });
                                        },
                                    )
                                    .width(px(160.)),
                                )
                                .child(help::button(
                                    "help-channel",
                                    "cli/installing#riven-install",
                                    cx,
                                )),
                            cx,
                        ))
                    })
                    .row(setting_row(
                        t!("instance_settings.own_mods").to_string(),
                        Some(t!("instance_settings.own_mods_hint").into()),
                        Switch::new("own-mods", own_mods)
                            .accessible(t!("instance_settings.own_mods"))
                            .on_change(move |on, _, cx| {
                                if on {
                                    confirm_unlock(unlock_id.clone(), cx)
                                } else {
                                    set_own_mods(&unlock_id, false, cx)
                                }
                            }),
                        cx,
                    )),
            )
            .child(
                div()
                    .pt(px(4.))
                    .font_weight(W_SEMIBOLD)
                    .child(t!("instance_settings.pack_groups").to_string()),
            )
            .child(
                v_flex()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .map(|card| {
                        if !groups_ready {
                            card.child(
                                div()
                                    .px(px(18.))
                                    .py(px(12.))
                                    .text_color(c.muted)
                                    .child(t!("instance_settings.pack_groups_wait").to_string()),
                            )
                        } else if groups.is_empty() {
                            card.child(
                                div()
                                    .px(px(18.))
                                    .py(px(12.))
                                    .text_color(c.muted)
                                    .child(t!("instance_settings.pack_no_groups").to_string()),
                            )
                        } else {
                            card.children(groups)
                        }
                    }),
            )
            .when(newer || changes, |col| {
                col.child(
                    h_flex()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(t!("instance_settings.pack_apply_hint").to_string()),
                        )
                        .child(
                            Button::new("pack-apply")
                                .primary()
                                .icon(IconName::Refresh)
                                .label(if changes {
                                    t!("instance_settings.pack_apply")
                                } else {
                                    t!(
                                        "instance_settings.pack_update",
                                        version = latest.unwrap_or_default()
                                    )
                                })
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.apply_pack(cx))),
                        ),
                )
            })
            .into_any_element()
    }
}
