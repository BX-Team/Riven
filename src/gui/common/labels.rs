use std::time::Duration;

use gpui::SharedString;
use riven_format::{Instance, LoaderKind};
use riven_launch::game::Stage;
use rust_i18n::t;

use crate::gui::common::time;

pub fn loader_display(kind: riven_format::LoaderKind) -> &'static str {
    match kind {
        riven_format::LoaderKind::Fabric => "Fabric",
        riven_format::LoaderKind::Quilt => "Quilt",
        riven_format::LoaderKind::Forge => "Forge",
        riven_format::LoaderKind::NeoForge => "NeoForge",
    }
}

pub fn loader_label(instance: &Instance) -> String {
    match &instance.loader {
        Some(loader) => format!(
            "{} · {} {}",
            instance.minecraft,
            loader_display(loader.kind),
            loader.version
        ),
        None => format!("{} · {}", instance.minecraft, t!("instance.vanilla")),
    }
}

/// "3 h 12 min played · yesterday", or none for an instance never started.
pub fn played(instance: &Instance) -> Option<String> {
    if instance.play_seconds == 0 && instance.last_played.is_none() {
        return None;
    }
    let minutes = instance.play_seconds / 60;
    let total = match minutes {
        0 => t!("time.under_minute"),
        1..60 => t!("time.minutes", m = minutes),
        _ => t!("time.hours_minutes", h = minutes / 60, m = minutes % 60),
    };
    let last = instance
        .last_played
        .as_deref()
        .and_then(riven_launch::parse_rfc3339)
        .map(|secs| time::ago(std::time::UNIX_EPOCH + Duration::from_secs(secs)));
    Some(match last {
        Some(last) => t!("launch.played_last", total = total, last = last).into(),
        None => t!("launch.played", total = total).into(),
    })
}

pub fn stage_label(stage: Stage) -> String {
    match stage {
        Stage::SignIn => t!("launch.stage.sign_in"),
        Stage::Pack => t!("launch.stage.pack"),
        Stage::Convert => t!("launch.stage.convert"),
        Stage::Backup => t!("launch.stage.backup"),
        Stage::PackDownload => t!("launch.stage.pack_download"),
        Stage::PackInstall => t!("launch.stage.pack_install"),
        Stage::Metadata => t!("launch.stage.metadata"),
        Stage::Java => t!("launch.stage.java"),
        Stage::Game => t!("launch.stage.game"),
        Stage::Loader => t!("launch.stage.loader"),
        Stage::Starting => t!("launch.stage.starting"),
    }
    .into()
}

pub fn loader_or_vanilla(kind: Option<LoaderKind>) -> SharedString {
    match kind {
        None => t!("instance.vanilla").into(),
        Some(kind) => loader_display(kind).into(),
    }
}

/// A byte count in binary units: 1536 → "1.5 KB".
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024. && unit + 1 < UNITS.len() {
        value /= 1024.;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
