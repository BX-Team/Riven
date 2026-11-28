use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use rust_i18n::t;

use super::{SettingsView, prefs, write};
use crate::gui::common::assets;
use crate::gui::common::state::AppState;
use crate::gui::shell::updater;
use moonglass::theme::ActiveTheme as _;
use moonglass::{
    self, Button, ButtonSize, IconName, Section, Switch, W_SEMIBOLD, h_flex, icon, setting_row,
    v_flex,
};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The About page's link tiles: id, icon, title key, hint key, address.
const LINKS: [(&str, IconName, &str, &str, &str); 4] = [
    (
        "website",
        IconName::Globe,
        "about.website",
        "about.website_hint",
        "https://bxteam.org/riven",
    ),
    (
        "docs",
        IconName::BookOpen,
        "about.docs",
        "about.docs_hint",
        "https://bxteam.org/docs/riven",
    ),
    (
        "discord",
        IconName::Link,
        "about.discord",
        "about.discord_hint",
        "https://discord.gg/qNyybSSPm5",
    ),
    (
        "source",
        IconName::Code,
        "about.source",
        "about.source_hint",
        REPOSITORY,
    ),
];

/// A clickable card of the About page: an icon, a title and one line under it.
fn about_tile(
    id: &'static str,
    icon_name: IconName,
    title: SharedString,
    hint: SharedString,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let c = cx.theme().colors;
    h_flex()
        .id(id)
        .min_w_0()
        .gap(px(12.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(c.border)
        .bg(c.panel)
        .cursor_pointer()
        .hover(|t| t.bg(c.row))
        .child(
            div()
                .size(px(32.))
                .flex_none()
                .rounded(px(8.))
                .bg(c.sel)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(icon_name, c.accent).size(px(16.))),
        )
        .child(
            v_flex()
                .min_w_0()
                .child(div().font_weight(W_SEMIBOLD).truncate().child(title))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .truncate()
                        .child(hint),
                ),
        )
}

/// Where the update check stands, the button that runs it, and whether it runs at startup.
fn updates(cx: &App) -> AnyElement {
    use crate::gui::shell::updater::Update;
    let update = &AppState::global(cx).read(cx).update;
    let (status, button) = match update {
        Update::Idle => (
            t!("update.this", version = env!("CARGO_PKG_VERSION")),
            t!("update.check"),
        ),
        Update::Checking => (t!("update.checking"), t!("update.check")),
        Update::Available(r) | Update::Failed { release: r, .. } => (
            t!("update.available_title", version = r.version),
            t!("update.show"),
        ),
        Update::Downloading { release, .. } => (
            t!("update.available_title", version = release.version),
            t!("update.installing"),
        ),
    };
    let checking = matches!(update, Update::Checking);
    let automatic = !prefs(cx).manual_updates;
    Section::new()
        .row(setting_row(
            t!("update.title").to_string(),
            Some(status.into()),
            Button::new("check-update")
                .size(ButtonSize::Md)
                .icon(IconName::Refresh)
                .label(button)
                .disabled(checking)
                .on_click(|_, _, cx| updater::check_or_open(cx)),
            cx,
        ))
        .row(setting_row(
            t!("update.whats_new", version = env!("CARGO_PKG_VERSION")).to_string(),
            Some(t!("update.whats_new_hint").into()),
            Button::new("whats-new")
                .size(ButtonSize::Md)
                .icon(IconName::BookOpen)
                .label(t!("update.notes_show"))
                .on_click(|_, _, cx| updater::open_notes(cx)),
            cx,
        ))
        .row(setting_row(
            t!("update.auto").to_string(),
            Some(t!("update.auto_hint").into()),
            Switch::new("auto-update", automatic)
                .large()
                .accessible(t!("update.auto").to_string())
                .on_change(|v, _, cx| write(cx, |s| s.manual_updates = !v)),
            cx,
        ))
        .into_any_element()
}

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
        let mut section = Section::new();
        for (label, value) in facts {
            section = section.row(
                h_flex()
                    .gap(px(16.))
                    .px(px(18.))
                    .py(px(11.))
                    .child(div().flex_1().text_color(c.text2).child(label))
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(12.))
                            .truncate()
                            .child(value),
                    ),
            );
        }
        vec![
            h_flex()
                .gap(px(16.))
                .child(gpui::img(assets::LOGO).size(px(56.)).flex_none())
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .child("Riven Launcher"),
                        )
                        .child(
                            div()
                                .text_color(c.muted)
                                .child(t!("about.tagline").to_string()),
                        ),
                )
                .into_any_element(),
            updates(cx),
            section.into_any_element(),
            div()
                .grid()
                .grid_cols(3)
                .gap(px(10.))
                .children(LINKS.iter().map(|&(id, icon, title, hint, url)| {
                    about_tile(id, icon, t!(title).into(), t!(hint).into(), cx)
                        .on_click(move |_, _, cx| cx.open_url(url))
                }))
                .child(
                    about_tile(
                        "licenses",
                        IconName::FileText,
                        t!("about.licenses").into(),
                        t!("about.licenses_hint", n = super::licenses::count()).into(),
                        cx,
                    )
                    .on_click(|_, window, cx| super::licenses::open(window, cx)),
                )
                .child(
                    about_tile(
                        "copy-info",
                        IconName::Copy,
                        t!("about.copy").into(),
                        t!("about.copy_hint").into(),
                        cx,
                    )
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(report.clone()));
                        moonglass::toast::show(
                            moonglass::toast::ToastKind::Success,
                            t!("about.copied"),
                            cx,
                        );
                    }),
                )
                .into_any_element(),
            div()
                .text_size(px(12.))
                .text_color(c.muted)
                .line_height(relative(1.5))
                .child(t!("about.disclaimer").to_string())
                .into_any_element(),
        ]
    }
}
