use gpui::{AnyElement, Context, IntoElement, SharedString, Styled as _, px};
use riven_format::Settings as Prefs;
use rust_i18n::t;

use super::{SettingsView, group_title, prefs, write};
use moonglass::{self, Section, Switch, TextArea, TextField, setting_block, setting_row};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Text {
    JvmArgs,
    Width,
    Height,
    PreLaunch,
    PostExit,
}

pub(super) const FIELDS: [Text; 2] = [Text::Width, Text::Height];

/// Settings that can grow long, edited in multi-line fields.
pub(super) const AREAS: [Text; 3] = [Text::JvmArgs, Text::PreLaunch, Text::PostExit];

impl Text {
    pub(super) fn read(self, s: &Prefs) -> String {
        let l = &s.launch;
        let opt = |v: &Option<String>| v.clone().unwrap_or_default();
        match self {
            Text::JvmArgs => l.jvm_args.join(" "),
            Text::Width => l.window.width.to_string(),
            Text::Height => l.window.height.to_string(),
            Text::PreLaunch => opt(&l.commands.pre_launch),
            Text::PostExit => opt(&l.commands.post_exit),
        }
    }

    pub(super) fn write(self, value: &str, s: &mut Prefs) {
        let l = &mut s.launch;
        let number = |fallback: u32| value.parse().unwrap_or(fallback);
        let opt = || (!value.is_empty()).then(|| value.to_owned());
        match self {
            Text::JvmArgs => l.jvm_args = value.split_whitespace().map(str::to_owned).collect(),
            Text::Width => l.window.width = number(l.window.width),
            Text::Height => l.window.height = number(l.window.height),
            Text::PreLaunch => l.commands.pre_launch = opt(),
            Text::PostExit => l.commands.post_exit = opt(),
        }
    }
}

/// A Linux tool the game can start through.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tweak {
    MangoHud,
    GameMode,
}

impl Tweak {
    pub const ALL: [Tweak; 2] = [Tweak::MangoHud, Tweak::GameMode];

    fn command(self) -> &'static str {
        match self {
            Tweak::MangoHud => "mangohud",
            Tweak::GameMode => "gamemoderun",
        }
    }

    fn installed(self) -> bool {
        static FOUND: std::sync::OnceLock<[bool; 2]> = std::sync::OnceLock::new();
        FOUND.get_or_init(|| Tweak::ALL.map(|t| riven_launch::on_path(t.command())))[self as usize]
    }

    pub fn get(self, c: &riven_format::LaunchCommands) -> bool {
        match self {
            Tweak::MangoHud => c.mangohud,
            Tweak::GameMode => c.gamemode,
        }
    }

    pub fn set(self, c: &mut riven_format::LaunchCommands, on: bool) {
        match self {
            Tweak::MangoHud => c.mangohud = on,
            Tweak::GameMode => c.gamemode = on,
        }
    }

    pub fn title(self) -> String {
        match self {
            Tweak::MangoHud => t!("tweaks.mangohud"),
            Tweak::GameMode => t!("tweaks.gamemode"),
        }
        .into()
    }

    pub fn hint(self) -> String {
        match (self, self.installed()) {
            (_, false) => t!("tweaks.missing", command = self.command()),
            (Tweak::MangoHud, true) => t!("tweaks.mangohud_hint"),
            (Tweak::GameMode, true) => t!("tweaks.gamemode_hint"),
        }
        .into()
    }

    /// Its switch, off and locked while the tool is not installed.
    pub fn switch(self, scope: &str, c: &riven_format::LaunchCommands) -> Switch {
        let installed = self.installed();
        Switch::new(
            SharedString::from(format!("{scope}-tweak-{}", self as u8)),
            installed && self.get(c),
        )
        .disabled(!installed)
        .accessible(self.title())
    }
}

impl SettingsView {
    pub(super) fn java(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            Section::new()
                .row(setting_block(
                    t!("settings.java_path").to_string(),
                    Some(t!("settings.java_path_hint").into()),
                    self.java.clone(),
                    cx,
                ))
                .row(setting_block(
                    t!("settings.memory").to_string(),
                    None,
                    self.memory.clone(),
                    cx,
                ))
                .row(setting_block(
                    t!("settings.jvm_args").to_string(),
                    Some(t!("settings.jvm_args_hint").into()),
                    TextArea::new(self.area(Text::JvmArgs)),
                    cx,
                ))
                .into_any_element(),
        ]
    }

    pub(super) fn launch(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let fullscreen = prefs(cx).launch.window.fullscreen;
        let mut cards = vec![
            group_title(t!("settings.window").into(), cx),
            Section::new()
                .row(setting_row(
                    t!("settings.window_width").to_string(),
                    None,
                    TextField::new(self.field(Text::Width)).w(px(120.)),
                    cx,
                ))
                .row(setting_row(
                    t!("settings.window_height").to_string(),
                    None,
                    TextField::new(self.field(Text::Height)).w(px(120.)),
                    cx,
                ))
                .row(setting_row(
                    t!("settings.window_fullscreen").to_string(),
                    None,
                    Switch::new("fullscreen", fullscreen)
                        .large()
                        .accessible(t!("settings.window_fullscreen").to_string())
                        .on_change(|v, _, cx| write(cx, |s| s.launch.window.fullscreen = v)),
                    cx,
                ))
                .into_any_element(),
            group_title(t!("instance_settings.commands").into(), cx),
            Section::new()
                .row(setting_block(
                    t!("instance_settings.pre_launch").to_string(),
                    Some(t!("settings.pre_launch_hint").into()),
                    TextArea::new(self.area(Text::PreLaunch)),
                    cx,
                ))
                .row(setting_block(
                    t!("instance_settings.post_exit").to_string(),
                    Some(t!("settings.post_exit_hint").into()),
                    TextArea::new(self.area(Text::PostExit)),
                    cx,
                ))
                .into_any_element(),
        ];
        if cfg!(target_os = "linux") {
            let commands = prefs(cx).launch.commands.clone();
            let mut section = Section::new();
            for tweak in Tweak::ALL {
                section = section.row(setting_row(
                    tweak.title(),
                    Some(tweak.hint().into()),
                    tweak
                        .switch("settings", &commands)
                        .large()
                        .on_change(move |on, _, cx| {
                            write(cx, |s| tweak.set(&mut s.launch.commands, on))
                        }),
                    cx,
                ));
            }
            cards.extend([
                group_title(t!("tweaks.title").into(), cx),
                section.into_any_element(),
            ]);
        }
        cards
    }
}
