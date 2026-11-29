use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Context, SharedString};
use riven_format::{Account, WhilePlaying};
use riven_launch::LaunchError;
use riven_launch::game::{self, Progress, QuickPlay, Stage};
use riven_sync::SyncError;
use riven_sync::update::Request;
use tokio::sync::mpsc;

use super::runtime;
use super::state::AppState;
use crate::gui::widgets::dialog;
use moonglass::toast::ToastKind;

/// How many game log lines an instance keeps in memory.
const LOG_LINES: usize = 20_000;

#[derive(Debug, Clone)]
pub enum Phase {
    Working { stage: Stage, done: u64, total: u64 },
    Running { pid: u32, since: Instant },
    Finished { code: Option<i32> },
    Failed(SharedString),
}

/// A newer pack release an instance can update to.
#[derive(Debug, Clone)]
pub enum PackUpdate {
    /// From the Modrinth project or GitHub repository the instance follows.
    Upstream(riven_launch::modpack::Newer),
    /// From the channel of the instance's Riven pack.
    Channel(String),
}

impl PackUpdate {
    pub fn version(&self) -> &str {
        match self {
            PackUpdate::Upstream(newer) => &newer.number,
            PackUpdate::Channel(version) => version,
        }
    }
}

/// One launch or pack install of an instance and what it printed.
pub struct Session {
    pub phase: Phase,
    pub log: VecDeque<(bool, SharedString)>,
    /// Why the pack could not be checked, shown under the status.
    pub notice: Option<SharedString>,
    /// Why the game most likely crashed, once it exited.
    pub crash: Option<riven_launch::instances::crash::Diagnosis>,
    /// Stops the work while it has not started the game yet.
    abort: Option<runtime::Abort>,
    /// The instance's first pack install, which leaves nothing worth keeping when cancelled.
    fresh: bool,
    /// The work ends in starting the game, so cancelling it cancels a launch, not an install.
    launching: bool,
}

impl Session {
    fn new() -> Self {
        Self {
            phase: Phase::Working {
                stage: Stage::Pack,
                done: 0,
                total: 0,
            },
            log: VecDeque::new(),
            notice: None,
            crash: None,
            abort: None,
            fresh: false,
            launching: false,
        }
    }

    /// Whether the work can still be stopped: it has not begun starting the game.
    pub fn cancellable(&self) -> bool {
        matches!(&self.phase, Phase::Working { stage, .. } if *stage != Stage::Starting)
    }

    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Working { .. } | Phase::Running { .. })
    }

    fn apply(&mut self, progress: Progress) {
        match progress {
            Progress::Stage(stage) => {
                self.phase = Phase::Working {
                    stage,
                    done: 0,
                    total: 0,
                }
            }
            Progress::Amount { done, total } => {
                if let Phase::Working {
                    done: d, total: t, ..
                } = &mut self.phase
                {
                    *d = done;
                    *t = total;
                }
            }
            Progress::Offline { .. } => self.notice = Some(rust_i18n::t!("launch.offline").into()),
            Progress::KeyChanged { .. } => {
                self.notice = Some(rust_i18n::t!("launch.key_changed").into())
            }
            Progress::Installed { .. } => self.fresh = false,
            Progress::Updated { .. } | Progress::Replaced { .. } | Progress::Repaired { .. } => {}
            Progress::Started { pid, played } => {
                let now = Instant::now();
                self.phase = Phase::Running {
                    pid,
                    since: now.checked_sub(Duration::from_secs(played)).unwrap_or(now),
                }
            }
            Progress::Line { stderr, text } => {
                if self.log.len() == LOG_LINES {
                    self.log.pop_front();
                }
                self.log.push_back((stderr, text.into()));
            }
            Progress::Exited { code, crash, .. } => {
                self.phase = Phase::Finished { code };
                self.crash = crash.map(|d| *d);
            }
        }
    }
}

impl AppState {
    /// Starts `job` on tokio and folds its progress into the instance's session.
    fn run_session<F, Fut>(
        &mut self,
        id: &str,
        (fresh, launching): (bool, bool),
        job: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce(mpsc::UnboundedSender<Progress>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), LaunchError>>,
    {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (done, abort) = runtime::pinned_abortable(move || job(tx));
        let mut session = Session::new();
        session.abort = Some(abort);
        session.fresh = fresh;
        session.launching = launching;
        self.sessions.insert(id.to_owned(), session);
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            while let Some(first) = rx.recv().await {
                let mut batch = vec![first];
                while let Ok(more) = rx.try_recv() {
                    batch.push(more);
                }
                let alive = this.update(cx, |s, cx| {
                    if let Some(session) = s.sessions.get_mut(&id) {
                        let exited = batch.iter().any(|p| matches!(p, Progress::Exited { .. }));
                        if session.launching {
                            for p in &batch {
                                match p {
                                    Progress::Started { .. } => s.game_started(cx),
                                    Progress::Exited { code, crash, .. } => {
                                        s.game_exited(crash.is_some() || game::crashed(*code), cx)
                                    }
                                    _ => {}
                                }
                            }
                        }
                        let Some(session) = s.sessions.get_mut(&id) else {
                            return;
                        };
                        let key_changed = batch.iter().find_map(|p| match p {
                            Progress::KeyChanged { url } => Some(url.clone()),
                            _ => None,
                        });
                        let mut news = Vec::new();
                        for p in batch {
                            news.extend(match &p {
                                Progress::Installed { version } => {
                                    Some(rust_i18n::t!("launch.installed", version = version))
                                }
                                Progress::Updated { version } => {
                                    Some(rust_i18n::t!("launch.updated", version = version))
                                }
                                Progress::Replaced { names } => {
                                    Some(rust_i18n::t!("launch.replaced", names = names.join(", ")))
                                }
                                Progress::Repaired { files: 0 } => {
                                    Some(rust_i18n::t!("launch.repaired_none"))
                                }
                                Progress::Repaired { files } => {
                                    Some(rust_i18n::t!("launch.repaired", n = files))
                                }
                                _ => None,
                            });
                            session.apply(p);
                        }
                        let changed = !news.is_empty();
                        for text in news {
                            moonglass::toast::show(ToastKind::Info, text.to_string(), cx);
                        }
                        if exited {
                            s.reload_instances(cx);
                        }
                        if changed {
                            *s.revisions.entry(id.clone()).or_default() += 1;
                        }
                        if let Some(url) = key_changed {
                            s.ask_new_key(&id, url, cx);
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
            let Ok(result) = done.await else {
                let _ = this.update(cx, |s, cx| s.cancelled(&id, cx));
                return;
            };
            let _ = this.update(cx, |s, cx| {
                if let Err(LaunchError::Sync(SyncError::KeyChanged(url))) = &result {
                    s.ask_new_key(&id, url.clone(), cx);
                }
                if let Some(session) = s.sessions.get_mut(&id) {
                    session.abort = None;
                    match result {
                        Err(e) => {
                            tracing::error!("{e}");
                            session.phase = Phase::Failed(e.to_string().into());
                        }
                        Ok(()) if session.busy() => session.phase = Phase::Finished { code: None },
                        Ok(()) => {}
                    }
                }
                *s.revisions.entry(id.clone()).or_default() += 1;
                s.reload_instances(cx);
                s.check_modpack(&id, cx);
            });
        })
        .detach();
        self.tick(cx);
        cx.notify();
    }

    /// Asks whether the pack's new signing key is the author's; on yes forgets the old one and updates.
    fn ask_new_key(&mut self, id: &str, url: String, cx: &mut Context<Self>) {
        let name = self
            .instance(id)
            .map_or_else(|| id.to_owned(), |i| i.name.clone());
        let id = id.to_owned();
        dialog::confirm(
            rust_i18n::t!("trust.changed_title"),
            rust_i18n::t!("trust.changed_body", name = name),
            rust_i18n::t!("trust.accept"),
            move |_, cx| {
                let forgotten = riven_sync::trust::forget(&url);
                AppState::global(cx).update(cx, |s, cx| match forgotten {
                    Err(e) => moonglass::toast::show(ToastKind::Error, e.to_string(), cx),
                    Ok(_) if s.sessions.get(&id).is_some_and(Session::busy) => {
                        moonglass::toast::show(
                            ToastKind::Info,
                            rust_i18n::t!("trust.next_launch"),
                            cx,
                        )
                    }
                    Ok(_) => s.install_pack(&id, Request::default(), cx),
                });
            },
            cx,
        );
    }

    /// Stops an install or a launch that has not started the game yet.
    pub fn cancel(&mut self, id: &str) {
        if let Some(session) = self.sessions.get(id).filter(|s| s.cancellable())
            && let Some(abort) = &session.abort
        {
            abort.abort();
        }
    }

    fn cancelled(&mut self, id: &str, cx: &mut Context<Self>) {
        let fresh = self.sessions.get(id).is_some_and(|s| s.fresh);
        let mut launching = false;
        if let Some(session) = self.sessions.get_mut(id) {
            session.abort = None;
            session.phase = Phase::Finished { code: None };
            launching = session.launching;
        }
        let name = self
            .instance(id)
            .map_or_else(|| id.to_owned(), |i| i.name.clone());
        let text = if launching {
            rust_i18n::t!("launch.cancelled_launch", name = name)
        } else {
            rust_i18n::t!("launch.cancelled_install", name = name)
        };
        moonglass::toast::show(ToastKind::Info, text.to_string(), cx);
        if fresh {
            self.delete_instance(id, cx);
            return;
        }
        *self.revisions.entry(id.to_owned()).or_default() += 1;
        self.reload_instances(cx);
        cx.notify();
    }

    /// Repaints once a second while a game runs, for the play time in the launch bar.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let more = this.update(cx, |s, cx| {
                    let busy = s.sessions.values().any(Session::busy);
                    if busy {
                        cx.notify();
                    } else {
                        s.ticking = false;
                    }
                    busy
                });
                if !matches!(more, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Starts an instance; `skip_update` plays the installed pack release even when a newer one is out.
    pub fn play(
        &mut self,
        id: &str,
        account: Account,
        quick_play: Option<QuickPlay>,
        skip_update: bool,
        cx: &mut Context<Self>,
    ) {
        if self.sessions.get(id).is_some_and(Session::busy) {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let defaults = self.settings.launch.clone();
        let agent_on = self.agent_on();
        let backup_worlds = self.backup_worlds();
        let instance = id.to_owned();
        self.run_session(
            id,
            (false, true),
            move |tx| async move {
                let start = game::Start {
                    quick_play,
                    agent: agent(agent_on, &account).await,
                    skip_update,
                    backup_worlds,
                };
                game::play(&store, &instance, &account, &defaults, start, move |p| {
                    let _ = tx.send(p);
                })
                .await
            },
            cx,
        );
    }

    /// Installs the newer pack release found for an instance, then starts it.
    pub fn update_and_play(
        &mut self,
        id: &str,
        account: Account,
        quick_play: Option<QuickPlay>,
        cx: &mut Context<Self>,
    ) {
        let upstream = match self.pack_updates.get(id) {
            Some(PackUpdate::Upstream(newer)) => newer.clone(),
            _ => return self.play(id, account, quick_play, false, cx),
        };
        if self.sessions.get(id).is_some_and(Session::busy) {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        self.pack_updates.remove(id);
        let defaults = self.settings.launch.clone();
        let agent_on = self.agent_on();
        let backup_worlds = self.backup_worlds();
        let instance = id.to_owned();
        self.run_session(
            id,
            (false, true),
            move |tx| async move {
                let report = tx.clone();
                riven_launch::modpack::update(
                    &store,
                    &instance,
                    upstream,
                    backup_worlds,
                    move |p| {
                        let _ = report.send(p);
                    },
                )
                .await?;
                let start = game::Start {
                    quick_play,
                    agent: agent(agent_on, &account).await,
                    skip_update: true,
                    backup_worlds,
                };
                game::play(&store, &instance, &account, &defaults, start, move |p| {
                    let _ = tx.send(p);
                })
                .await
            },
            cx,
        );
    }

    /// How many copies of each world a pack update keeps, when the settings ask for them.
    fn backup_worlds(&self) -> Option<usize> {
        let s = &self.settings;
        s.backup_worlds.then_some(s.backup_copies as usize)
    }

    /// Minimizes the launcher when a game it started is up, as the settings ask.
    fn game_started(&self, cx: &mut Context<Self>) {
        if self.settings.while_playing != WhilePlaying::Keep {
            self.show_window(false, cx);
        }
    }

    /// Brings the launcher back after a crash, so its report is in sight, or after any exit when asked.
    fn game_exited(&self, crashed: bool, cx: &mut Context<Self>) {
        if crashed || self.settings.while_playing == WhilePlaying::MinimizeUntilExit {
            self.show_window(true, cx);
        }
    }

    fn show_window(&self, visible: bool, cx: &mut Context<Self>) {
        let Some(handle) = self.main_window else {
            return;
        };
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| {
                if visible {
                    window.activate_window();
                } else {
                    window.minimize_window();
                }
            });
        });
    }

    /// Whether the game gets Riven's agent, and whether with skins: it serves BX ID, so it is off with it.
    fn agent_on(&self) -> (bool, bool) {
        let bxid = !self.settings.bxid_off;
        (bxid, bxid && !self.settings.skins_agent_off)
    }

    /// Picks up the games an earlier launcher started that still run.
    pub fn adopt_running(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let ids: Vec<String> = self.instances.iter().map(|(id, _)| id.clone()).collect();
        for id in ids {
            let Some(running) = game::running(&store, &id) else {
                continue;
            };
            let store = store.clone();
            let defaults = self.settings.launch.clone();
            let instance = id.clone();
            self.run_session(
                &id,
                (false, false),
                move |tx| async move {
                    game::watch(&store, &instance, running, &defaults, move |p| {
                        let _ = tx.send(p);
                    })
                    .await
                },
                cx,
            );
        }
        self.reload_instances(cx);
    }

    /// Installs a pack into a just-created instance.
    pub fn install_pack(&mut self, id: &str, request: Request, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let fresh = !riven_launch::instances::own::from_pack(&store.game_dir(id));
        let backup_worlds = self.backup_worlds();
        let instance = id.to_owned();
        self.run_session(
            id,
            (fresh, false),
            move |tx| async move {
                game::install_pack(&store, &instance, request, backup_worlds, move |p| {
                    let _ = tx.send(p);
                })
                .await
            },
            cx,
        );
    }

    /// Checks an instance's pack files and puts back what went missing or changed.
    pub fn repair_pack(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.sessions.get(id).is_some_and(Session::busy) {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let backup_worlds = self.backup_worlds();
        let instance = id.to_owned();
        self.run_session(
            id,
            (false, false),
            move |tx| async move {
                game::repair_pack(&store, &instance, backup_worlds, move |p| {
                    let _ = tx.send(p);
                })
                .await
            },
            cx,
        );
    }

    /// Installs a pack release into an instance, then starts it: the developer's test run.
    pub fn install_and_play(
        &mut self,
        id: &str,
        request: Request,
        account: Account,
        cx: &mut Context<Self>,
    ) {
        if self.sessions.get(id).is_some_and(Session::busy) {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let defaults = self.settings.launch.clone();
        let agent_on = self.agent_on();
        let backup_worlds = self.backup_worlds();
        let fresh = !riven_launch::instances::own::from_pack(&store.game_dir(id));
        let instance = id.to_owned();
        self.run_session(
            id,
            (fresh, true),
            move |tx| async move {
                let report = tx.clone();
                game::install_pack(&store, &instance, request, backup_worlds, move |p| {
                    let _ = report.send(p);
                })
                .await?;
                let start = game::Start {
                    agent: agent(agent_on, &account).await,
                    skip_update: true,
                    ..game::Start::default()
                };
                game::play(&store, &instance, &account, &defaults, start, move |p| {
                    let _ = tx.send(p);
                })
                .await
            },
            cx,
        );
    }

    /// Looks for newer releases of every instance's pack.
    pub fn check_modpacks(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.instances.iter().map(|(id, _)| id.clone()).collect();
        for id in ids {
            self.check_modpack(&id, cx);
        }
    }

    /// Looks for a newer release of an instance's pack: on the Modrinth project or GitHub
    /// repository it follows, or on its Riven pack's channel.
    pub fn check_modpack(&mut self, id: &str, cx: &mut Context<Self>) {
        let (Some(instance), Some(store)) = (self.instance(id).cloned(), self.store.clone()) else {
            self.pack_updates.remove(id);
            return;
        };
        if !riven_launch::modpack::follows(&instance) && !self.packs.contains_key(id) {
            self.pack_updates.remove(id);
            return;
        }
        let instance_id = id.to_owned();
        let found = runtime::spawn(async move {
            if riven_launch::modpack::follows(&instance) {
                let newer = riven_launch::modpack::newer(&instance).await?;
                Ok(newer.map(PackUpdate::Upstream))
            } else {
                let version = game::pack_update(&store, &instance_id).await?;
                Ok::<_, LaunchError>(version.map(PackUpdate::Channel))
            }
        });
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let found = match found.await {
                Ok(Ok(found)) => found,
                Ok(Err(e)) => {
                    tracing::warn!("cannot check {id} for updates: {e}");
                    return;
                }
                Err(_) => return,
            };
            let _ = this.update(cx, |s, cx| {
                match found {
                    Some(update) => s.pack_updates.insert(id, update),
                    None => s.pack_updates.remove(&id),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Installs the newer release found for an instance's pack.
    pub fn update_pack(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.sessions.get(id).is_some_and(Session::busy) {
            return;
        }
        let (Some(store), Some(update)) = (self.store.clone(), self.pack_updates.remove(id)) else {
            return;
        };
        let newer = match update {
            PackUpdate::Channel(_) => return self.install_pack(id, Request::default(), cx),
            PackUpdate::Upstream(newer) => newer,
        };
        let backup_worlds = self.backup_worlds();
        let instance = id.to_owned();
        self.run_session(
            id,
            (false, false),
            move |tx| async move {
                riven_launch::modpack::update(&store, &instance, newer, backup_worlds, move |p| {
                    let _ = tx.send(p);
                })
                .await
            },
            cx,
        );
    }

    pub fn stop(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(Phase::Running { pid, .. }) = self.sessions.get(id).map(|s| &s.phase) else {
            return;
        };
        let pid = *pid;
        cx.background_spawn(async move {
            if let Err(e) = game::stop(pid) {
                tracing::warn!("{e}");
            }
        })
        .detach();
    }
}

/// Riven's agent for this launch; when the skins service cannot be reached, it comes without skins.
async fn agent(
    (on, skins): (bool, bool),
    account: &Account,
) -> Option<riven_launch::game::agent::Agent> {
    if !on {
        return None;
    }
    let offline =
        (account.kind == riven_format::AccountKind::Offline).then_some(account.name.as_str());
    let skins = match skins {
        true => riven_play::skins::agent(offline)
            .await
            .inspect_err(|e| tracing::warn!("starting without BX ID skins: {e}"))
            .ok(),
        false => None,
    };
    Some(riven_launch::game::agent::Agent { skins })
}
