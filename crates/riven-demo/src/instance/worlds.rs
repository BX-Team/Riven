use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::ToastKind;
use moonglass::{
    ActionMenu, Button, IconName, MenuEntry, Tone, W_SEMIBOLD, chip, h_flex, icon, motion,
    placeholder, v_flex,
};

use crate::data::INSTANCES;
use crate::instance::quick_play::SERVERS;
use crate::shell::app::Demo;
use crate::shell::app::MENU_WIDTH;
use crate::shell::app::unavailable;
use crate::shell::launch_bar::Phase;

impl Demo {
    pub(crate) fn render_worlds(
        &self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let worlds = INSTANCES[ix].worlds;
        if worlds.is_empty() {
            return placeholder(
                IconName::Globe,
                "No worlds yet".into(),
                "They appear here after the first game.".into(),
                cx,
            )
            .into_any_element();
        }
        let running = self.phase(ix) != Phase::Idle;
        let cards = worlds.iter().enumerate().map(|(w, world)| {
            let backups = self.backups[ix][w];
            let key = format!("world:{ix}:{w}");
            let hover = motion::hover(SharedString::from(format!("{key}:hover")), window, cx);
            let border = motion::animate(
                SharedString::from(format!("{key}:border")),
                if hover.on { c.border } else { c.row },
                window,
                cx,
            );
            let mode_tone = match world.mode {
                "Hardcore" => Tone::Danger,
                "Creative" => Tone::Accent,
                _ => Tone::Ok,
            };
            let mut chips = vec![chip(world.mode, mode_tone, cx)];
            if world.mode != "Hardcore" {
                chips.push(chip(world.difficulty, Tone::Muted, cx));
            }
            chips.push(chip(INSTANCES[ix].minecraft, Tone::Muted, cx));
            chips.push(chip(format!("day {}", world.day), Tone::Muted, cx));
            let meta = format!(
                "played {} · {} · {}",
                world.played,
                world.size,
                match backups {
                    0 => "no backups".to_owned(),
                    1 => "1 backup".to_owned(),
                    n => format!("{n} backups"),
                }
            );
            let name = world.name;
            let seed = 4_206_913_377_u64.wrapping_mul(w as u64 + ix as u64 + 1);
            let entries = vec![
                MenuEntry::action("Copy seed", move |_, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(seed.to_string()));
                    moonglass::toast::show(ToastKind::Success, format!("Seed {seed} copied"), cx)
                })
                .icon(IconName::Copy),
                MenuEntry::action("Copy to instance", move |_, cx| {
                    unavailable("Copying worlds", cx)
                })
                .icon(IconName::FolderPlus),
                MenuEntry::Separator,
                MenuEntry::action("Delete world", move |_, cx| {
                    unavailable("Deleting worlds", cx)
                })
                .icon(IconName::Trash)
                .danger()
                .disabled(running),
            ];
            hover
                .track(h_flex().id(("world", w)))
                .gap(px(14.))
                .mx(px(18.))
                .px(px(14.))
                .py(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(border)
                .bg(c.panel)
                .child(
                    div()
                        .size(px(48.))
                        .flex_none()
                        .rounded(px(9.))
                        .bg(c.sel)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(IconName::Globe, c.muted).size(px(22.))),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(5.))
                        .child(
                            div()
                                .font_weight(W_SEMIBOLD)
                                .text_size(px(14.))
                                .truncate()
                                .child(name),
                        )
                        .child(h_flex().gap(px(5.)).flex_wrap().children(chips))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .truncate()
                                .child(meta),
                        ),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .gap(px(6.))
                        .child(
                            Button::new(("world-play", w))
                                .outline()
                                .icon(IconName::Play)
                                .label("Play")
                                .disabled(running)
                                .on_click(cx.listener(move |this, _, _, cx| this.play(ix, cx))),
                        )
                        .child(
                            Button::new(("world-backup", w))
                                .outline()
                                .icon(IconName::Plus)
                                .label("Back up")
                                .tooltip("Save a backup of the world; the game may be running")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.backups[ix][w] += 1;
                                    moonglass::toast::show(
                                        ToastKind::Success,
                                        format!("{name} backed up"),
                                        cx,
                                    );
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new(("world-backups", w))
                                .ghost()
                                .icon(IconName::History)
                                .tooltip(format!("Backups ({backups})"))
                                .on_click(|_, _, cx| unavailable("Restoring backups", cx)),
                        )
                        .child(
                            ActionMenu::new(
                                ("world-menu", w),
                                Button::new(("world-more", w))
                                    .ghost()
                                    .icon(IconName::More)
                                    .tooltip("Actions"),
                                entries,
                            )
                            .width(px(MENU_WIDTH)),
                        ),
                )
        });
        v_flex()
            .id("worlds")
            .size_full()
            .overflow_y_scroll()
            .py(px(14.))
            .gap(px(10.))
            .child(
                div()
                    .px(px(18.))
                    .text_color(c.muted)
                    .child(format!("Worlds: {}", worlds.len())),
            )
            .children(cards)
            .child(
                div()
                    .px(px(18.))
                    .pt(px(6.))
                    .text_size(px(12.))
                    .font_weight(W_SEMIBOLD)
                    .text_color(c.muted)
                    .child("Servers"),
            )
            .children(SERVERS.iter().enumerate().map(|(n, (name, address))| {
                h_flex()
                    .id(("server", n))
                    .gap(px(14.))
                    .mx(px(18.))
                    .px(px(14.))
                    .py(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(c.row)
                    .bg(c.panel)
                    .child(
                        div()
                            .size(px(48.))
                            .flex_none()
                            .rounded(px(9.))
                            .bg(c.sel)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::Server, c.muted).size(px(22.))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(5.))
                            .child(
                                div()
                                    .font_weight(W_SEMIBOLD)
                                    .text_size(px(14.))
                                    .child(*name),
                            )
                            .child(div().text_size(px(12.)).text_color(c.muted).child(*address)),
                    )
                    .child(
                        Button::new(("server-play", n))
                            .outline()
                            .icon(IconName::Play)
                            .label("Join")
                            .disabled(running)
                            .on_click(cx.listener(move |this, _, _, cx| this.play(ix, cx))),
                    )
            }))
            .into_any_element()
    }
}
