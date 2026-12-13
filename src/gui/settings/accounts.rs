use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
    relative,
};
use riven_format::AccountKind;
use rust_i18n::t;

use super::{SettingsView, card, prefs, row, write};
use crate::gui::accounts;
use crate::gui::accounts::bxid;
use crate::gui::accounts::microsoft;
use crate::gui::accounts::offline;
use crate::gui::common::sound;
use crate::gui::common::state::AppState;
use crate::gui::widgets::tiles;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Button, ButtonSize, IconName, Switch, W_SEMIBOLD, h_flex, icon, v_flex};

impl SettingsView {
    pub(super) fn accounts(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let st = AppState::global(cx).read(cx);
        let accounts = st.accounts.accounts.clone();
        let active = st
            .settings
            .selected_account
            .clone()
            .or_else(|| accounts.first().map(|a| a.id.clone()));
        let mut rows = Vec::new();
        if accounts.is_empty() {
            rows.push(
                div()
                    .px(px(18.))
                    .py(px(16.))
                    .text_color(c.muted)
                    .child(t!("accounts.none").to_string())
                    .into_any_element(),
            );
        }
        for (i, a) in accounts.iter().enumerate() {
            let is_active = active.as_deref() == Some(a.id.as_str());
            let select_id = a.id.clone();
            let remove_id = a.id.clone();
            let remove_name = a.name.clone();
            let taken = a.kind == AccountKind::Offline
                && crate::gui::play::PlayState::global(cx)
                    .read(cx)
                    .is_taken(&a.name);
            let kind = match a.kind {
                AccountKind::Microsoft => t!("accounts.microsoft"),
                AccountKind::Offline if taken => t!("accounts.taken"),
                AccountKind::Offline => t!("accounts.offline"),
            };
            rows.push(
                h_flex()
                    .gap(px(12.))
                    .px(px(18.))
                    .py(px(12.))
                    .child(
                        tiles::account_tile(
                            &a.name,
                            tiles::account_head(a, cx).as_deref(),
                            36.,
                            4.,
                            cx,
                        )
                        .text_color(c.accent),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(W_SEMIBOLD).child(a.name.clone()))
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(12.))
                                    .text_color(if taken { c.warn } else { c.muted })
                                    .child(kind.to_string()),
                            ),
                    )
                    .map(|row| {
                        if is_active {
                            row.child(
                                h_flex()
                                    .gap(px(6.))
                                    .text_color(c.ok)
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(icon(IconName::Check, c.ok).size(px(14.)))
                                    .child(t!("accounts.active").to_string()),
                            )
                        } else {
                            row.child(
                                Button::new(SharedString::from(format!("use-{i}")))
                                    .label(t!("accounts.use"))
                                    .on_click(move |_, _, cx| {
                                        let id = select_id.clone();
                                        write(cx, |s| s.selected_account = Some(id));
                                    }),
                            )
                        }
                    })
                    .child(
                        Button::new(SharedString::from(format!("remove-{i}")))
                            .ghost()
                            .icon(IconName::Trash)
                            .tooltip(t!("accounts.remove"))
                            .on_click(move |_, window, cx| {
                                accounts::confirm_remove_account(
                                    remove_id.clone(),
                                    remove_name.clone(),
                                    window,
                                    cx,
                                )
                            }),
                    )
                    .into_any_element(),
            );
        }
        vec![
            self.mark("accounts", card(10., rows, cx), cx),
            h_flex()
                .gap(px(8.))
                .child(
                    Button::new("settings-add-microsoft")
                        .primary()
                        .size(ButtonSize::Md)
                        .label(t!("accounts.add_microsoft"))
                        .on_click(|_, window, cx| microsoft::open_add_microsoft(window, cx)),
                )
                .child(
                    Button::new("settings-add-offline")
                        .size(ButtonSize::Md)
                        .label(t!("accounts.add_offline"))
                        .on_click(|_, window, cx| offline::open_add_offline(window, cx)),
                )
                .into_any_element(),
        ]
    }

    pub(super) fn bxid(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let bxid = crate::gui::play::PlayState::enabled(cx);
        let main = h_flex()
            .gap(px(16.))
            .px(px(18.))
            .py(px(16.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(W_SEMIBOLD)
                            .child(t!("bxid.enabled").to_string()),
                    )
                    .child(
                        div()
                            .mt(px(3.))
                            .text_color(c.muted)
                            .line_height(relative(1.45))
                            .child(t!("bxid.enabled_hint").to_string()),
                    ),
            )
            .child(
                Switch::new("bxid-enabled", bxid)
                    .large()
                    .accessible(t!("bxid.enabled").to_string())
                    .on_change(|v, _, cx| write(cx, |s| s.bxid_off = !v)),
            );
        let main = card(10., vec![main.into_any_element()], cx).into_any_element();
        if !bxid {
            return vec![
                main,
                div()
                    .px(px(18.))
                    .py(px(16.))
                    .rounded(px(10.))
                    .border_1()
                    .border_dashed()
                    .border_color(super::edge(cx))
                    .bg(super::card_bg(cx))
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(t!("bxid.off_note").to_string())
                    .into_any_element(),
            ];
        }
        let (skins, sound) = {
            let p = prefs(cx);
            (!p.skins_agent_off, !p.alert_sound_off)
        };
        let skins = row(
            t!("bxid.skins").to_string(),
            Some(t!("bxid.skins_hint").into()),
            Switch::new("bxid-skins", skins)
                .large()
                .accessible(t!("bxid.skins").to_string())
                .on_change(|v, _, cx| write(cx, |s| s.skins_agent_off = !v)),
            cx,
        );
        let sound = row(
            t!("bxid.sound").to_string(),
            Some(t!("bxid.sound_hint").into()),
            h_flex()
                .gap(px(10.))
                .child(
                    Button::new("bxid-sound-test")
                        .outline()
                        .icon(IconName::Play)
                        .tooltip(t!("bxid.sound_test"))
                        .on_click(|_, _, _| sound::chime()),
                )
                .child(
                    Switch::new("bxid-sound", sound)
                        .large()
                        .accessible(t!("bxid.sound").to_string())
                        .on_change(|v, _, cx| write(cx, |s| s.alert_sound_off = !v)),
                ),
            cx,
        );
        let options = card(
            10.,
            vec![self.mark("skins", skins, cx), self.mark("sound", sound, cx)],
            cx,
        );
        vec![
            self.mark("bxid", main, cx),
            bxid::accounts_card(cx),
            options.into_any_element(),
        ]
    }
}
