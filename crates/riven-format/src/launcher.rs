use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::Loader;

/// `<config>/riven/settings.json` — launcher-wide preferences and launch defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Settings {
    #[serde(default)]
    pub appearance: Appearance,
    /// UI language (`en-US`, `ru-RU`); none follows the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub developer_mode: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reduce_motion: bool,
    #[serde(default)]
    pub launch: LaunchSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_account: Option<String>,
    /// Pack project folders opened in the developer section, the latest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_projects: Vec<String>,
    #[serde(default, skip_serializing_if = "DevPanel::is_default")]
    pub dev_panel: DevPanel,
    /// Riven looks for a new version only when asked, not at startup.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual_updates: bool,
    /// BX ID, friends and playing together are off: the launcher only plays.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bxid_off: bool,
    /// Friend requests and invites come without the launcher's sound.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alert_sound_off: bool,
    /// Riven's agent leaves skins alone: only Mojang's skins, and offline accounts cannot join LAN worlds.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skins_agent_off: bool,
    /// The first-run setup was finished or skipped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub onboarded: bool,
    #[serde(default, skip_serializing_if = "WhilePlaying::is_default")]
    pub while_playing: WhilePlaying,
    /// Zips an instance's worlds before a pack update changes its files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub backup_worlds: bool,
    /// How many of those copies each world keeps.
    #[serde(
        default = "default_backup_copies",
        skip_serializing_if = "is_default_backup_copies"
    )]
    pub backup_copies: u32,
    #[serde(default, skip_serializing_if = "DiscordStatus::is_default")]
    pub discord: DiscordStatus,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Default::default(),
            language: Default::default(),
            developer_mode: Default::default(),
            reduce_motion: Default::default(),
            launch: Default::default(),
            selected_instance: Default::default(),
            selected_account: Default::default(),
            recent_projects: Default::default(),
            dev_panel: Default::default(),
            manual_updates: Default::default(),
            bxid_off: Default::default(),
            alert_sound_off: Default::default(),
            skins_agent_off: Default::default(),
            onboarded: Default::default(),
            while_playing: Default::default(),
            backup_worlds: Default::default(),
            backup_copies: default_backup_copies(),
            discord: Default::default(),
        }
    }
}

/// What Discord shows on the player's profile while a game runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscordStatus {
    #[serde(default = "yes")]
    pub on: bool,
    /// The instance's name instead of only "Minecraft".
    #[serde(default = "yes")]
    pub pack: bool,
    /// The Minecraft version and loader.
    #[serde(default = "yes")]
    pub version: bool,
    /// A singleplayer world or the server's address.
    #[serde(default)]
    pub place: bool,
}

fn yes() -> bool {
    true
}

impl Default for DiscordStatus {
    fn default() -> Self {
        Self {
            on: true,
            pack: true,
            version: true,
            place: false,
        }
    }
}

impl DiscordStatus {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

fn default_backup_copies() -> u32 {
    3
}

fn is_default_backup_copies(n: &u32) -> bool {
    *n == default_backup_copies()
}

/// What the launcher window does while a game it started runs; a crash always brings it back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WhilePlaying {
    #[default]
    Keep,
    Minimize,
    /// Minimized while the game runs, shown again once it exits.
    MinimizeUntilExit,
}

impl WhilePlaying {
    fn is_default(&self) -> bool {
        *self == Self::Keep
    }
}

/// The developer section's panels: the bottom one (Problems, Output, Game log) and the side ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DevPanel {
    /// Height in logical pixels.
    pub height: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sidebar_hidden: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inspector_hidden: bool,
    /// Widths in logical pixels; 0 keeps the built-in one.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub sidebar_width: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub inspector_width: u32,
    /// The content list's name, file, source, side and group columns.
    #[serde(
        default,
        skip_serializing_if = "all_zero",
        deserialize_with = "any_columns"
    )]
    pub columns: [u32; 5],
    /// The file editor's text size; 0 keeps the built-in one.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub editor_font: u32,
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

/// Reads a column list of any length, so adding or dropping a column keeps the settings readable.
fn any_columns<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[u32; 5], D::Error> {
    let found: Vec<u32> = Deserialize::deserialize(d)?;
    let mut out = [0; 5];
    for (slot, w) in out.iter_mut().zip(found) {
        *slot = w;
    }
    Ok(out)
}

fn all_zero(n: &[u32; 5]) -> bool {
    n.iter().all(|w| *w == 0)
}

impl DevPanel {
    pub const DEFAULT_HEIGHT: u32 = 240;

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for DevPanel {
    fn default() -> Self {
        Self {
            height: Self::DEFAULT_HEIGHT,
            hidden: false,
            sidebar_hidden: false,
            inspector_hidden: false,
            sidebar_width: 0,
            inspector_width: 0,
            columns: [0; 5],
            editor_font: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Appearance {
    pub mode: ThemeMode,
    pub dark: String,
    pub light: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: ThemeMode::System,
            dark: "graphite".into(),
            light: "day".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// How the game starts; every group can be overridden per instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LaunchSettings {
    pub java: JavaChoice,
    pub memory: MemoryMb,
    #[serde(default)]
    pub jvm_args: Vec<String>,
    pub window: GameWindow,
    #[serde(default)]
    pub commands: LaunchCommands,
}

impl Default for LaunchSettings {
    fn default() -> Self {
        Self {
            java: JavaChoice::Auto,
            memory: MemoryMb { max: 4096 },
            jvm_args: vec![],
            window: GameWindow {
                width: 1280,
                height: 720,
                fullscreen: false,
            },
            commands: LaunchCommands::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum JavaChoice {
    /// The major version Minecraft needs, downloaded when missing.
    Auto,
    /// A specific `java` executable.
    Path { path: String },
}

/// The most memory the game gets; the least is the launcher's choice, and a `min` older settings saved is ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryMb {
    pub max: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GameWindow {
    pub width: u32,
    pub height: u32,
    /// Starts the game fullscreen; `maximized` is the name older settings used.
    #[serde(
        default,
        alias = "maximized",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub fullscreen: bool,
}

/// Commands run around the game: before it, after it exits, what it starts through and its environment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LaunchCommands {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_launch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_exit: Option<String>,
    /// A command the game starts through, such as `prime-run`; split on whitespace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrapper: Option<String>,
    /// Environment variables the game gets on top of the launcher's.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub env: std::collections::BTreeMap<String, String>,
    /// Starts the game through `mangohud` (Linux).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mangohud: bool,
    /// Starts the game through `gamemoderun` (Linux).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gamemode: bool,
}

/// `<data>/riven/instances/<id>/instance.json` — one game installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Instance {
    pub name: String,
    pub minecraft: String,
    /// None runs vanilla.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<Loader>,
    /// Launch groups this instance sets itself instead of inheriting the launcher's.
    #[serde(default)]
    pub overrides: LaunchOverrides,
    /// Lets the player add their own mods to an instance installed from a pack.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_mods: bool,
    /// The Modrinth modpack version this instance was installed from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modrinth: Option<ModrinthPack>,
    /// The GitHub release this instance's modpack was installed from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<GitHubPack>,
    /// RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub play_seconds: u64,
}

/// `<data>/riven/instances/<id>/running.json` — a game that is running, so a restarted launcher finds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Running {
    pub pid: u32,
    /// RFC 3339.
    pub started: String,
    /// When the OS says the process started, in its own unit; tells a reused pid apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<u64>,
}

/// `<data>/riven/instances/<id>/joins.json` — when Riven last started the game straight onto each server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Joins {
    /// RFC 3339 by the address as `servers.dat` keeps it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub servers: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModrinthPack {
    /// Project id.
    pub project: String,
    /// Version id.
    pub version: String,
}

/// A modpack published as a GitHub release asset, followed like an app in Obtainium.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitHubPack {
    /// `owner/name`.
    pub repo: String,
    /// The installed release's tag.
    pub tag: String,
    /// The asset's extension, `mrpack` or `riven`, which newer releases are searched for.
    pub kind: String,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LaunchOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<JavaChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemoryMb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jvm_args: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<GameWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<LaunchCommands>,
}

impl LaunchOverrides {
    /// `defaults` with this instance's overrides applied.
    pub fn resolve(&self, defaults: &LaunchSettings) -> LaunchSettings {
        LaunchSettings {
            java: self.java.clone().unwrap_or_else(|| defaults.java.clone()),
            memory: self.memory.unwrap_or(defaults.memory),
            jvm_args: self
                .jvm_args
                .clone()
                .unwrap_or_else(|| defaults.jvm_args.clone()),
            window: self.window.unwrap_or(defaults.window),
            commands: self
                .commands
                .clone()
                .unwrap_or_else(|| defaults.commands.clone()),
        }
    }
}

/// `<config>/riven/accounts.json` — accounts the launcher can play with; secrets stay in the keychain.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Accounts {
    #[serde(default)]
    pub accounts: Vec<Account>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Account {
    /// Player UUID, hyphenated.
    pub id: String,
    pub name: String,
    pub kind: AccountKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    Offline,
    Microsoft,
}
