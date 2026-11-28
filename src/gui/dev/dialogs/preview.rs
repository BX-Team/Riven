use gpui::{
    AnyElement, App, AppContext as _, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px,
};
use riven_format::Reason;
use riven_resolve::Plan;
use rust_i18n::t;

use super::{cancel, close};
use crate::gui::dev::DevView;
use crate::gui::widgets::dialog::{dialog_shell, open};
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, h_flex, v_flex};

/// The lines of a plan the way `riven` prints them: `+` added, `~` updated, `-` removed.
fn plan_view(plan: &Plan, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let c = theme.colors;
    let line = |mark: &'static str, color, text: String, note: Option<String>| {
        h_flex()
            .items_start()
            .gap(px(8.))
            .child(div().flex_none().text_color(color).child(mark))
            .child(div().flex_1().min_w_0().child(text))
            .children(note.map(|n| div().flex_none().text_color(c.muted).child(n)))
    };
    let dependency = t!("dev.dependency").to_string();
    let mut lines: Vec<AnyElement> = Vec::new();
    for e in &plan.add {
        let note = (e.reason == Reason::Dependency).then(|| dependency.clone());
        let text = format!("{} {}", e.id, e.file.path.file_name());
        lines.push(line("+", c.ok, text, note).into_any_element());
    }
    for (old, new) in &plan.update {
        let text = format!(
            "{} {} → {}",
            new.id,
            old.file.path.file_name(),
            new.file.path.file_name()
        );
        lines.push(line("~", c.warn, text, None).into_any_element());
    }
    for e in &plan.remove {
        let text = format!("{} {}", e.id, e.file.path.file_name());
        lines.push(line("-", moonglass::theme::danger(), text, None).into_any_element());
    }
    for p in &plan.problems {
        lines.push(line("!", c.warn, p.to_string(), None).into_any_element());
    }
    for n in &plan.notes {
        lines.push(line("·", c.muted, n.clone(), None).into_any_element());
    }
    v_flex()
        .id("plan-lines")
        .max_h(px(320.))
        .overflow_y_scroll()
        .gap(px(4.))
        .p(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(c.border)
        .bg(c.bg)
        .font_family(theme.mono.clone())
        .text_size(px(12.))
        .text_color(c.text2)
        .children(lines)
        .into_any_element()
}

/// Shows a planned change of `riven.json` and applies it on confirmation.
pub struct PlanPreview {
    title: SharedString,
    plan: Plan,
    view: WeakEntity<DevView>,
}

impl Render for PlanPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let changes = !self.plan.is_empty();
        let (plan, view) = (self.plan.clone(), self.view.clone());
        let apply = Button::new("apply")
            .primary()
            .size(ButtonSize::Md)
            .label(t!("dev.apply"))
            .disabled(!changes)
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| this.apply_plan(&plan, cx));
                close(cx);
            });
        dialog_shell(
            self.title.clone(),
            t!("dev.preview_hint"),
            plan_view(&self.plan, cx),
            vec![cancel(), apply],
            cx,
        )
    }
}

pub fn open_preview(
    title: SharedString,
    plan: Plan,
    view: WeakEntity<DevView>,
    _: &mut Window,
    cx: &mut App,
) {
    let preview = cx.new(|_| PlanPreview { title, plan, view });
    open(preview.into(), 560., cx);
}
