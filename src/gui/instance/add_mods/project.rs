use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, Styled as _, WeakEntity, Window, div, px,
};
use rust_i18n::t;

use super::{
    ALREADY, AddMods, Host, Job, Outcome, PROJECT_KINDS, SIDES, install::plan_for_project,
    side_label,
};
use crate::gui::dev::{DevView, kind_label};
use moonglass::{Dropdown, MenuItem, Switch, Tabs, h_flex};

impl AddMods {
    /// Adds to the pack project one query at a time, each planned against what the last one wrote.
    pub(super) fn run_project(
        &mut self,
        job: Job,
        key: String,
        view: WeakEntity<DevView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let queries: Vec<(String, String)> = match job {
            Job::Projects(projects) => projects,
            Job::Link(link) => vec![(link.clone(), link)],
            Job::Files(paths) => paths
                .into_iter()
                .map(|p| {
                    let shown = p.file_name().map_or_else(
                        || p.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    (p.display().to_string(), shown)
                })
                .collect(),
        };
        self.installing = Some(key);
        self.status = None;
        self.problems.clear();
        cx.notify();
        let options = self.options.clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut outcome = Outcome::default();
            let total = queries.len();
            for (done, (query, title)) in queries.into_iter().enumerate() {
                let alive = this.update(cx, |this, cx| {
                    this.progress = Some((done, total, title.clone()));
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
                match plan_for_project(&view, query.clone(), &options, cx).await {
                    Ok(plan) => {
                        let _ = view.update(cx, |view, cx| view.apply_plan(&plan, cx));
                        outcome.plans.push(plan);
                    }
                    Err(e) if e == ALREADY => outcome.already.push(query),
                    Err(e) => outcome.failed.push((title, e)),
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.installing = None;
                this.progress = None;
                if total == 1
                    && let Some((_, e)) = outcome.failed.first()
                {
                    this.status = Some((true, e.clone().into()));
                } else {
                    this.finish(outcome, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The developer section's kinds of content and how they are added.
    pub(super) fn render_project_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Host::Project(dev) = &self.host else {
            return None;
        };
        let groups: Vec<MenuItem> = dev
            .upgrade()
            .and_then(|v| v.read(cx).workspace())
            .map(|ws| ws.project.groups)
            .unwrap_or_default()
            .into_iter()
            .map(|g| MenuItem::new(g.id, g.name))
            .collect();
        let view = cx.entity().downgrade();
        let kinds = Tabs::new(
            "add-kind",
            PROJECT_KINDS.iter().map(|k| kind_label(*k)).collect(),
            PROJECT_KINDS
                .iter()
                .position(|k| *k == self.kind)
                .unwrap_or(0),
            {
                let view = view.clone();
                move |ix, window, cx| {
                    let _ =
                        view.update(cx, |this, cx| this.set_kind(PROJECT_KINDS[ix], window, cx));
                }
            },
        );
        let sides = SIDES
            .iter()
            .enumerate()
            .map(|(i, s)| MenuItem::new(i.to_string(), side_label(*s)))
            .collect();
        let side = SIDES
            .iter()
            .position(|s| *s == self.options.side)
            .unwrap_or(0);
        let pick_side = view.clone();
        let pick_group = view.clone();
        let betas = view.clone();
        let has_groups = !groups.is_empty();
        let groups: Vec<MenuItem> = std::iter::once(MenuItem::new("", t!("dev.no_group")))
            .chain(groups)
            .collect();
        Some(
            h_flex()
                .gap(px(10.))
                .flex_wrap()
                .child(kinds)
                .child(div().flex_1())
                .child(
                    Dropdown::new(
                        "add-side",
                        sides,
                        Some(side.to_string().into()),
                        move |v, _, cx| {
                            let _ = pick_side.update(cx, |this, cx| {
                                this.options.side = SIDES[v.parse().unwrap_or(0)];
                                cx.notify();
                            });
                        },
                    )
                    .width(px(170.)),
                )
                .when(has_groups, |row| {
                    row.child(
                        Dropdown::new(
                            "add-group",
                            groups,
                            Some(self.options.group.clone().unwrap_or_default().into()),
                            move |v, _, cx| {
                                let _ = pick_group.update(cx, |this, cx| {
                                    this.options.group = (!v.is_empty()).then(|| v.to_string());
                                    cx.notify();
                                });
                            },
                        )
                        .width(px(150.)),
                    )
                })
                .child(
                    Switch::new("add-betas", self.options.betas)
                        .label(t!("dev.betas").to_string())
                        .on_change(move |on, _, cx| {
                            let _ = betas.update(cx, |this, cx| {
                                this.options.betas = on;
                                cx.notify();
                            });
                        }),
                )
                .into_any_element(),
        )
    }
}
