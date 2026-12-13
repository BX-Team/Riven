use std::collections::BTreeMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Hsla, IntoElement, ParentElement as _, SharedString, Styled as _,
    Window, div, px, relative,
};
use riven_format::{Instance, Release, State};
use riven_sync::remote;
use riven_sync::update::Request;
use rust_i18n::t;

use super::InstanceSettings;
use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::settings::{card, row, segmented};
use crate::gui::widgets::dialog;
use crate::gui::widgets::help;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    self, Button, ButtonSize, IconName, Switch, W_SEMIBOLD, h_flex, icon, motion, v_flex,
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
pub fn confirm_unlock(id: String, window: &mut Window, cx: &mut App) {
    dialog::confirm(
        t!("confirm.unlock_title"),
        t!("confirm.unlock_body"),
        t!("confirm.unlock_action"),
        move |_, cx| set_own_mods(&id, true, cx),
        window,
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
    fn apply_pack(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pack) = &self.pack else {
            return;
        };
        let id = self.id.clone();
        if pack.upstream.is_some() && Self::group_changes(pack).is_empty() {
            moonglass::dialog::close(window, cx);
            AppState::global(cx).update(cx, |s, cx| s.update_pack(&id, cx));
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
        });
        moonglass::dialog::close(window, cx);
    }

    /// Checks the pack's files; the result comes as a toast when the check ends.
    fn repair_pack(&mut self, cx: &mut Context<Self>) {
        let id = self.id.clone();
        AppState::global(cx).update(cx, |s, cx| s.repair_pack(&id, cx));
    }

    fn version_card(&self, pack: &PackPanel, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let latest = pack.latest(cx, &self.id);
        let newer = pack.newer(cx, &self.id);
        let changes = pack.has_changes();
        let (text, tone): (String, Hsla) = match &pack.remote {
            Remote::Unchecked => (String::new(), c.muted),
            Remote::Checking => (t!("instance_settings.pack_checking").into(), c.muted),
            Remote::Failed(e) => (e.to_string(), c.warn),
            Remote::Ready(_) if newer.is_some() => (
                t!(
                    "instance_settings.pack_newer",
                    version = newer.clone().unwrap_or_default()
                )
                .into(),
                c.warn,
            ),
            Remote::Ready(_) => (t!("instance_settings.pack_current").into(), c.ok),
        };
        let checking = matches!(pack.remote, Remote::Checking);
        let name = match &pack.remote {
            Remote::Ready(release) => release.name.clone(),
            _ => self.instance.name.clone(),
        };
        let action = if newer.is_some() || changes {
            Button::new("pack-apply")
                .primary()
                .label(if changes {
                    t!("instance_settings.pack_apply")
                } else {
                    t!(
                        "instance_settings.pack_update",
                        version = latest.unwrap_or_default()
                    )
                })
                .disabled(busy)
                .on_click(cx.listener(|this, _, window, cx| this.apply_pack(window, cx)))
        } else {
            Button::new("pack-check-now")
                .label(if checking {
                    t!("instance_settings.pack_checking")
                } else {
                    t!("instance_settings.pack_check")
                })
                .disabled(checking)
                .on_click(cx.listener(|this, _, _, cx| this.check_pack(cx)))
        };
        let status = h_flex()
            .gap(px(14.))
            .px(px(20.))
            .py(px(16.))
            .child(
                div()
                    .size(px(38.))
                    .flex_none()
                    .rounded(px(10.))
                    .bg(tone.opacity(0.15))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|d| {
                        let glyph = icon(IconName::Refresh, tone).size(px(18.));
                        if checking {
                            d.child(motion::spinner(glyph, cx))
                        } else {
                            d.child(glyph)
                        }
                    }),
            )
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
                                    .flex_none()
                                    .text_size(px(15.))
                                    .font_weight(W_SEMIBOLD)
                                    .child(format!("{name} {}", pack.state.version)),
                            )
                            .when(!text.is_empty(), |row| {
                                row.child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(tone)
                                        .child(format!("· {text}")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .mt(px(3.))
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(if pack.upstream.is_some() {
                                t!("instance_settings.pack_version_modrinth").to_string()
                            } else {
                                t!("instance_settings.pack_version_hint").to_string()
                            }),
                    ),
            )
            .child(action);
        let mut rows = vec![status.into_any_element()];
        if remote::channel_of(&pack.state.source).is_some() {
            let mut channels: Vec<String> = CHANNELS.iter().map(|c| (*c).to_owned()).collect();
            if !pack.channel.is_empty() && !channels.contains(&pack.channel) {
                channels.push(pack.channel.clone());
            }
            let selected = channels
                .iter()
                .position(|c| *c == pack.channel)
                .unwrap_or(0);
            let view = cx.entity().downgrade();
            let picked = channels.clone();
            rows.push(
                row(
                    t!("instance_settings.pack_channel").to_string(),
                    Some(if pack.channel == "beta" {
                        t!("instance_settings.pack_channel_beta").into()
                    } else {
                        t!("instance_settings.pack_channel_hint").into()
                    }),
                    h_flex()
                        .gap(px(8.))
                        .child(segmented(
                            "pack-channel",
                            channels.into_iter().map(SharedString::from).collect(),
                            selected,
                            move |i, _, cx| {
                                let channel = picked[i].clone();
                                let _ = view.update(cx, |this, cx| {
                                    if let Some(pack) = &mut this.pack {
                                        pack.channel = channel;
                                    }
                                    this.check_pack(cx);
                                });
                            },
                            cx,
                        ))
                        .child(help::button(
                            "help-channel",
                            "cli/installing#riven-install",
                            cx,
                        )),
                    cx,
                )
                .px(px(20.))
                .into_any_element(),
            );
        }
        card(12., rows, cx).overflow_hidden().into_any_element()
    }

    fn groups_section(&self, pack: &PackPanel, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let view = cx.entity().downgrade();
        let note = |text: String| {
            div()
                .px(px(18.))
                .py(px(13.))
                .text_color(c.muted)
                .child(text)
                .into_any_element()
        };
        let rows: Vec<AnyElement> = match &pack.remote {
            Remote::Ready(release) if release.groups.is_empty() => {
                vec![note(t!("instance_settings.pack_no_groups").into())]
            }
            Remote::Ready(release) => release
                .groups
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    let on = pack.groups.get(&g.id).copied().unwrap_or(g.default);
                    let (id, view) = (g.id.clone(), view.clone());
                    row(
                        g.name.clone(),
                        g.description.clone().map(Into::into),
                        Switch::new(("pack-group", i), on)
                            .large()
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
                        cx,
                    )
                    .into_any_element()
                })
                .collect(),
            _ => vec![note(t!("instance_settings.pack_groups_wait").into())],
        };
        v_flex()
            .gap(px(8.))
            .child(
                h_flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(W_SEMIBOLD)
                            .text_color(c.text2)
                            .child(t!("instance_settings.pack_groups").to_string()),
                    )
                    .when(pack.has_changes(), |row| {
                        row.child(
                            div()
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(t!("instance_settings.pack_apply_hint").to_string()),
                        )
                    }),
            )
            .child(card(12., rows, cx))
            .into_any_element()
    }

    fn source_card(&self, pack: &PackPanel, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let upstream = pack.upstream.as_ref();
        let source = match (
            upstream.and_then(|i| i.modrinth.as_ref()),
            upstream.and_then(|i| i.github.as_ref()),
        ) {
            (Some(m), _) => format!("https://modrinth.com/modpack/{}", m.project),
            (None, Some(g)) => format!("https://github.com/{}/releases/tag/{}", g.repo, g.tag),
            _ => Self::pointer(pack).trim_start_matches(r"\\?\").to_owned(),
        };
        let copy = source.clone();
        let own_mods = AppState::global(cx)
            .read(cx)
            .instance(&self.id)
            .is_some_and(|i| i.own_mods);
        let unlock_id = self.id.clone();
        let link = h_flex()
            .gap(px(12.))
            .px(px(18.))
            .py(px(14.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(W_SEMIBOLD)
                            .child(t!("instance_settings.pack_source").to_string()),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .truncate()
                            .font_family(mono)
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(source),
                    ),
            )
            .child(
                moonglass::copy_button("pack-copy", move |_| copy.clone(), cx)
                    .outline()
                    .size(ButtonSize::Sm),
            );
        let repair = row(
            t!("instance_settings.repair").to_string(),
            Some(t!("instance_settings.repair_hint").into()),
            Button::new("pack-repair")
                .label(t!("instance_settings.repair_button"))
                .loading(busy)
                .disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.repair_pack(cx))),
            cx,
        );
        let unlock = row(
            t!("instance_settings.own_mods").to_string(),
            Some(t!("instance_settings.own_mods_hint").into()),
            Switch::new("own-mods", own_mods)
                .large()
                .accessible(t!("instance_settings.own_mods"))
                .on_change(move |on, window, cx| {
                    if on {
                        confirm_unlock(unlock_id.clone(), window, cx)
                    } else {
                        set_own_mods(&unlock_id, false, cx)
                    }
                }),
            cx,
        );
        let warn = own_mods.then(|| {
            h_flex()
                .items_start()
                .gap(px(8.))
                .mx(px(18.))
                .mb(px(14.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(c.warn.opacity(0.12))
                .text_color(c.warn)
                .text_size(px(12.))
                .line_height(relative(1.5))
                .child(
                    div()
                        .mt(px(2.))
                        .child(icon(IconName::Alert, c.warn).size(px(14.))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(t!("instance_settings.unlocked_note").to_string()),
                )
        });
        card(
            12.,
            vec![
                link.into_any_element(),
                repair.into_any_element(),
                v_flex().child(unlock).children(warn).into_any_element(),
            ],
            cx,
        )
        .into_any_element()
    }

    pub(super) fn render_pack(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(pack) = &self.pack else {
            return div().into_any_element();
        };
        let busy = self.busy(cx);
        v_flex()
            .gap(px(16.))
            .child(self.version_card(pack, busy, cx))
            .child(self.groups_section(pack, cx))
            .child(self.source_card(pack, busy, cx))
            .into_any_element()
    }
}

impl PackPanel {
    /// The newest version the pack offers, once checked.
    fn latest(&self, cx: &App, id: &str) -> Option<String> {
        match (&self.remote, &self.upstream) {
            (Remote::Ready(_), Some(_)) => AppState::global(cx)
                .read(cx)
                .pack_updates
                .get(id)
                .map(|v| v.version().to_owned()),
            (Remote::Ready(release), None) => Some(release.version.clone()),
            _ => None,
        }
    }

    /// The newer version than the installed one, when there is one.
    pub(super) fn newer(&self, cx: &App, id: &str) -> Option<String> {
        self.latest(cx, id).filter(|v| *v != self.state.version)
    }

    /// Whether the picked channel or optional parts differ from what is installed.
    fn has_changes(&self) -> bool {
        !InstanceSettings::group_changes(self).is_empty()
            || remote::channel_of(&self.state.source).is_some_and(|c| c != self.channel)
    }
}
