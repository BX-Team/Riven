use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px, relative,
};
use rust_i18n::t;

use crate::gui::common::state::AppState;
use moonglass::theme::ActiveTheme as _;
use moonglass::{Button, ButtonSize, h_flex, v_flex};

pub fn field(
    label: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    v_flex()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(cx.theme().colors.muted)
                .child(label.into()),
        )
        .child(control)
}

/// What an account dialog opens when it is done, instead of closing: the first-run setup.
pub type Back = Rc<dyn Fn(&mut App)>;

pub fn leave(back: Option<&Back>, cx: &mut App) {
    match back {
        Some(back) => back(cx),
        None => AppState::global(cx).update(cx, |s, cx| s.close_modal(cx)),
    }
}

/// A dialog's title and description, its body, then Cancel and the main action.
pub fn dialog_frame(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    body: impl IntoElement,
    action: Button,
    back: Option<Back>,
    cx: &App,
) -> AnyElement {
    let cancel = Button::new("cancel")
        .outline()
        .size(ButtonSize::Md)
        .label(t!("common.cancel"))
        .on_click(move |_, _, cx| leave(back.as_ref(), cx));
    dialog_shell(title, description, body, vec![cancel, action], cx)
}

/// A dialog's title and description, its body, then `buttons` on the right of the footer.
pub fn dialog_shell(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    body: impl IntoElement,
    buttons: Vec<Button>,
    cx: &App,
) -> AnyElement {
    shell(title.into(), None, description.into(), body, buttons, cx)
}

/// [`dialog_shell`] with a "?" by the title that opens `docs` of the documentation.
pub fn dialog_shell_help(
    title: impl Into<SharedString>,
    docs: &'static str,
    description: impl Into<SharedString>,
    body: impl IntoElement,
    buttons: Vec<Button>,
    cx: &App,
) -> AnyElement {
    shell(
        title.into(),
        Some(docs),
        description.into(),
        body,
        buttons,
        cx,
    )
}

fn shell(
    title: SharedString,
    docs: Option<&'static str>,
    description: SharedString,
    body: impl IntoElement,
    buttons: Vec<Button>,
    cx: &App,
) -> AnyElement {
    let c = cx.theme().colors;
    v_flex()
        .child(
            v_flex()
                .gap(px(4.))
                .px(px(20.))
                .pt(px(18.))
                .pb(px(14.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .children(docs.map(|page| super::help::button("dialog-help", page, cx))),
                )
                .child(
                    div()
                        .text_color(c.muted)
                        .line_height(relative(1.5))
                        .child(description),
                ),
        )
        .child(div().px(px(20.)).pb(px(18.)).child(body))
        .child(
            h_flex()
                .justify_end()
                .gap(px(8.))
                .px(px(20.))
                .py(px(14.))
                .border_t_1()
                .border_color(c.border)
                .children(buttons),
        )
        .into_any_element()
}

pub fn open(view: gpui::AnyView, width: f32, cx: &mut App) {
    AppState::global(cx).update(cx, |s, cx| s.open_modal(view, px(width), cx));
}

type OnConfirm = Rc<dyn Fn(&mut Window, &mut App)>;

/// "Are you sure?" before something that cannot be undone.
pub struct Confirm {
    title: SharedString,
    message: SharedString,
    action: SharedString,
    on_confirm: OnConfirm,
}

impl Render for Confirm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on_confirm = self.on_confirm.clone();
        dialog_frame(
            self.title.clone(),
            self.message.clone(),
            div(),
            Button::new("confirm")
                .danger()
                .size(ButtonSize::Md)
                .label(self.action.clone())
                .on_click(move |_, window, cx| {
                    AppState::global(cx).update(cx, |s, cx| s.close_modal(cx));
                    on_confirm(window, cx);
                }),
            None,
            cx,
        )
    }
}

/// Asks before a destructive action and runs `on_confirm` only when the user agrees.
pub fn confirm(
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    action: impl Into<SharedString>,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    cx: &mut App,
) {
    let view = cx.new(|_| Confirm {
        title: title.into(),
        message: message.into(),
        action: action.into(),
        on_confirm: Rc::new(on_confirm),
    });
    open(view.into(), 420., cx);
}

/// A sign-in code in large type, with a button that copies it.
pub fn device_code<V: 'static>(
    id: &'static str,
    code: String,
    cx: &Context<V>,
) -> impl IntoElement {
    let c = cx.theme().colors;
    let copied = moonglass::copy::copied(id, cx);
    let text = code.clone();
    h_flex()
        .relative()
        .justify_center()
        .py(px(14.))
        .rounded(px(10.))
        .bg(c.bg)
        .border_1()
        .border_color(c.border)
        .font_family(cx.theme().mono.clone())
        .text_size(px(26.))
        .font_weight(FontWeight::BOLD)
        .child(code)
        .child(
            div().absolute().right(px(10.)).child(
                moonglass::copy_button(id, move |_| text.clone(), cx)
                    .ghost()
                    .size(ButtonSize::Sm)
                    .tooltip(if copied {
                        t!("accounts.ms_copied")
                    } else {
                        t!("accounts.ms_copy")
                    }),
            ),
        )
}

/// The shadow under popovers: a wide soft one on light themes; a short faint one on dark themes,
/// where a wide one reads as a dark, banded halo.
pub fn popup_shadow(cx: &gpui::App) -> Vec<gpui::BoxShadow> {
    use moonglass::theme::ActiveTheme as _;
    if cx.theme().dark {
        vec![gpui_base::box_shadow(
            0.,
            4.,
            14.,
            0.,
            gpui::hsla(0., 0., 0., 0.22),
        )]
    } else {
        vec![gpui_base::box_shadow(
            0.,
            20.,
            50.,
            0.,
            gpui::hsla(0., 0., 0., 0.5),
        )]
    }
}
