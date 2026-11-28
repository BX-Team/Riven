use gpui::{
    App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_base::PopoverState;
use moonglass::theme::ActiveTheme as _;
use moonglass::{IconName, UiText as _, h_flex, icon, motion, v_flex};

use crate::data::INSTANCES;
use crate::instance::WORLDS_TAB;
use crate::shell::app::Demo;
use crate::shell::app::popup_shadow;

/// The made-up multiplayer list every demo instance shows.
pub(crate) const SERVERS: &[(&str, &str)] = &[
    ("Survival SMP", "smp.example.org"),
    ("Home server", "192.168.1.20:25565"),
];

/// The menu behind the arrow on Play: recent worlds and servers, each a pretend launch.
pub(crate) fn quick_menu(
    app: &Entity<Demo>,
    ix: usize,
    popover: Entity<PopoverState>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Div {
    let c = cx.theme().colors;
    let worlds = INSTANCES[ix].worlds;
    let target = |key: String,
                  glyph: IconName,
                  name: &'static str,
                  detail: &'static str,
                  window: &mut Window,
                  cx: &mut App| {
        let hover = motion::hover(SharedString::from(format!("{key}:hover")), window, cx);
        let bg = motion::animate(
            SharedString::from(format!("{key}:bg")),
            if hover.on { c.row } else { c.row.opacity(0.) },
            window,
            cx,
        );
        let (app, popover) = (app.clone(), popover.clone());
        hover
            .track(h_flex().id(SharedString::from(key)))
            .flex_none()
            .h(px(40.))
            .px(px(6.))
            .gap(px(10.))
            .rounded(px(6.))
            .bg(bg)
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                popover.update(cx, |p, cx| p.dismiss(window, cx));
                app.update(cx, |this, cx| this.play(ix, cx));
            })
            .child(
                div()
                    .size(px(28.))
                    .flex_none()
                    .rounded(px(6.))
                    .bg(c.sel)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(glyph, c.muted).size(px(14.))),
            )
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .child(detail),
            )
            .into_any_element()
    };
    let caption = |text: &'static str| {
        div()
            .px(px(8.))
            .pt(px(6.))
            .pb(px(2.))
            .text_size(px(11.))
            .text_color(c.muted)
            .child(text)
            .into_any_element()
    };
    let mut rows = Vec::new();
    if !worlds.is_empty() {
        rows.push(caption("Worlds"));
        for (w, world) in worlds.iter().take(4).enumerate() {
            rows.push(target(
                format!("quick-world:{w}"),
                IconName::Globe,
                world.name,
                world.played,
                window,
                cx,
            ));
        }
    }
    rows.push(caption("Servers"));
    for (n, (name, address)) in SERVERS.iter().enumerate() {
        rows.push(target(
            format!("quick-server:{n}"),
            IconName::Server,
            name,
            address,
            window,
            cx,
        ));
    }
    let all = {
        let (app, popover) = (app.clone(), popover.clone());
        div()
            .id("quick-all")
            .h(px(32.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(c.row))
            .child(icon(IconName::LayoutGrid, c.muted).size(px(14.)))
            .child("All worlds and servers")
            .on_click(move |_, window, cx| {
                popover.update(cx, |p, cx| p.dismiss(window, cx));
                app.update(cx, |this, cx| {
                    this.tab = WORLDS_TAB;
                    cx.notify();
                });
            })
    };
    v_flex()
        .ui_text(cx)
        .w(px(300.))
        .p(px(4.))
        .gap(px(1.))
        .rounded(px(8.))
        .border_1()
        .border_color(c.border)
        .bg(c.panel)
        .shadow(popup_shadow(cx))
        .children(rows)
        .child(div().my(px(4.)).mx(px(4.)).h(px(1.)).bg(c.border))
        .child(all)
}
