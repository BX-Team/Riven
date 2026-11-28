use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use rust_i18n::t;

use super::SettingsView;
use crate::gui::common::assets;
use moonglass::theme::ActiveTheme as _;
use moonglass::{self, Button, ButtonSize, IconName, W_SEMIBOLD, h_flex, icon, v_flex};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The About page's link buttons: id, title key, address.
const LINKS: [(&str, &str, &str); 4] = [
    ("website", "about.website", "https://bxteam.org/riven"),
    ("docs", "about.docs", "https://bxteam.org/docs/riven"),
    ("discord", "about.discord", "https://discord.gg/qNyybSSPm5"),
    ("source", "about.source", REPOSITORY),
];

/// What a bug report needs to know about this build and machine.
fn build_facts(window: &Window) -> Vec<(String, String)> {
    let renderer = match window.gpu_specs() {
        Some(gpu) if gpu.is_software_emulated => {
            format!("{} ({})", gpu.device_name, t!("about.software"))
        }
        Some(gpu) => format!("{} · {}", gpu.device_name, gpu.driver_name),
        None if cfg!(target_os = "macos") => "Metal".into(),
        None if cfg!(target_os = "windows") => "Direct3D 11".into(),
        None => "wgpu".into(),
    };
    vec![
        (t!("about.version").into(), env!("CARGO_PKG_VERSION").into()),
        (t!("about.commit").into(), env!("RIVEN_REV").into()),
        (
            t!("about.build").into(),
            if cfg!(debug_assertions) {
                "debug".into()
            } else {
                "release".into()
            },
        ),
        (
            t!("about.system").into(),
            format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH),
        ),
        (
            t!("about.toolkit").into(),
            format!("moonglass {}", moonglass::VERSION),
        ),
        (t!("about.renderer").into(), renderer),
        (t!("about.license").into(), env!("CARGO_PKG_LICENSE").into()),
    ]
}

impl SettingsView {
    pub(super) fn about(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let c = theme.colors;
        let mono = theme.mono.clone();
        let facts = build_facts(window);
        let report = facts
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\n");
        let rows = facts
            .into_iter()
            .map(|(label, value)| {
                h_flex()
                    .min_w_0()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(18.))
                    .py(px(11.))
                    .child(div().flex_none().child(label))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(px(12.))
                            .text_color(c.text2)
                            .child(value),
                    )
                    .into_any_element()
            })
            .collect();
        let info = super::card(10., rows, cx).overflow_hidden();
        let copy = h_flex()
            .id("copy-info")
            .h(px(38.))
            .px(px(14.))
            .gap(px(8.))
            .rounded(px(8.))
            .bg(c.text)
            .text_color(c.bg)
            .font_weight(W_SEMIBOLD)
            .cursor_pointer()
            .hover(|d| d.opacity(0.9))
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(report.clone()));
                moonglass::toast::show(
                    moonglass::toast::ToastKind::Success,
                    t!("about.copied"),
                    cx,
                );
            })
            .child(icon(IconName::Copy, c.bg).size(px(14.)))
            .child(t!("about.copy").to_string());
        let buttons = h_flex()
            .flex_wrap()
            .gap(px(8.))
            .child(copy)
            .children(LINKS.iter().map(|&(id, title, url)| {
                Button::new(id)
                    .outline()
                    .size(ButtonSize::Md)
                    .label(t!(title))
                    .on_click(move |_, _, cx| cx.open_url(url))
            }));
        let footer = v_flex()
            .gap(px(6.))
            .pt(px(14.))
            .border_t_1()
            .border_color(c.border)
            .text_size(px(12.))
            .text_color(c.muted)
            .child(super::link(
                "open-licenses",
                t!("about.licenses_n", n = super::licenses::count()),
                super::licenses::open,
                cx,
            ))
            .child(t!("about.disclaimer").to_string());
        vec![
            h_flex()
                .gap(px(14.))
                .child(gpui::img(assets::LOGO).size(px(52.)).flex_none())
                .child(
                    v_flex()
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child("Riven Launcher"),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_color(c.muted)
                                .child(t!("about.tagline").to_string()),
                        ),
                )
                .into_any_element(),
            self.mark("updates", super::general::updates(cx), cx),
            self.mark("info", info, cx),
            self.mark("copy", buttons, cx),
            self.mark("licenses", footer, cx),
        ]
    }
}
