pub mod invites;
pub mod panel;
pub mod people;
pub mod pill;

use gpui::{App, AppContext as _, Context, Entity, Global, SharedString, Subscription, Window};
use moonglass::toast::ToastKind;
use std::collections::HashSet;
use std::sync::Arc;

use riven_format::AccountKind;
use riven_play::friends::{self};
use riven_play::id::{self, Me};
use riven_play::lobby::{Lobby, LobbyGame};
use riven_play::presence::{self, Event, ServerEvent};
use riven_play::skins::{self, MyProfiles};
use riven_play::tunnel::{Guest, Host, HostEvent, Signals};
use riven_play::{Activity, Friend, Friends, PlayError, PlayUser, Status as Visibility, lan};
use rust_i18n::t;

use crate::gui::common::runtime;
use crate::gui::common::session::Phase;
use crate::gui::common::sound;
use crate::gui::common::state::AppState;
use crate::gui::play::panel::panel_open;
use crate::gui::widgets::dialog;
use crate::gui::widgets::problem;

/// How long an invite stays as a card in the corner of the window.
const INVITE_CARD: std::time::Duration = std::time::Duration::from_secs(30);

/// Whether this launcher is signed in to BX ID.
#[derive(Clone, PartialEq)]
pub enum Status {
    /// Asking BX ID at start-up.
    Checking,
    SignedOut,
    SignedIn(Me),
}

/// A world of a running instance shared with friends through a lobby.
pub struct Hosting {
    pub instance: String,
    /// `None` while the lobby opens.
    host: Option<Arc<Host>>,
    /// Invited BX ID ids, including those asked while the lobby was still opening.
    pub invited: Vec<String>,
    /// Guests whose connection is up.
    pub joined: Vec<String>,
    /// Every friend may join without an invite.
    pub open: bool,
    epoch: u64,
}

pub enum Joining {
    Connecting(Lobby),
    Joined { lobby: Lobby, guest: Arc<Guest> },
}

impl Joining {
    pub fn lobby(&self) -> &Lobby {
        match self {
            Self::Connecting(lobby) | Self::Joined { lobby, .. } => lobby,
        }
    }
}

/// BX ID, friends and presence: one per app, alive while the launcher runs.
pub struct PlayState {
    pub status: Status,
    pub friends: Option<Friends>,
    /// The offline nicks this BX ID holds, with their skins.
    pub nicks: Option<MyProfiles>,
    /// Offline accounts here whose nick another BX ID holds, lower-cased.
    pub taken: HashSet<String>,
    /// Nicks of accounts removed here whose release is under way, lower-cased: never added back meanwhile.
    releasing: HashSet<String>,
    /// Whether the presence socket is up; friends see this launcher online only then.
    pub connected: bool,
    pub error: Option<SharedString>,
    /// The running instance whose world is open to LAN, and its port.
    pub lan: Option<(String, u16)>,
    /// Whether a game runs at all, to tell the player to open the world to LAN.
    pub playing: bool,
    pub hosting: Option<Hosting>,
    pub joining: Option<Joining>,
    /// Lobbies friends invited this player to and the friend who asked.
    pub invites: Vec<(Lobby, PlayUser)>,
    /// Invites still shown as cards in the corner; they stay in the friends list after.
    pub fresh: Vec<String>,
    /// What this account shows friends; the server keeps it.
    pub visibility: Visibility,
    connection: Option<presence::Connection>,
    signals: Signals,
    /// The running instance, before the open lobby is added to it.
    game: Option<Activity>,
    /// What was last sent to friends.
    activity: Option<Activity>,
    epoch: u64,
    /// The `bxid_off` setting last seen, so switching it connects or disconnects once.
    enabled: bool,
    _sessions: Option<Subscription>,
}

struct GlobalPlay(Entity<PlayState>);

impl Global for GlobalPlay {}

impl PlayState {
    pub fn init(cx: &mut App) {
        let state = cx.new(|cx| {
            let sessions = cx.observe(&AppState::global(cx), |this: &mut Self, app, cx| {
                this.follow_setting(&app, cx);
                this.follow_game(&app, cx)
            });
            let enabled = !AppState::global(cx).read(cx).settings.bxid_off;
            let mut this = Self {
                status: Status::Checking,
                friends: None,
                nicks: None,
                taken: HashSet::new(),
                releasing: HashSet::new(),
                connected: false,
                error: None,
                lan: None,
                playing: false,
                hosting: None,
                joining: None,
                invites: Vec::new(),
                fresh: Vec::new(),
                visibility: Visibility::Online,
                connection: None,
                signals: Signals::default(),
                game: None,
                activity: None,
                epoch: 0,
                enabled,
                _sessions: Some(sessions),
            };
            if enabled {
                this.check(cx);
            } else {
                this.status = Status::SignedOut;
            }
            this
        });
        cx.set_global(GlobalPlay(state));
    }

    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalPlay>().0.clone()
    }

    /// Whether BX ID is on; off, the launcher shows and connects nothing of it.
    pub fn enabled(cx: &App) -> bool {
        !AppState::global(cx).read(cx).settings.bxid_off
    }

    /// Connects or drops everything when BX ID is switched on or off; the session is kept.
    fn follow_setting(&mut self, app: &Entity<AppState>, cx: &mut Context<Self>) {
        let enabled = !app.read(cx).settings.bxid_off;
        if enabled == self.enabled {
            return;
        }
        self.enabled = enabled;
        if enabled {
            self.status = Status::Checking;
            self.check(cx);
        } else {
            self.forget(cx);
        }
    }

    pub fn me(&self) -> Option<&Me> {
        match &self.status {
            Status::SignedIn(me) => Some(me),
            _ => None,
        }
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        let me = runtime::spawn(async {
            // scripts/bxid-dev.sh hands each sandboxed launcher the session `bun dev:id` seeded.
            match std::env::var("RIVEN_BXID_TOKEN") {
                Ok(token) if !token.is_empty() => id::sign_in_with_token(token).await.map(Some),
                _ => id::me().await,
            }
        });
        cx.spawn(async move |this, cx| {
            let me = me.await;
            let _ = this.update(cx, |s, cx| match me {
                Ok(Ok(Some(me))) => s.signed_in(me, cx),
                Ok(Ok(None)) => {
                    s.status = Status::SignedOut;
                    cx.notify();
                }
                Ok(Err(e)) => {
                    // Offline or BX Team down: keep the session and try again on the next start.
                    tracing::warn!("BX ID: {e}");
                    s.status = Status::SignedOut;
                    s.error = Some(problem::play_error(&e).into());
                    cx.notify();
                }
                Err(_) => {}
            });
        })
        .detach();
    }

    pub fn signed_in(&mut self, me: Me, cx: &mut Context<Self>) {
        self.status = Status::SignedIn(me);
        self.error = None;
        self.connect(cx);
        self.refresh(cx);
        self.sync_nicks(cx);
        cx.notify();
    }

    /// Whether this BX ID holds `name`, so the account can wear a skin.
    pub fn owns(&self, name: &str) -> bool {
        self.nicks.as_ref().is_some_and(|n| n.get(name).is_some())
    }

    pub fn is_taken(&self, name: &str) -> bool {
        self.taken.contains(&name.to_ascii_lowercase())
    }

    /// Claims the free nicks of this computer's offline accounts, then shows the skin of each nick held.
    /// A nick released on the site stays released: only adding the account again claims it.
    pub fn sync_nicks(&mut self, cx: &mut Context<Self>) {
        if self.me().is_none() {
            return;
        }
        let names: Vec<String> = AppState::global(cx)
            .read(cx)
            .accounts
            .accounts
            .iter()
            .filter(|a| a.kind == AccountKind::Offline)
            .map(|a| a.name.clone())
            .collect();
        let synced = runtime::spawn(async move {
            let mut mine = skins::profiles().await?;
            let mut taken = HashSet::new();
            for name in names {
                let released = mine.held.iter().any(|h| h.name.eq_ignore_ascii_case(&name));
                if released || mine.get(&name).is_some() || mine.profiles.len() >= mine.limit {
                    continue;
                }
                match skins::claim(&name).await {
                    Ok(profile) => mine.profiles.push(profile),
                    Err(PlayError::Taken(_)) => {
                        taken.insert(name.to_ascii_lowercase());
                    }
                    Err(e) => tracing::warn!("nick {name}: {e}"),
                }
            }
            Ok::<_, PlayError>((mine, taken))
        });
        cx.spawn(async move |this, cx| {
            let Ok(synced) = synced.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| match synced {
                Ok((mine, taken)) => {
                    // A nick claimed on bxteam.org or another computer becomes an offline account here too.
                    let missing: Vec<String> = mine
                        .profiles
                        .iter()
                        .filter(|p| !s.releasing.contains(&p.name.to_ascii_lowercase()))
                        .map(|p| p.name.clone())
                        .collect();
                    AppState::global(cx).update(cx, |app, cx| app.adopt_nicks(missing, cx));
                    let worn = mine
                        .profiles
                        .iter()
                        .map(|p| (p.name.clone(), p.skin.clone()))
                        .collect();
                    AppState::global(cx).update(cx, |app, cx| app.show_nick_skins(worn, cx));
                    s.nicks = Some(mine);
                    s.taken = taken;
                    cx.notify();
                }
                Err(PlayError::SignedOut) => s.forget(cx),
                Err(e) => tracing::warn!("nicks: {e}"),
            });
        })
        .detach();
    }

    /// Lets go of a nick when its offline account leaves this launcher; held a few days for this BX ID.
    pub fn release_nick(&mut self, name: String, cx: &mut Context<Self>) {
        if !self.owns(&name) {
            return;
        }
        self.releasing.insert(name.to_ascii_lowercase());
        let released = runtime::spawn(async move { skins::release(&name).await });
        cx.spawn(async move |this, cx| {
            if let Ok(Err(e)) = released.await {
                tracing::warn!("{e}");
            }
            let _ = this.update(cx, |s, cx| s.sync_nicks(cx));
        })
        .detach();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let activity = self.activity.clone();
        let connection = runtime::spawn(async move {
            let connection = presence::connect(move |event| {
                let _ = tx.send(event);
            });
            connection.set_activity(activity);
            connection
        });
        cx.spawn(async move |this, cx| {
            let Ok(connection) = connection.await else {
                return;
            };
            if this
                .update(cx, |s, _| s.connection = Some(connection))
                .is_err()
            {
                return;
            }
            while let Some(event) = rx.recv().await {
                if this.update(cx, |s, cx| s.on_event(event, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Connected => {
                self.connected = true;
                self.refresh(cx);
                self.check_invites(cx);
            }
            Event::Disconnected => self.connected = false,
            Event::SignedOut => self.forget(cx),
            Event::Server(ServerEvent::Status { status }) => self.visibility = status,
            Event::Server(ServerEvent::Presence { user_id, presence }) => {
                if let Some(friend) = self.friend_mut(&user_id) {
                    friend.presence = presence;
                }
            }
            Event::Server(ServerEvent::FriendRequest { user }) => {
                self.alert(t!("friends.toast_request", name = user.shown()).into(), cx);
                self.refresh(cx);
            }
            Event::Server(ServerEvent::FriendAdded { user }) => {
                if !panel_open(cx) {
                    moonglass::toast::show(
                        ToastKind::Info,
                        t!("friends.toast_added", name = user.shown()).to_string(),
                        cx,
                    );
                }
                self.refresh(cx);
            }
            Event::Server(ServerEvent::FriendRemoved { .. }) => self.refresh(cx),
            Event::Server(ServerEvent::Skin { user_id }) => {
                if self.me().is_some_and(|me| me.id == user_id) {
                    self.sync_nicks(cx);
                }
            }
            Event::Server(ServerEvent::Signal { lobby, from, data }) => {
                self.signals.deliver(&lobby, from, data)
            }
            Event::Server(ServerEvent::Invite { lobby, from }) => {
                self.ring(cx);
                if let Some(url) = from.image.clone() {
                    AppState::global(cx).update(cx, |app, cx| app.want_pictures(vec![url], cx));
                }
                let id = lobby.id.clone();
                self.invites.retain(|(l, _)| l.id != lobby.id);
                self.invites.push((*lobby, from));
                self.fresh.retain(|l| *l != id);
                if panel_open(cx) {
                    cx.notify();
                    return;
                }
                self.fresh.push(id.clone());
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(INVITE_CARD).await;
                    let _ = this.update(cx, |s, cx| {
                        s.fresh.retain(|l| *l != id);
                        cx.notify();
                    });
                })
                .detach();
            }
            Event::Server(ServerEvent::Lobby { lobby }) => {
                // Joining or declining from another launcher uses the invite up.
                if let Status::SignedIn(me) = &self.status
                    && !lobby.invited.contains(&me.id)
                {
                    self.invites.retain(|(l, _)| l.id != lobby.id);
                }
                if let Some(hosting) = &mut self.hosting
                    && hosting
                        .host
                        .as_ref()
                        .is_some_and(|h| h.lobby.id == lobby.id)
                {
                    hosting.invited = lobby.invited.clone();
                    hosting.open = lobby.open;
                }
                if let Status::SignedIn(me) = &self.status
                    && !lobby.members.contains(&me.id)
                    && lobby.host != me.id
                {
                    let id = lobby.id.clone();
                    self.kicked_out(&id, cx);
                }
            }
            Event::Server(ServerEvent::LobbyClosed { lobby }) => {
                self.invites.retain(|(l, _)| l.id != lobby);
                if let Some(joining) = &self.joining
                    && joining.lobby().id == lobby
                {
                    moonglass::toast::show(
                        ToastKind::Info,
                        t!("friends.toast_closed", name = joining.lobby().name).to_string(),
                        cx,
                    );
                    self.leave(cx);
                }
            }
            Event::Server(_) => {}
        }
        cx.notify();
    }

    /// A toast for something addressed to this player, with the launcher's sound;
    /// the open friends panel already shows it, so then only the sound.
    fn alert(&self, text: String, cx: &mut Context<Self>) {
        if !panel_open(cx) {
            moonglass::toast::show(ToastKind::Info, text, cx);
        }
        self.ring(cx);
    }

    /// The chime alone, for news shown some other way than a toast.
    fn ring(&self, cx: &App) {
        let sound_off = AppState::global(cx).read(cx).settings.alert_sound_off;
        if self.visibility != Visibility::Busy && !sound_off {
            sound::chime();
        }
    }

    /// Shows friends this status; the server tells this account's other launchers.
    pub fn set_visibility(&mut self, visibility: Visibility, cx: &mut Context<Self>) {
        self.visibility = visibility;
        if let Some(connection) = &self.connection {
            connection.set_status(visibility);
        }
        cx.notify();
    }

    fn friend_mut(&mut self, user_id: &str) -> Option<&mut Friend> {
        self.friends
            .as_mut()?
            .friends
            .iter_mut()
            .find(|f| f.user.id == user_id)
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let fetched = runtime::spawn(friends::list());
        cx.spawn(async move |this, cx| {
            let Ok(list) = fetched.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                match list {
                    Ok(list) => {
                        let mut pictures: Vec<String> = list
                            .friends
                            .iter()
                            .map(|f| &f.user)
                            .chain(&list.incoming)
                            .chain(&list.outgoing)
                            .filter_map(|u| u.image.clone())
                            .collect();
                        pictures.extend(s.me().and_then(|me| me.image.clone()));
                        AppState::global(cx).update(cx, |app, cx| app.want_pictures(pictures, cx));
                        s.friends = Some(list);
                    }
                    Err(PlayError::SignedOut) => return s.forget(cx),
                    Err(e) => s.error = Some(problem::play_error(&e).into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Tells friends which instance is running and follows its world being opened to LAN.
    fn follow_game(&mut self, app: &Entity<AppState>, cx: &mut Context<Self>) {
        let st = app.read(cx);
        let running = || {
            st.sessions
                .iter()
                .filter(|(_, s)| matches!(s.phase, Phase::Running { .. }))
        };
        self.playing = running().next().is_some();
        let lan = running().find_map(|(id, session)| {
            let port = session.log.iter().rev().find_map(|(_, line)| {
                lan::opened_port(line)
                    .map(Some)
                    .or_else(|| lan::stopped(line).then_some(None))
            })??;
            Some((id.clone(), port))
        });
        if lan != self.lan {
            self.lan = lan.clone();
            match (&self.hosting, &lan) {
                (Some(h), Some((instance, port))) if &h.instance == instance => {
                    if let Some(host) = &h.host {
                        host.set_port(*port);
                    }
                }
                (Some(_), _) => self.stop_hosting(cx),
                (None, _) => {}
            }
            cx.notify();
        }
        let st = app.read(cx);
        self.game = st.sessions.iter().find_map(|(id, session)| {
            matches!(session.phase, Phase::Running { .. }).then(|| {
                let instance = st.instances.iter().find(|(i, _)| i == id).map(|(_, i)| i)?;
                Some(Activity {
                    name: instance.name.clone(),
                    minecraft: instance.minecraft.clone(),
                    lobby: None,
                    players: 0,
                })
            })?
        });
        self.send_activity();
    }

    /// The running game, with the lobby friends may walk into when it is open.
    fn send_activity(&mut self) {
        let open = self
            .hosting
            .as_ref()
            .filter(|h| h.open)
            .and_then(|h| Some((h.host.as_ref()?.lobby.id.clone(), h.joined.len() as u32 + 1)));
        let activity = self.game.clone().map(|game| Activity {
            players: open.as_ref().map_or(0, |(_, n)| *n),
            lobby: open.map(|(id, _)| id),
            ..game
        });
        if activity == self.activity {
            return;
        }
        self.activity = activity.clone();
        if let Some(connection) = &self.connection {
            connection.set_activity(activity);
        }
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        let done = runtime::spawn(id::sign_out());
        cx.background_spawn(async move {
            if let Ok(Err(e)) = done.await {
                tracing::warn!("BX ID sign-out: {e}");
            }
        })
        .detach();
        self.forget(cx);
    }

    /// Invites a friend to the world open to LAN, opening its lobby first if needed.
    pub fn invite(&mut self, user_id: String, cx: &mut Context<Self>) {
        if let Some(hosting) = &mut self.hosting {
            if hosting.invited.contains(&user_id) {
                return;
            }
            hosting.invited.push(user_id.clone());
            if let Some(host) = hosting.host.clone() {
                let done = runtime::spawn(async move { host.invite(&user_id).await.map(|_| ()) });
                self.report(done, cx);
            }
            cx.notify();
            return;
        }
        self.host(false, vec![user_id], cx);
    }

    /// Shares the world open to LAN with every friend (`open`) or only those invited,
    /// opening its lobby first if needed.
    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        let Some(hosting) = &mut self.hosting else {
            self.host(open, Vec::new(), cx);
            return;
        };
        hosting.open = open;
        if let Some(host) = hosting.host.clone() {
            let id = host.lobby.id.clone();
            let done =
                runtime::spawn(
                    async move { riven_play::lobby::set_open(&id, open).await.map(|_| ()) },
                );
            self.report(done, cx);
        }
        self.send_activity();
        cx.notify();
    }

    /// Opens a lobby for the world open to LAN.
    fn host(&mut self, open: bool, invited: Vec<String>, cx: &mut Context<Self>) {
        let Some((instance_id, port)) = self.lan.clone() else {
            return;
        };
        let Some(signaller) = self.connection.as_ref().map(|c| c.signaller()) else {
            return;
        };
        let app = AppState::global(cx);
        let Some(instance) = app
            .read(cx)
            .instances
            .iter()
            .find(|(id, _)| *id == instance_id)
            .map(|(_, i)| i.clone())
        else {
            return;
        };
        self.epoch += 1;
        let epoch = self.epoch;
        let name = instance.name.clone();
        self.hosting = Some(Hosting {
            instance: instance_id,
            host: None,
            invited,
            joined: Vec::new(),
            open,
            epoch,
        });
        let game = LobbyGame::of(&instance);
        let signals = self.signals.clone();
        let (events_tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let opened = runtime::spawn(async move {
            Host::open(&name, &game, open, port, signaller, &signals, move |e| {
                let _ = events_tx.send(e);
            })
            .await
            .map(Arc::new)
        });
        cx.spawn(async move |this, cx| {
            let opened = opened.await;
            let invited = this.update(cx, |s, cx| {
                let current = s.hosting.as_mut().filter(|h| h.epoch == epoch);
                match (opened, current) {
                    (Ok(Ok(host)), Some(hosting)) => {
                        hosting.host = Some(host.clone());
                        let invited = hosting.invited.clone();
                        s.send_activity();
                        cx.notify();
                        Some((host, invited))
                    }
                    (Ok(Ok(host)), None) => {
                        runtime::spawn(async move { host.close().await });
                        None
                    }
                    (Ok(Err(e)), _) => {
                        moonglass::toast::show(ToastKind::Error, problem::play_error(&e), cx);
                        if s.hosting.as_ref().is_some_and(|h| h.epoch == epoch) {
                            s.hosting = None;
                        }
                        cx.notify();
                        None
                    }
                    (Err(_), _) => None,
                }
            });
            let Ok(Some((host, invited))) = invited else {
                return;
            };
            let done = runtime::spawn(async move {
                for user in invited {
                    host.invite(&user).await?;
                }
                Ok(())
            });
            let _ = this.update(cx, |s, cx| s.report(done, cx));
            while let Some(event) = events.recv().await {
                let alive = this.update(cx, |s, cx| {
                    let name = |s: &Self, id: &str| {
                        s.friends
                            .as_ref()
                            .and_then(|f| f.friends.iter().find(|f| f.user.id == id))
                            .map(|f| f.user.shown().to_owned())
                            .unwrap_or_default()
                    };
                    match event {
                        HostEvent::Joined(user) => {
                            let shown = name(s, &user);
                            if let Some(h) = s.hosting.as_mut().filter(|h| h.epoch == epoch) {
                                h.joined.push(user);
                                moonglass::toast::show(
                                    ToastKind::Info,
                                    t!("friends.toast_joined", name = shown).to_string(),
                                    cx,
                                );
                                s.send_activity();
                            }
                        }
                        HostEvent::Left(user) => {
                            if let Some(h) = s.hosting.as_mut().filter(|h| h.epoch == epoch) {
                                h.joined.retain(|u| *u != user);
                                h.invited.retain(|u| *u != user);
                                s.send_activity();
                            }
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn stop_hosting(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = self.hosting.take().and_then(|h| h.host) {
            let done = runtime::spawn(async move { host.close().await });
            self.report(done, cx);
        }
        self.send_activity();
        cx.notify();
    }

    /// Whether this player is in, or joining, the world `friend` opened to friends.
    pub fn in_world_of(&self, friend: &Friend) -> bool {
        let lobby = friend
            .presence
            .activity
            .as_ref()
            .and_then(|a| a.lobby.as_ref());
        self.joining
            .as_ref()
            .is_some_and(|j| lobby.is_some_and(|l| *l == j.lobby().id))
    }

    /// Joins the lobby a friend opened to all friends, from their activity.
    pub fn join_friend(&mut self, friend: &Friend, cx: &mut Context<Self>) {
        let Some(activity) = &friend.presence.activity else {
            return;
        };
        let Some(id) = activity.lobby.clone() else {
            return;
        };
        let lobby = Lobby {
            id,
            name: activity.name.clone(),
            host: friend.user.id.clone(),
            game: LobbyGame {
                minecraft: activity.minecraft.clone(),
                loader: None,
                pack: None,
            },
            members: Vec::new(),
            invited: Vec::new(),
            open: true,
            created_at: String::new(),
        };
        self.join(lobby, cx);
    }

    /// Drops the invites whose lobby closed or that were used while this launcher was offline.
    fn check_invites(&mut self, cx: &mut Context<Self>) {
        let Status::SignedIn(me) = &self.status else {
            return;
        };
        let (me, ids) = (
            me.id.clone(),
            self.invites
                .iter()
                .map(|(l, _)| l.id.clone())
                .collect::<Vec<_>>(),
        );
        if ids.is_empty() {
            return;
        }
        let checked = runtime::spawn(async move {
            let mut gone = Vec::new();
            for id in ids {
                match riven_play::lobby::get(&id).await {
                    Ok(lobby) if lobby.invited.contains(&me) => {}
                    Ok(_) | Err(PlayError::NotFound(_)) => gone.push(id),
                    Err(e) => tracing::debug!("play: cannot check invite {id}: {e}"),
                }
            }
            gone
        });
        cx.spawn(async move |this, cx| {
            let Ok(gone) = checked.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                s.invites.retain(|(l, _)| !gone.contains(&l.id));
                cx.notify();
            });
        })
        .detach();
    }

    /// Joins a lobby a friend invited this player to, leaving the one it is in.
    pub fn join(&mut self, lobby: Lobby, cx: &mut Context<Self>) {
        match &self.joining {
            // Leaving and joining the same lobby at once races the old tunnel's teardown on the host.
            Some(j) if j.lobby().id == lobby.id => return,
            Some(Joining::Connecting(_)) => return,
            Some(Joining::Joined { .. }) => self.leave(cx),
            None => {}
        }
        let Some(signaller) = self.connection.as_ref().map(|c| c.signaller()) else {
            return;
        };
        self.invites.retain(|(l, _)| l.id != lobby.id);
        self.fresh.retain(|l| *l != lobby.id);
        self.joining = Some(Joining::Connecting(lobby.clone()));
        let signals = self.signals.clone();
        let (lost_tx, lost) = tokio::sync::oneshot::channel();
        let id = lobby.id.clone();
        let joined = runtime::spawn(async move {
            Guest::join(&id, signaller, &signals, move |kicked| {
                let _ = lost_tx.send(kicked);
            })
            .await
            .map(Arc::new)
        });
        cx.spawn(async move |this, cx| {
            let joined = joined.await;
            let ok = this.update(cx, |s, cx| {
                let current = s.joining.as_ref().is_some_and(|j| j.lobby().id == lobby.id);
                let ok = match joined {
                    Ok(Ok(guest)) if current => {
                        s.joining = Some(Joining::Joined {
                            lobby: guest.lobby.clone(),
                            guest,
                        });
                        true
                    }
                    Ok(Ok(guest)) => {
                        runtime::spawn(async move { guest.leave().await });
                        false
                    }
                    Ok(Err(e)) => {
                        let text = match e {
                            PlayError::NotFound(_) => {
                                t!("friends.lobby_gone", name = lobby.name).to_string()
                            }
                            e => problem::play_error(&e),
                        };
                        moonglass::toast::show(ToastKind::Error, text, cx);
                        if current {
                            s.joining = None;
                        }
                        false
                    }
                    Err(_) => false,
                };
                cx.notify();
                ok
            });
            if !ok.unwrap_or(false) {
                return;
            }
            let Ok(kicked) = lost.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                if kicked {
                    s.kicked_out(&lobby.id, cx);
                } else if s.joining.as_ref().is_some_and(|j| j.lobby().id == lobby.id) {
                    s.joining = None;
                    moonglass::toast::show(
                        ToastKind::Warning,
                        t!("friends.toast_lost", name = lobby.name).to_string(),
                        cx,
                    );
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The host sent this player out of `lobby_id`: the lobby no longer has them, so nothing is left to leave.
    fn kicked_out(&mut self, lobby_id: &str, cx: &mut Context<Self>) {
        if let Some(joining) = self.joining.take_if(|j| j.lobby().id == lobby_id) {
            moonglass::toast::show(
                ToastKind::Warning,
                t!("friends.toast_kicked", name = joining.lobby().name).to_string(),
                cx,
            );
            cx.notify();
        }
    }

    /// Sends a guest out of the world this player hosts, or takes their invite back.
    pub fn kick(&mut self, user_id: String, cx: &mut Context<Self>) {
        let Some(hosting) = &mut self.hosting else {
            return;
        };
        hosting.invited.retain(|u| *u != user_id);
        hosting.joined.retain(|u| *u != user_id);
        if let Some(host) = hosting.host.clone() {
            let done = runtime::spawn(async move { host.kick(&user_id).await.map(|_| ()) });
            self.report(done, cx);
        }
        self.send_activity();
        cx.notify();
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(Joining::Joined { guest, .. }) = self.joining.take() {
            let done = runtime::spawn(async move { guest.leave().await });
            self.report(done, cx);
        }
        cx.notify();
    }

    /// Declines an invite: the host's "Invited" mark goes too.
    pub fn dismiss_invite(&mut self, lobby_id: &str, cx: &mut Context<Self>) {
        self.invites.retain(|(l, _)| l.id != lobby_id);
        self.fresh.retain(|l| l != lobby_id);
        let id = lobby_id.to_owned();
        let done = runtime::spawn(async move {
            match riven_play::lobby::leave(&id).await {
                // The host closed the world meanwhile; there is nothing left to decline.
                Err(PlayError::NotFound(_)) => Ok(()),
                other => other,
            }
        });
        self.report(done, cx);
        cx.notify();
    }

    /// Shows the error of background play work, if it fails.
    fn report(
        &self,
        done: tokio::sync::oneshot::Receiver<Result<(), PlayError>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            if let Ok(Err(e)) = done.await {
                let _ = this.update(cx, |_, cx| {
                    moonglass::toast::show(ToastKind::Error, problem::play_error(&e), cx)
                });
            }
        })
        .detach();
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        self.stop_hosting(cx);
        self.leave(cx);
        self.invites.clear();
        self.status = Status::SignedOut;
        self.friends = None;
        self.nicks = None;
        self.taken.clear();
        self.connected = false;
        self.connection = None;
        cx.notify();
    }

    /// Runs a friends action, then reads the list again.
    fn act<F, Fut>(&mut self, work: F, cx: &mut Context<Self>)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), PlayError>> + Send + 'static,
    {
        let done = runtime::spawn(async move { work().await });
        cx.spawn(async move |this, cx| {
            let result = done.await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = result {
                    s.error = Some(problem::play_error(&e).into());
                }
                s.refresh(cx);
            });
        })
        .detach();
    }

    pub fn accept(&mut self, user_id: String, cx: &mut Context<Self>) {
        self.act(move || async move { friends::accept(&user_id).await }, cx);
    }

    pub fn remove(&mut self, user_id: String, cx: &mut Context<Self>) {
        self.act(move || async move { friends::remove(&user_id).await }, cx);
    }
}

/// The friends in this player's world, as far as the friends list knows them.
pub fn guests(st: &PlayState) -> Vec<PlayUser> {
    let Some(hosting) = &st.hosting else {
        return Vec::new();
    };
    hosting
        .joined
        .iter()
        .filter_map(|id| friend_user(st, id))
        .collect()
}

pub fn friend_user(st: &PlayState, id: &str) -> Option<PlayUser> {
    st.friends
        .as_ref()?
        .friends
        .iter()
        .find(|f| f.user.id == id)
        .map(|f| f.user.clone())
}

pub fn confirm_kick(id: String, name: String, window: &mut Window, cx: &mut App) {
    dialog::confirm(
        t!("friends.kick_title", name = name),
        t!("friends.kick_body"),
        t!("friends.kick"),
        move |_, cx| {
            let id = id.clone();
            PlayState::global(cx).update(cx, |s, cx| s.kick(id, cx));
        },
        window,
        cx,
    )
}

pub fn confirm_remove(id: String, name: String, window: &mut Window, cx: &mut App) {
    dialog::confirm(
        t!("friends.remove_title", name = name),
        t!("friends.remove_body"),
        t!("friends.remove"),
        move |_, cx| {
            let id = id.clone();
            PlayState::global(cx).update(cx, |s, cx| s.remove(id, cx));
        },
        window,
        cx,
    )
}
