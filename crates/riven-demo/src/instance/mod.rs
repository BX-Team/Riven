pub mod add_mods;
pub mod quick_play;
pub mod worlds;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    img, px, relative,
};
use moonglass::theme::ActiveTheme as _;
use moonglass::toast::ToastKind;
use moonglass::{
    ActionMenu, Button, IconName, MenuEntry, Modal, Switch, Tabs, TextField, h_flex, icon, motion,
    placeholder, v_flex,
};

use crate::data::{Hit, INSTANCES, Instance, Item, MOD_HITS, PACK_HITS, SHADER_HITS, project_page};
use crate::instance::add_mods::AddDialog;
use crate::shell::app::Demo;
use crate::shell::app::MENU_WIDTH;
use crate::shell::app::get_riven;
use crate::shell::app::initials;
use crate::shell::app::unavailable;

const VERSION_WIDTH: f32 = 160.;
const MODIFIED_WIDTH: f32 = 130.;
const ACTIONS_WIDTH: f32 = 96.;
const ROW_HEIGHT: f32 = 38.;
const TABS: [&str; 7] = [
    "Mods",
    "Resource packs",
    "Shaders",
    "Configs",
    "Logs",
    "Worlds",
    "Screenshots",
];
pub(crate) const MODS_TAB: usize = 0;
const LOGS_TAB: usize = 4;
pub(crate) const WORLDS_TAB: usize = 5;
/// The content tabs: each lists files of one kind.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mods,
    ResourcePacks,
    Shaders,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Mods, Kind::ResourcePacks, Kind::Shaders];

    fn of_tab(tab: usize) -> Option<Kind> {
        Kind::ALL.get(tab).copied()
    }

    fn index(self) -> usize {
        self as usize
    }

    pub fn noun(self) -> &'static str {
        match self {
            Kind::Mods => "mods",
            Kind::ResourcePacks => "resource packs",
            Kind::Shaders => "shaders",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Kind::Mods => "mods",
            Kind::ResourcePacks => "resourcepacks",
            Kind::Shaders => "shaderpacks",
        }
    }

    pub fn hits(self) -> &'static [Hit] {
        match self {
            Kind::Mods => MOD_HITS,
            Kind::ResourcePacks => PACK_HITS,
            Kind::Shaders => SHADER_HITS,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Row {
    pub(crate) item: Item,
    pub(crate) on: bool,
}

impl Demo {
    pub(crate) fn rows(&self, ix: usize, kind: Kind) -> &[Row] {
        &self.content[ix][kind.index()]
    }

    /// Whether an instance already has a file by this name.
    pub fn has(&self, ix: usize, kind: Kind, name: &str) -> bool {
        self.rows(ix, kind).iter().any(|r| r.item.name == name)
    }

    pub fn add(&mut self, ix: usize, kind: Kind, hit: &Hit, cx: &mut Context<Self>) {
        if self.has(ix, kind, hit.name) {
            return;
        }
        let rows = &mut self.content[ix][kind.index()];
        rows.push(Row {
            item: Item::added(hit),
            on: true,
        });
        rows.sort_by_key(|r| r.item.name.to_lowercase());
        cx.notify();
    }

    fn remove(&mut self, ix: usize, kind: Kind, name: &'static str, cx: &mut Context<Self>) {
        self.content[ix][kind.index()].retain(|r| r.item.name != name);
        moonglass::toast::show(ToastKind::Success, format!("{name} deleted"), cx);
        cx.notify();
    }

    fn set_on(&mut self, ix: usize, kind: Kind, name: &str, on: bool, cx: &mut Context<Self>) {
        if let Some(row) = self.content[ix][kind.index()]
            .iter_mut()
            .find(|r| r.item.name == name)
        {
            row.on = on;
        }
        cx.notify();
    }

    fn open_add(&mut self, ix: usize, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let demo = cx.entity().downgrade();
        let view = cx.new(|cx| AddDialog::new(demo, ix, kind, window, cx));
        self.modal_serial += 1;
        self.modal = Some(Modal {
            view: view.into(),
            width: px(820.),
            focus: cx.focus_handle(),
            serial: self.modal_serial,
            closing: false,
        });
        cx.notify();
    }

    pub(crate) fn render_instance(
        &self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let instance = &INSTANCES[ix];
        let view = cx.entity().downgrade();
        let header = h_flex()
            .flex_none()
            .gap(px(12.))
            .px(px(18.))
            .py(px(14.))
            .flex_wrap()
            .border_b_1()
            .border_color(c.border)
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(160.))
                    .gap(px(6.))
                    .items_baseline()
                    .text_size(px(17.))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(instance.name),
                    )
                    .children(
                        instance
                            .pack
                            .map(|v| div().flex_none().text_color(c.muted).child(v)),
                    ),
            )
            .child(
                h_flex()
                    .ml_auto()
                    .gap(px(12.))
                    .child(Tabs::new(
                        "instance-tabs",
                        TABS.iter().map(|t| SharedString::from(*t)).collect(),
                        self.tab,
                        move |tab, window, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.tab = tab;
                                this.search
                                    .update(cx, |input, cx| input.set_value("", window, cx));
                                cx.notify();
                            });
                        },
                    ))
                    .child(
                        Button::new("instance-settings")
                            .ghost()
                            .icon(IconName::Settings)
                            .tooltip("Instance settings")
                            .on_click(|_, _, cx| unavailable("Instance settings", cx)),
                    ),
            );
        let content = match (self.tab, Kind::of_tab(self.tab)) {
            (_, Some(kind)) => self
                .render_content(instance, ix, kind, window, cx)
                .into_any_element(),
            (LOGS_TAB, _) => self.render_log(ix, cx).into_any_element(),
            (WORLDS_TAB, _) => self.render_worlds(ix, window, cx).into_any_element(),
            (tab, _) => placeholder(
                IconName::Package,
                TABS[tab].into(),
                "This part of the launcher works on your own files, so it is only in the app."
                    .into(),
                cx,
            )
            .child(get_riven().mt(px(8.)))
            .into_any_element(),
        };
        v_flex().size_full().child(header).child(motion::enter(
            ("instance-tab", self.tab),
            v_flex().flex_1().min_h_0().child(content),
            8.,
            window,
            cx,
        ))
    }

    fn render_content(
        &self,
        instance: &Instance,
        ix: usize,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let theme = cx.theme();
        let filter = self.filter.clone();
        let all = self.rows(ix, kind);
        let shown: Vec<usize> = all
            .iter()
            .enumerate()
            .filter(|(_, r)| filter.is_empty() || r.item.name.to_lowercase().contains(&filter))
            .map(|(i, _)| i)
            .collect();
        let locked = kind == Kind::Mods && instance.pack.is_some();
        let can_add = kind != Kind::Mods || instance.loader.is_some();
        let toolbar = h_flex()
            .flex_none()
            .gap(px(10.))
            .px(px(18.))
            .py(px(10.))
            .border_b_1()
            .border_color(c.row)
            .child(
                TextField::new(&self.search)
                    .leading(IconName::Search)
                    .clearable()
                    .w(px(280.)),
            )
            .child(div().flex_1())
            .when(locked, |row| {
                row.child(
                    h_flex()
                        .gap(px(6.))
                        .text_color(c.muted)
                        .child(icon(IconName::Lock, c.muted).size(px(14.)))
                        .child("Mods come from the pack"),
                )
            })
            .child(
                Button::new("add-content")
                    .primary()
                    .icon(IconName::Plus)
                    .label(format!("Add {}", kind.noun()))
                    .disabled(!can_add)
                    .when(!can_add, |b| {
                        b.tooltip("Vanilla instances cannot have mods; pick a loader in Settings")
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_add(ix, kind, window, cx)),
                    ),
            );
        let head = h_flex()
            .flex_none()
            .px(px(18.))
            .py(px(9.))
            .font_family(theme.mono.clone())
            .text_size(px(11.))
            .text_color(c.muted)
            .font_weight(FontWeight::MEDIUM)
            .child(div().flex_1().child("NAME"))
            .child(div().w(px(VERSION_WIDTH)).text_right().child("VERSION"))
            .child(div().w(px(MODIFIED_WIDTH)).text_right().child("MODIFIED"))
            .child(div().w(px(ACTIONS_WIDTH)));
        let rows: Vec<AnyElement> = shown
            .iter()
            .map(|&m| self.render_row(ix, kind, m, window, cx))
            .collect();
        let empty = rows.is_empty();
        let nothing = all.is_empty();
        let hint = match kind {
            Kind::Mods if !can_add => "Vanilla runs without mods. Pick a loader to add some.",
            Kind::Mods => "No mods. Add some, or install a pack.",
            Kind::ResourcePacks => "No resource packs yet.",
            Kind::Shaders if instance.loader.is_none() => {
                "No shaders yet. They need Iris, which runs on a loader."
            }
            Kind::Shaders => "No shaders yet.",
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .child(toolbar)
            .child(head)
            .child(
                div()
                    .id(("content", kind.index()))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .when(empty, |area| {
                        area.child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(c.muted)
                                .child(if nothing {
                                    hint
                                } else {
                                    "Nothing matches the search."
                                }),
                        )
                    }),
            )
    }

    /// A row's menu: its page and file, plus switch and removal for the player's own files.
    fn row_menu(&self, ix: usize, kind: Kind, row: &Row, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let item = &row.item;
        let mut entries = Vec::new();
        if let Some(page) = item.icon.and_then(project_page) {
            entries.push(
                MenuEntry::action("Open on Modrinth", move |_, cx| cx.open_url(&page))
                    .icon(IconName::ExternalLink),
            );
        }
        let (name, folder) = (item.name, kind.folder());
        entries.push(
            MenuEntry::action("Show the file", move |_, cx| {
                moonglass::toast::show(
                    ToastKind::Info,
                    format!("The app opens {folder}/ in your file manager with {name} selected."),
                    cx,
                )
            })
            .icon(IconName::Folder),
        );
        if item.from_pack {
            return entries;
        }
        let view = cx.entity().downgrade();
        let removing = view.clone();
        let on = !row.on;
        entries.push(
            MenuEntry::action(if on { "Enable" } else { "Disable" }, move |_, cx| {
                let _ = view.update(cx, |this, cx| this.set_on(ix, kind, name, on, cx));
            })
            .icon(IconName::Power),
        );
        entries.push(MenuEntry::Separator);
        entries.push(
            MenuEntry::action("Delete", move |_, cx| {
                let _ = removing.update(cx, |this, cx| this.remove(ix, kind, name, cx));
            })
            .icon(IconName::Trash)
            .danger(),
        );
        entries
    }

    fn render_row(
        &self,
        ix: usize,
        kind: Kind,
        m: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let row = &self.rows(ix, kind)[m];
        let item = &row.item;
        let on = row.on;
        let key = format!("item:{ix}:{}:{}", kind.index(), item.name);
        let hover = motion::hover(SharedString::from(format!("{key}:hover")), window, cx);
        let bg = motion::animate(
            SharedString::from(format!("{key}:bg")),
            if hover.on { c.row } else { c.row.opacity(0.) },
            window,
            cx,
        );
        let lead = if item.from_pack {
            div()
                .id(("pack-lock", m))
                .px(px(7.))
                .child(icon(IconName::Lock, c.muted).size(px(14.)))
                .tooltip(moonglass::tooltip("Installed by the pack".into()))
                .into_any_element()
        } else {
            let view = cx.entity().downgrade();
            let name = item.name;
            Switch::new(("item-switch", m), on)
                .accessible(item.name)
                .on_change(move |on, _, cx| {
                    let _ = view.update(cx, |this, cx| this.set_on(ix, kind, name, on, cx));
                })
                .into_any_element()
        };
        let menu = ActionMenu::new(
            ("item-menu", m),
            Button::new(("item-more", m))
                .ghost()
                .icon(IconName::More)
                .tooltip("Actions"),
            self.row_menu(ix, kind, row, cx),
        )
        .width(px(MENU_WIDTH));
        let own_badge = kind == Kind::Mods && INSTANCES[ix].pack.is_some() && !item.from_pack;
        hover
            .track(h_flex().id(("item", m)))
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(18.))
            .border_t_1()
            .border_color(c.row)
            .bg(bg)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(24.))
                            .flex_none()
                            .rounded(px(5.))
                            .bg(c.sel)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c.accent)
                            .map(|tile| match item.icon {
                                Some(url) => tile.child(img(url).size(px(24.)).rounded(px(5.))),
                                None => tile.child(initials(item.name)),
                            }),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .when(!on, |d| d.line_through().text_color(c.muted))
                            .child(item.name),
                    )
                    .when(own_badge, |h| {
                        h.child(
                            div()
                                .flex_none()
                                .px(px(6.))
                                .rounded(px(4.))
                                .bg(c.sel)
                                .text_size(px(11.))
                                .text_color(c.text2)
                                .child("own"),
                        )
                    }),
            )
            .child(
                div()
                    .w(px(VERSION_WIDTH))
                    .pl(px(12.))
                    .text_right()
                    .truncate()
                    .text_color(c.text2)
                    .child(item.version),
            )
            .child(
                div()
                    .w(px(MODIFIED_WIDTH))
                    .text_right()
                    .text_color(c.muted)
                    .child(item.modified),
            )
            .child(
                h_flex()
                    .w(px(ACTIONS_WIDTH))
                    .justify_end()
                    .gap(px(6.))
                    .child(lead)
                    .child(menu),
            )
            .into_any_element()
    }

    fn render_log(&self, ix: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let mono = cx.theme().mono.clone();
        let lines = match &self.log {
            Some((at, lines)) if *at == ix && !lines.is_empty() => lines.clone(),
            _ => Vec::new(),
        };
        if lines.is_empty() {
            return placeholder(
                IconName::Terminal,
                "No log yet".into(),
                "Press Play: the game's output appears here as it runs.".into(),
                cx,
            )
            .into_any_element();
        }
        div()
            .id("log")
            .size_full()
            .overflow_y_scroll()
            .px(px(18.))
            .py(px(12.))
            .font_family(mono)
            .text_size(px(12.))
            .line_height(relative(1.6))
            .text_color(c.text2)
            .children(lines.into_iter().map(|line| div().child(line)))
            .into_any_element()
    }
}
