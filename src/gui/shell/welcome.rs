use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px, relative,
};
use gpui_base::input::{InputEvent, InputState};
use gpui_base::slider::{SliderEvent, SliderState};
use riven_format::{JavaChoice, MemoryMb, ThemeMode};
use riven_launch::accounts::DeviceCode;
use rust_i18n::t;

use crate::gui::accounts::microsoft::{self, Failure};
use crate::gui::accounts::offline;
use crate::gui::common::assets;
use crate::gui::common::state::AppState;
use crate::gui::instance::create::{self, Mode};
use crate::gui::settings::launch::{java_list, memory_cap, memory_card, rescan_button};
use crate::gui::settings::{card, card_bg, card_title, edge, link, prefs, reapply_theme, write};
use crate::gui::widgets::java_picker::{self, JavaPicker};
use crate::gui::widgets::memory_slider::{self, amount};
use crate::gui::widgets::{problem, tiles};
use moonglass::theme::{self, ActiveTheme as _};
use moonglass::{
    Button, ButtonSize, Dropdown, IconName, MenuItem, TextField, W_SEMIBOLD, h_flex, icon, motion,
    v_flex,
};

const WIDTH: f32 = 900.;
const HEIGHT: f32 = 660.;
const NAV_WIDTH: f32 = 236.;
/// The page's inner width: the dialog less the side bar and the page's padding.
const PAGE_WIDTH: f32 = WIDTH - NAV_WIDTH - 2. * 28.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Look,
    Java,
    Account,
    Ready,
}

const STEPS: [Step; 4] = [Step::Look, Step::Java, Step::Account, Step::Ready];

impl Step {
    fn index(self) -> usize {
        self as usize
    }

    fn label(self) -> String {
        match self {
            Step::Look => t!("welcome.step_look"),
            Step::Java => t!("welcome.step_java"),
            Step::Account => t!("welcome.step_account"),
            Step::Ready => t!("welcome.step_ready"),
        }
        .into()
    }

    fn subtitle(self) -> String {
        match self {
            Step::Look => t!("welcome.look_hint"),
            Step::Java => t!("welcome.java_hint"),
            Step::Account => t!("welcome.account_hint"),
            Step::Ready => t!("welcome.ready_hint"),
        }
        .into()
    }
}

/// Where a Microsoft sign-in started on the account step stands.
enum SignIn {
    Idle,
    Asking,
    Code(DeviceCode),
    Failed(Failure),
}

/// The offline nick form on the account step.
struct Nick {
    input: Entity<InputState>,
    /// Claiming the nick on BX ID before the account is added.
    busy: bool,
    error: Option<SharedString>,
    _sub: Subscription,
}

/// The first-run setup: language and look, Java and memory, an account, then where to start.
pub struct Welcome {
    step: Step,
    java: Entity<JavaPicker>,
    java_scroll: ScrollHandle,
    memory: Entity<SliderState>,
    /// The bar's value while it is dragged, saved on release.
    memory_max: u32,
    sign_in: SignIn,
    _sign_in: Option<Task<()>>,
    /// The offline form, open; its field is made on first render, which has a window.
    nick: Option<Option<Nick>>,
    _subs: Vec<Subscription>,
}

impl Welcome {
    fn new(cx: &mut Context<Self>) -> Self {
        let java = JavaPicker::new(
            "welcome-java",
            prefs(cx).launch.java.clone(),
            None,
            |choice, cx| write(cx, |s| s.launch.java = choice),
            cx,
        );
        java.update(cx, |j, _| j.set_compact());
        let memory_max = prefs(cx).launch.memory.max;
        let memory = cx.new(|_| {
            memory_slider::scale_state(memory_cap(memory_max)).default_value(memory_max as f32)
        });
        let subs = vec![
            cx.subscribe(&memory, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                let max = (v.end().round() as u32).max(memory_slider::FLOOR);
                this.memory_max = max;
                if let SliderEvent::Release(_) = event {
                    write(cx, |s| s.launch.memory = MemoryMb { max });
                }
                cx.notify();
            }),
            cx.observe(&AppState::global(cx), |_, _, cx| cx.notify()),
        ];
        Self {
            step: Step::Look,
            java,
            java_scroll: ScrollHandle::new(),
            memory,
            memory_max,
            sign_in: SignIn::Idle,
            _sign_in: None,
            nick: None,
            _subs: subs,
        }
    }

    fn go(&mut self, step: Step, cx: &mut Context<Self>) {
        self.step = step;
        cx.notify();
    }

    fn finish(cx: &mut App) {
        write(cx, |s| s.onboarded = true);
        AppState::global(cx).update(cx, |s, cx| s.close_modal(cx));
    }

    fn look_summary(cx: &App) -> String {
        let appearance = &prefs(cx).appearance;
        let (list, id) = if cx.theme().dark {
            (theme::DARK, &appearance.dark)
        } else {
            (theme::LIGHT, &appearance.light)
        };
        let name = list.iter().find(|s| s.id == id).unwrap_or(&list[0]).name;
        let mode = match appearance.mode {
            ThemeMode::System => t!("welcome.mode_system"),
            ThemeMode::Light => t!("welcome.mode_light"),
            ThemeMode::Dark => t!("welcome.mode_dark"),
        };
        format!("{name} · {mode}")
    }

    /// "Auto" or "Java 21", for the side bar and the summary.
    fn java_summary(cx: &App) -> String {
        match &prefs(cx).launch.java {
            JavaChoice::Auto => t!("welcome.java_auto").into(),
            JavaChoice::Path { path } => {
                let (installs, _) = java_picker::found(cx);
                match installs
                    .iter()
                    .find(|i| i.path.as_os_str() == path.as_str())
                {
                    Some(install) => format!("Java {}", install.major),
                    None => t!("java.custom").into(),
                }
            }
        }
    }

    fn summary(&self, step: Step, cx: &App) -> String {
        match step {
            Step::Look => Self::look_summary(cx),
            Step::Java => format!("{} · {}", Self::java_summary(cx), amount(self.memory_max)),
            Step::Account => {
                match super::launch_bar::selected_account(AppState::global(cx).read(cx)) {
                    Some(a) => a.name,
                    None => t!("welcome.no_account").into(),
                }
            }
            Step::Ready => String::new(),
        }
    }

    fn render_nav(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let at = self.step.index();
        let rows: Vec<AnyElement> = STEPS
            .into_iter()
            .map(|step| {
                let i = step.index();
                let (on, done) = (i == at, i < at);
                let dot = div()
                    .size(px(22.))
                    .flex_none()
                    .rounded(px(11.))
                    .border_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(mono.clone())
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .map(|d| {
                        if done {
                            d.bg(c.accent)
                                .border_color(c.accent)
                                .child(icon(IconName::Check, c.on_accent).size(px(12.)))
                        } else {
                            d.border_color(if on { c.accent } else { edge(cx) })
                                .text_color(if on { c.accent } else { c.muted })
                                .child((i + 1).to_string())
                        }
                    });
                let summary = self.summary(step, cx);
                super::app::nav_row(("welcome-step", i), on, window, cx)
                    .h(px(50.))
                    .px(px(8.))
                    .gap(px(11.))
                    .rounded(px(8.))
                    .child(dot)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_color(if on { c.text } else { c.text2 })
                                    .when(on, |d| d.font_weight(W_SEMIBOLD))
                                    .child(step.label()),
                            )
                            .when(!summary.is_empty(), |col| {
                                col.child(
                                    div()
                                        .mt(px(2.))
                                        .truncate()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(c.muted)
                                        .child(summary),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.go(step, cx)))
                    .into_any_element()
            })
            .collect();
        v_flex()
            .w(px(NAV_WIDTH))
            .flex_none()
            .h_full()
            .pt(px(20.))
            .px(px(14.))
            .pb(px(16.))
            .bg(c.panel)
            .border_r_1()
            .border_color(c.border)
            .child(
                h_flex()
                    .gap(px(10.))
                    .px(px(6.))
                    .pb(px(22.))
                    .child(gpui::img(assets::LOGO).size(px(34.)).flex_none())
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(14.))
                                    .child("Riven Launcher"),
                            )
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .child(t!("welcome.title").to_string()),
                            ),
                    ),
            )
            .child(motion::highlighted(
                "welcome-steps",
                v_flex().gap(px(2.)),
                rows,
                Some(at),
                |d| d.rounded(px(8.)).bg(c.accent.opacity(0.12)),
                window,
                cx,
            ))
            .child(div().flex_1())
            .child(
                div()
                    .px(px(8.))
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(t!("welcome.later").to_string()),
            )
            .into_any_element()
    }

    fn render_head(&self, cx: &App) -> AnyElement {
        let c = cx.theme().colors;
        let title = match self.step {
            Step::Ready => {
                match super::launch_bar::selected_account(AppState::global(cx).read(cx)) {
                    Some(a) => t!("welcome.hello", name = a.name).to_string(),
                    None => t!("welcome.ready").to_string(),
                }
            }
            Step::Look => t!("welcome.look").to_string(),
            step => step.label(),
        };
        v_flex()
            .flex_none()
            .px(px(28.))
            .pt(px(22.))
            .pb(px(14.))
            .child(
                div()
                    .font_family(cx.theme().mono.clone())
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .child(
                        t!(
                            "welcome.step_of",
                            n = self.step.index() + 1,
                            total = STEPS.len()
                        )
                        .to_string(),
                    ),
            )
            .child(
                div()
                    .mt(px(6.))
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(
                div()
                    .mt(px(5.))
                    .text_color(c.text2)
                    .line_height(relative(1.45))
                    .child(self.step.subtitle()),
            )
            .into_any_element()
    }

    fn render_look(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let s = prefs(cx).clone();
        let system = match sys_locale::get_locale().unwrap_or_default() {
            l if l.starts_with("ru") => "Русский",
            _ => "English",
        };
        let languages = vec![
            MenuItem::new(
                "system",
                t!("welcome.language_system", name = system).to_string(),
            ),
            MenuItem::new("en-US", "English"),
            MenuItem::new("ru-RU", "Русский"),
        ];
        let mode = s.appearance.mode;
        let modes = [
            (
                ThemeMode::System,
                IconName::Monitor,
                t!("welcome.theme_system"),
            ),
            (ThemeMode::Light, IconName::Sun, t!("settings.theme_light")),
            (ThemeMode::Dark, IconName::Moon, t!("settings.theme_dark")),
        ];
        let column = (PAGE_WIDTH - 16.) / 2.;
        let modes = h_flex()
            .w(px(column))
            .h(px(30.))
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(edge(cx))
            .bg(c.panel)
            .children(modes.into_iter().map(|(m, glyph, label)| {
                let on = m == mode;
                h_flex()
                    .id(("welcome-mode", m as usize))
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .px(px(4.))
                    .text_size(px(12.))
                    .h_full()
                    .justify_center()
                    .gap(px(5.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(c.sel).text_color(c.text)
                        } else {
                            d.text_color(c.muted).hover(|d| d.text_color(c.text))
                        }
                    })
                    .on_click(move |_, _, cx| {
                        write(cx, |s| s.appearance.mode = m);
                        reapply_theme(cx);
                    })
                    .child(icon(glyph, if on { c.text } else { c.muted }).size(px(13.)))
                    .child(label.to_string())
            }));
        let hint = |dark: bool| {
            (mode == ThemeMode::System).then(|| {
                if dark {
                    t!("welcome.dark_hint").to_string()
                } else {
                    t!("welcome.light_hint").to_string()
                }
            })
        };
        v_flex()
            .gap(px(20.))
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.))
                    .child(field(
                        t!("settings.language"),
                        Dropdown::new(
                            "welcome-language",
                            languages,
                            Some(s.language.clone().unwrap_or("system".into()).into()),
                            |v, _, cx| {
                                let lang = (v.as_ref() != "system").then(|| v.to_string());
                                crate::gui::set_language(lang.as_deref(), cx);
                                write(cx, |s| s.language = lang);
                                cx.refresh_windows();
                            },
                        )
                        .width(px(column)),
                        cx,
                    ))
                    .child(field(t!("settings.theme_mode"), modes, cx)),
            )
            .when(mode != ThemeMode::Light, |col| {
                col.child(themes(
                    t!("settings.dark_theme").into(),
                    hint(true),
                    true,
                    &s.appearance.dark,
                    cx,
                ))
            })
            .when(mode != ThemeMode::Dark, |col| {
                col.child(themes(
                    t!("settings.light_theme").into(),
                    hint(false),
                    false,
                    &s.appearance.light,
                    cx,
                ))
            })
            .into_any_element()
    }

    fn render_java(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .gap(px(18.))
            .child(self.java_card(cx))
            .child(self.memory_card(window, cx))
            .into_any_element()
    }

    /// The same Java list as Settings → Game: "Automatic" first, then every Java found, then a path.
    fn java_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let (installs, scanning) = java_picker::found(cx);
        let head = h_flex()
            .gap(px(12.))
            .px(px(20.))
            .pt(px(16.))
            .pb(px(12.))
            .child(card_title("Java").flex_1())
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .child(t!("java.found", n = installs.len()).to_string()),
            )
            .child(rescan_button("welcome-rescan-java", scanning));
        card(12., vec![], cx)
            .overflow_hidden()
            .child(head)
            .child(java_list(
                "welcome-java",
                &self.java,
                &self.java_scroll,
                &[],
                None,
                cx,
            ))
            .child(
                div()
                    .px(px(20.))
                    .pt(px(12.))
                    .pb(px(16.))
                    .child(self.java.clone()),
            )
            .into_any_element()
    }

    fn memory_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        memory_card("welcome-memory", &self.memory, self.memory_max, window, cx)
    }

    fn start_microsoft(&mut self, cx: &mut Context<Self>) {
        if matches!(self.sign_in, SignIn::Asking | SignIn::Code(_)) {
            return;
        }
        self.nick = None;
        self.sign_in = SignIn::Asking;
        self._sign_in = Some(microsoft::sign_in(
            "welcome-ms-copy",
            cx,
            |this, code, cx| {
                this.sign_in = SignIn::Code(code);
                cx.notify();
            },
            |this, result, cx| {
                this.sign_in = match result {
                    Ok(()) => SignIn::Idle,
                    Err(failure) => SignIn::Failed(failure),
                };
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn cancel_microsoft(&mut self, cx: &mut Context<Self>) {
        self._sign_in = None;
        self.sign_in = SignIn::Idle;
        cx.notify();
    }

    fn toggle_offline(&mut self, cx: &mut Context<Self>) {
        self.nick = if self.nick.is_some() {
            None
        } else {
            Some(None)
        };
        self.cancel_microsoft(cx);
    }

    fn nick_input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<&mut Nick> {
        let slot = self.nick.as_mut()?;
        if slot.is_none() {
            let input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(t!("welcome.nick_placeholder").to_string())
            });
            input.update(cx, |s, cx| s.focus(window, cx));
            let sub = cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.add_offline(cx),
                InputEvent::Change => {
                    if let Some(Some(nick)) = &mut this.nick {
                        nick.error = None;
                    }
                    cx.notify();
                }
                _ => {}
            });
            *slot = Some(Nick {
                input,
                busy: false,
                error: None,
                _sub: sub,
            });
        }
        slot.as_mut()
    }

    /// The nick typed so far, and whether it can be added: valid and not taken by an account here.
    fn nick_check(name: &str, cx: &App) -> Result<riven_format::Account, String> {
        if name.is_empty() {
            return Err(t!("welcome.nick_rules").into());
        }
        let Ok(account) = riven_launch::accounts::offline(name) else {
            return Err(t!("accounts.bad_name").into());
        };
        let taken = AppState::global(cx)
            .read(cx)
            .accounts
            .accounts
            .iter()
            .any(|a| a.name.eq_ignore_ascii_case(name));
        if taken {
            return Err(t!("welcome.nick_exists").into());
        }
        Ok(account)
    }

    fn add_offline(&mut self, cx: &mut Context<Self>) {
        let Some(Some(nick)) = &mut self.nick else {
            return;
        };
        let name = nick.input.read(cx).value().trim().to_string();
        if nick.busy {
            return;
        }
        let Ok(account) = Self::nick_check(&name, cx) else {
            return;
        };
        nick.busy = true;
        cx.notify();
        let this = cx.entity().downgrade();
        offline::add(account, cx, move |error, cx| {
            let _ = this.update(cx, |this, cx| {
                match error {
                    Some(error) => {
                        if let Some(Some(nick)) = &mut this.nick {
                            nick.busy = false;
                            nick.error = Some(error);
                        }
                    }
                    None => this.nick = None,
                }
                cx.notify();
            });
        });
    }

    fn render_account(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let microsoft = self.render_sign_in(cx);
        let offline = self.render_nick(window, cx);
        let st = AppState::global(cx).read(cx);
        let accounts = st.accounts.accounts.clone();
        let active = super::launch_bar::selected_account(st).map(|a| a.id);
        let rows = accounts.iter().enumerate().map(|(i, a)| {
            let on = active.as_deref() == Some(a.id.as_str());
            let (pick, remove) = (a.id.clone(), a.id.clone());
            let kind = match a.kind {
                riven_format::AccountKind::Microsoft => t!("welcome.kind_microsoft"),
                riven_format::AccountKind::Offline => t!("accounts.offline"),
            };
            h_flex()
                .gap(px(12.))
                .pl(px(12.))
                .pr(px(8.))
                .py(px(8.))
                .rounded(px(10.))
                .border_1()
                .map(|d| {
                    if on {
                        d.border_color(c.accent.opacity(0.5))
                            .bg(c.accent.opacity(0.07))
                    } else {
                        d.border_color(edge(cx))
                    }
                })
                .child(
                    h_flex()
                        .id(("welcome-account", i))
                        .flex_1()
                        .min_w_0()
                        .gap(px(12.))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let id = pick.clone();
                            write(cx, |s| s.selected_account = Some(id));
                        })
                        .child(
                            tiles::account_tile(
                                &a.name,
                                tiles::account_head(a, cx).as_deref(),
                                36.,
                                8.,
                                cx,
                            )
                            .text_color(c.accent),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(W_SEMIBOLD)
                                        .child(a.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(c.muted)
                                        .child(kind.to_string()),
                                ),
                        )
                        .when(on, |row| {
                            row.child(
                                h_flex()
                                    .gap(px(5.))
                                    .text_size(px(12.))
                                    .text_color(c.ok)
                                    .child(icon(IconName::Check, c.ok).size(px(13.)))
                                    .child(t!("welcome.main_account").to_string()),
                            )
                        }),
                )
                .child(
                    Button::new(("welcome-account-remove", i))
                        .ghost()
                        .size(ButtonSize::Xs)
                        .icon(IconName::Close)
                        .tooltip(t!("accounts.remove"))
                        .on_click(move |_, _, cx| {
                            let id = remove.clone();
                            AppState::global(cx).update(cx, |s, cx| s.remove_account(&id, cx));
                        }),
                )
        });
        let offline_open = self.nick.is_some();
        let cards = div()
            .grid()
            .grid_cols(2)
            .gap(px(10.))
            .child(
                choice_card(
                    "welcome-microsoft",
                    IconName::LogIn,
                    c.accent,
                    t!("accounts.add_microsoft"),
                    t!("welcome.microsoft_hint"),
                    matches!(self.sign_in, SignIn::Asking | SignIn::Code(_)),
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.start_microsoft(cx))),
            )
            .child(
                choice_card(
                    "welcome-offline",
                    IconName::User,
                    c.text2,
                    t!("welcome.offline"),
                    t!("welcome.offline_hint"),
                    offline_open,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_offline(cx))),
            );
        v_flex()
            .gap(px(16.))
            .when(!accounts.is_empty(), |col| {
                col.child(v_flex().gap(px(6.)).children(rows))
            })
            .child(cards)
            .children(microsoft)
            .children(offline)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .line_height(relative(1.5))
                    .child(t!("welcome.accounts_later").to_string()),
            )
            .into_any_element()
    }

    fn render_sign_in(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = cx.theme().colors;
        let cancel = || {
            Button::new("welcome-ms-cancel")
                .outline()
                .size(ButtonSize::Md)
                .bg(c.panel)
                .border_color(edge(cx))
                .label(t!("common.cancel"))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_microsoft(cx)))
        };
        let panel = || {
            h_flex()
                .gap(px(14.))
                .p(px(14.))
                .rounded(px(12.))
                .border_1()
                .border_color(c.accent.opacity(0.4))
                .bg(c.accent.opacity(0.1))
        };
        let waiting = |text: String| {
            h_flex()
                .flex_1()
                .gap(px(10.))
                .text_color(c.text2)
                .child(motion::spinner(icon(IconName::Loader, c.muted), cx))
                .child(text)
        };
        Some(match &self.sign_in {
            SignIn::Idle => return None,
            SignIn::Asking => panel()
                .child(waiting(t!("accounts.ms_requesting").into()))
                .child(cancel())
                .into_any_element(),
            SignIn::Code(code) => {
                let site = code
                    .url
                    .trim_start_matches("https://")
                    .split('?')
                    .next()
                    .unwrap_or_default()
                    .to_string();
                let text = code.code.clone();
                panel()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                div()
                                    .font_weight(W_SEMIBOLD)
                                    .child(t!("welcome.ms_confirm").to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(c.text2)
                                    .line_height(relative(1.45))
                                    .child(t!("welcome.ms_confirm_hint", site = site).to_string()),
                            ),
                    )
                    .child(
                        moonglass::copy_button("welcome-ms-copy", move |_| text.clone(), cx)
                            .outline()
                            .size(ButtonSize::Md)
                            .bg(c.panel)
                            .border_color(edge(cx))
                            .text_color(c.text)
                            .font_family(cx.theme().mono.clone())
                            .text_size(px(17.))
                            .label(code.code.clone())
                            .tooltip(t!("accounts.ms_copy")),
                    )
                    .child(cancel())
                    .into_any_element()
            }
            SignIn::Failed(failure) => v_flex()
                .gap(px(10.))
                .child(problem::card(failure, cx))
                .child(
                    h_flex().justify_end().child(
                        Button::new("welcome-ms-retry")
                            .outline()
                            .label(t!("accounts.ms_retry"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sign_in = SignIn::Idle;
                                this.start_microsoft(cx);
                            })),
                    ),
                )
                .into_any_element(),
        })
    }

    fn render_nick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = cx.theme().colors;
        let nick = self.nick_input(window, cx)?;
        let (input, busy, error) = (nick.input.clone(), nick.busy, nick.error.clone());
        let name = input.read(cx).value().trim().to_string();
        let check = Self::nick_check(&name, cx);
        let (message, color) = match (&error, &check) {
            (Some(error), _) => (error.to_string(), c.warn),
            (None, Ok(_)) => (t!("welcome.nick_ok").to_string(), c.ok),
            (None, Err(message)) if name.is_empty() => (message.clone(), c.muted),
            (None, Err(message)) => (message.clone(), c.warn),
        };
        Some(
            v_flex()
                .gap(px(8.))
                .p(px(14.))
                .rounded(px(12.))
                .border_1()
                .border_color(edge(cx))
                .bg(card_bg(cx))
                .child(field(
                    t!("welcome.nick"),
                    h_flex()
                        .gap(px(8.))
                        .child(TextField::new(&input).flex_1())
                        .child(
                            Button::new("welcome-nick-add")
                                .primary()
                                .size(ButtonSize::Md)
                                .label(t!("accounts.add"))
                                .disabled(check.is_err())
                                .loading(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.add_offline(cx))),
                        ),
                    cx,
                ))
                .child(div().text_size(px(12.)).text_color(color).child(message))
                .into_any_element(),
        )
    }

    fn render_ready(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let account = super::launch_bar::selected_account(AppState::global(cx).read(cx));
        let account = match account {
            Some(a) if a.kind == riven_format::AccountKind::Microsoft => {
                t!("welcome.account_microsoft", name = a.name).to_string()
            }
            Some(a) => t!("welcome.account_offline", name = a.name).to_string(),
            None => t!("welcome.no_account").to_string(),
        };
        let summary = [
            (
                t!("welcome.summary_look"),
                Self::look_summary(cx),
                Step::Look,
            ),
            (
                t!("welcome.step_java"),
                self.summary(Step::Java, cx),
                Step::Java,
            ),
            (t!("welcome.step_account"), account, Step::Account),
        ];
        let summary = div()
            .grid()
            .grid_cols(3)
            .gap(px(8.))
            .px(px(14.))
            .py(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(edge(cx))
            .bg(card_bg(cx))
            .children(summary.into_iter().map(|(key, value, step)| {
                let view = cx.entity().downgrade();
                v_flex()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c.muted)
                            .child(key.to_string()),
                    )
                    .child(div().truncate().child(value))
                    .child(div().text_size(px(12.)).child(link(
                        ("welcome-change", step.index()),
                        t!("welcome.change"),
                        move |_, cx| {
                            let _ = view.update(cx, |this, cx| this.go(step, cx));
                        },
                        cx,
                    )))
            }));
        let starts = [
            (
                Mode::Catalog,
                IconName::Compass,
                t!("welcome.start_modrinth"),
                t!("welcome.start_modrinth_hint"),
            ),
            (
                Mode::Scratch,
                IconName::Plus,
                t!("welcome.start_custom"),
                t!("welcome.start_custom_hint"),
            ),
            (
                Mode::Import,
                IconName::Upload,
                t!("welcome.start_import"),
                t!("welcome.start_import_hint"),
            ),
        ];
        let cards = starts
            .into_iter()
            .enumerate()
            .map(|(i, (mode, glyph, title, hint))| {
                v_flex()
                    .id(("welcome-start", i))
                    .min_w_0()
                    .min_h(px(140.))
                    .gap(px(8.))
                    .px(px(14.))
                    .py(px(16.))
                    .rounded(px(12.))
                    .border_1()
                    .cursor_pointer()
                    .border_color(edge(cx))
                    .bg(card_bg(cx))
                    .hover(|d| d.border_color(c.accent).bg(c.accent.opacity(0.08)))
                    .on_click(move |_, window, cx| {
                        write(cx, |s| s.onboarded = true);
                        create::open_mode(mode, window, cx);
                    })
                    .child(
                        div()
                            .size(px(34.))
                            .rounded(px(9.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(c.accent.opacity(0.18))
                            .child(icon(glyph, c.accent).size(px(17.))),
                    )
                    .child(div().font_weight(W_SEMIBOLD).child(title.to_string()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.text2)
                            .line_height(relative(1.45))
                            .child(hint.to_string()),
                    )
            });
        v_flex()
            .gap(px(20.))
            .child(summary)
            .child(
                v_flex()
                    .gap(px(10.))
                    .child(heading(t!("welcome.where_to_start")))
                    .child(div().grid().grid_cols(3).gap(px(10.)).children(cards)),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .line_height(relative(1.45))
                    .child(t!("welcome.developer_tip").to_string()),
            )
            .into_any_element()
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let last = self.step == Step::Ready;
        let next = if last {
            Button::new("welcome-close")
                .label(t!("common.close"))
                .on_click(|_, _, cx| Self::finish(cx))
        } else {
            Button::new("welcome-next")
                .label(t!("welcome.next"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let next = STEPS[(this.step.index() + 1).min(STEPS.len() - 1)];
                    this.go(next, cx);
                }))
        };
        h_flex()
            .flex_none()
            .gap(px(10.))
            .min_h(px(62.))
            .pl(px(28.))
            .pr(px(20.))
            .py(px(12.))
            .border_t_1()
            .border_color(c.border)
            .when(!last, |row| {
                row.child(
                    Button::new("welcome-skip")
                        .ghost()
                        .size(ButtonSize::Md)
                        .label(t!("welcome.skip"))
                        .on_click(cx.listener(|this, _, _, cx| this.go(Step::Ready, cx))),
                )
            })
            .child(div().flex_1())
            .when(self.step != Step::Look, |row| {
                row.child(
                    Button::new("welcome-back")
                        .outline()
                        .size(ButtonSize::Md)
                        .label(t!("welcome.back"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let back = STEPS[this.step.index().saturating_sub(1)];
                            this.go(back, cx);
                        })),
                )
            })
            .child(next.primary().size(ButtonSize::Md).when(!last, |b| {
                b.child(icon(IconName::ArrowRight, c.on_accent).size(px(14.)))
            }))
            .into_any_element()
    }
}

/// A small label over its control.
fn field(label: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .gap(px(7.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(cx.theme().colors.muted)
                .child(label.into()),
        )
        .child(control)
}

fn heading(text: impl Into<SharedString>) -> Div {
    div().font_weight(W_SEMIBOLD).child(text.into())
}

/// A card that starts one way of adding an account: its icon, name and what it gives.
fn choice_card(
    id: &'static str,
    glyph: IconName,
    tint: gpui::Hsla,
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    open: bool,
    cx: &App,
) -> gpui::Stateful<Div> {
    let c = cx.theme().colors;
    v_flex()
        .id(id)
        .min_w_0()
        .gap(px(6.))
        .p(px(14.))
        .rounded(px(12.))
        .border_1()
        .bg(card_bg(cx))
        .cursor_pointer()
        .map(|d| {
            if open {
                d.border_color(c.accent.opacity(0.55))
            } else {
                d.border_color(edge(cx)).hover(|d| d.border_color(c.muted))
            }
        })
        .child(
            h_flex()
                .gap(px(8.))
                .font_weight(W_SEMIBOLD)
                .child(icon(glyph, tint).size(px(16.)))
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(c.text2)
                .line_height(relative(1.45))
                .child(hint.into()),
        )
}

/// The dark or light themes as cards, four to a row, each a small picture of the launcher.
fn themes(
    title: SharedString,
    hint: Option<String>,
    dark: bool,
    current: &str,
    cx: &App,
) -> AnyElement {
    let c = cx.theme().colors;
    let list = if dark { theme::DARK } else { theme::LIGHT };
    let cards = list.iter().map(|spec| {
        let p = spec.palette();
        let on = spec.id == current;
        let id = spec.id;
        let bar = |w: f32, h: f32, color| div().w(relative(w)).h(px(h)).rounded(px(2.)).bg(color);
        v_flex()
            .id(SharedString::from(format!("welcome-theme-{id}")))
            .min_w_0()
            .gap(px(8.))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                write(cx, |s| {
                    if dark {
                        s.appearance.dark = id.into();
                    } else {
                        s.appearance.light = id.into();
                    }
                });
                reapply_theme(cx);
            })
            .child(
                div()
                    .p(px(2.))
                    .rounded(px(12.))
                    .when(on, |d| d.bg(c.accent))
                    .child(
                        h_flex()
                            .h(px(86.))
                            .rounded(px(10.))
                            .overflow_hidden()
                            .bg(p.bg)
                            .when(!on, |d| d.border_1().border_color(edge(cx)))
                            .child(
                                v_flex()
                                    .w(relative(0.34))
                                    .h_full()
                                    // gpui clips children to the box, not to its rounding.
                                    .rounded_l(px(if on { 10. } else { 9. }))
                                    .gap(px(5.))
                                    .px(px(7.))
                                    .py(px(10.))
                                    .bg(p.panel)
                                    .border_r_1()
                                    .border_color(p.border)
                                    .child(bar(0.8, 4., p.row))
                                    .child(bar(0.6, 4., p.row))
                                    .child(bar(0.7, 4., p.row)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .h_full()
                                    .gap(px(5.))
                                    .p(px(10.))
                                    .child(bar(0.75, 5., p.text))
                                    .child(bar(0.5, 4., p.muted))
                                    .child(div().flex_1())
                                    .child(h_flex().justify_end().child(
                                        div().w(px(30.)).h(px(12.)).rounded(px(4.)).bg(p.accent),
                                    )),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(6.))
                    .text_color(if on { c.text } else { c.text2 })
                    .when(on, |r| r.font_weight(W_SEMIBOLD))
                    .child(spec.name)
                    .when(on, |r| {
                        r.child(icon(IconName::Check, c.accent).size(px(13.)))
                    }),
            )
    });
    v_flex()
        .gap(px(10.))
        .child(
            h_flex()
                .items_baseline()
                .gap(px(8.))
                .child(heading(title))
                .when_some(hint, |row, hint| {
                    row.child(div().text_size(px(12.)).text_color(c.muted).child(hint))
                }),
        )
        .child(div().grid().grid_cols(4).gap(px(12.)).children(cards))
        .into_any_element()
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = (f32::from(window.viewport_size().height) - 80.).clamp(360., HEIGHT);
        let body = match self.step {
            Step::Look => self.render_look(cx),
            Step::Java => self.render_java(window, cx),
            Step::Account => self.render_account(window, cx),
            Step::Ready => self.render_ready(cx),
        };
        h_flex()
            .h(px(height))
            .items_start()
            .rounded(px(12.))
            .overflow_hidden()
            .child(self.render_nav(window, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.render_head(cx))
                    .child(
                        div()
                            .id("welcome-page")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(motion::enter(
                                ("welcome-page-in", self.step.index()),
                                v_flex().px(px(28.)).pt(px(6.)).pb(px(24.)).child(body),
                                6.,
                                window,
                                cx,
                            )),
                    )
                    .child(self.render_footer(cx)),
            )
    }
}

/// Shows the setup on a launcher that has not finished it yet.
pub fn open_if_new(cx: &mut App) {
    if prefs(cx).onboarded {
        return;
    }
    let view = cx.new(Welcome::new);
    crate::gui::widgets::dialog::open(view.into(), WIDTH, cx);
}
