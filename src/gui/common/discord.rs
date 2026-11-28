use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use gpui::App;
use riven_format::{DiscordStatus, Instance};
use riven_launch::discord::{Activity, Place, Presence, place};
use rust_i18n::t;

use crate::gui::common::labels;
use crate::gui::common::session::Phase;
use crate::gui::common::state::AppState;

/// The two lines Discord shows under the game's name.
pub fn lines(status: &DiscordStatus, instance: &Instance, place: Option<&Place>) -> [String; 2] {
    let loader = labels::loader_or_vanilla(instance.loader.as_ref().map(|l| l.kind));
    let version = format!("{} · {loader}", instance.minecraft);
    compose(status, &instance.name, &version, place)
}

/// [`lines`] for a made-up pack, when there is no instance to show.
pub fn example_lines(status: &DiscordStatus, place: Option<&Place>) -> [String; 2] {
    let name = t!("settings.discord_pack_example");
    compose(status, &name, "1.21.4 · Fabric", place)
}

fn compose(
    status: &DiscordStatus,
    name: &str,
    version: &str,
    place: Option<&Place>,
) -> [String; 2] {
    let mut first = vec![if status.pack {
        name.to_owned()
    } else {
        t!("discord.via_riven").to_string()
    }];
    if status.version {
        first.push(version.to_owned());
    }
    let second = match place.filter(|_| status.place) {
        Some(Place::Server(address)) => t!("discord.server", address = address).to_string(),
        Some(Place::World) => t!("discord.world").to_string(),
        None => "Riven Launcher".to_string(),
    };
    [first.join(" · "), second]
}

/// Shows the running game on the player's Discord profile while the setting is on.
pub fn init(cx: &mut App) {
    let presence = Presence::start();
    let mut shown: Option<Activity> = None;
    // Unix start time per game pid, so the elapsed timer does not jitter between renders.
    let mut started: HashMap<u32, u64> = HashMap::new();
    cx.observe(&AppState::global(cx), move |app, cx| {
        let st = app.read(cx);
        let status = st.settings.discord;
        let running = st
            .sessions
            .iter()
            .find_map(|(id, session)| match session.phase {
                Phase::Running { pid, since } => Some((id, session, pid, since)),
                _ => None,
            });
        let activity = running
            .filter(|_| status.on)
            .and_then(|(id, session, pid, since)| {
                let instance = st.instances.iter().find(|(i, _)| i == id).map(|(_, i)| i)?;
                let place = status
                    .place
                    .then(|| session.log.iter().rev().find_map(|(_, line)| place(line)))
                    .flatten()
                    .flatten();
                let [details, state] = lines(&status, instance, place.as_ref());
                let start = *started.entry(pid).or_insert_with(|| unix(since));
                Some(Activity {
                    details,
                    state,
                    start,
                })
            });
        if activity != shown {
            presence.set(activity.clone());
            shown = activity;
        }
    })
    .detach();
}

fn unix(since: Instant) -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    now.saturating_sub(since.elapsed().as_secs())
}
