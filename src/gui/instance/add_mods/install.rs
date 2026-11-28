use gpui::WeakEntity;
use riven_build::author::{self, AddRequest, AuthorError};
use riven_format::Kind;
use riven_launch::LaunchError;
use riven_launch::instances::Instances;
use riven_launch::instances::own::Workbench;
use riven_resolve::{Plan, ResolveError};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::{ALREADY, Job, Options, Outcome};
use crate::gui::common::runtime;
use crate::gui::dev::DevView;

/// The project slug of a Modrinth project or version page.
fn modrinth_slug(link: &str) -> Option<String> {
    let url = url::Url::parse(link).ok()?;
    if !url.host_str()?.ends_with("modrinth.com") {
        return None;
    }
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    match segments.as_slice() {
        [_, slug] | [_, slug, "version", ..] => Some((*slug).to_owned()),
        _ => None,
    }
}

/// Installs one Modrinth project with its dependencies.
async fn install_project(store: &Instances, id: &str, project: &str) -> Result<Plan, LaunchError> {
    let bench = Workbench::open(store, id).await?;
    let plan = bench.add(project).await?;
    bench.apply(&plan).await?;
    Ok(plan)
}

pub(super) async fn install(
    store: Instances,
    id: String,
    kind: Kind,
    job: Job,
    progress: mpsc::UnboundedSender<(usize, usize, String)>,
) -> Result<Outcome, LaunchError> {
    let mut outcome = Outcome::default();
    match job {
        Job::Projects(projects) => {
            let total = projects.len();
            for (done, (project, title)) in projects.into_iter().enumerate() {
                let _ = progress.send((done, total, title.clone()));
                match install_project(&store, &id, &project).await {
                    Ok(plan) => outcome.plans.push(plan),
                    Err(LaunchError::Resolve(ResolveError::AlreadyPresent { .. })) => {
                        outcome.already.push(project)
                    }
                    Err(e) if total == 1 => return Err(e),
                    Err(e) => outcome.failed.push((title, e.to_string())),
                }
            }
        }
        Job::Link(link) => {
            let bench = Workbench::open(&store, &id).await?;
            let plan = match modrinth_slug(&link) {
                Some(slug) => bench.add(&slug).await?,
                None => bench.add_url(&link, kind).await?,
            };
            bench.apply(&plan).await?;
            outcome.plans.push(plan);
        }
        Job::Files(paths) => {
            for path in paths {
                let bench = Workbench::open(&store, &id).await?;
                let plan = bench.add_file(&path, kind).await?;
                bench.apply(&plan).await?;
                outcome.plans.push(plan);
            }
        }
    }
    Ok(outcome)
}

/// The request `riven add` would make for `query` with the dialog's options.
fn request(query: String, options: &Options) -> AddRequest {
    AddRequest {
        query,
        source: None,
        asset: None,
        side: options.side,
        group: options.group.clone(),
        pin: false,
        prerelease: options.betas,
    }
}

/// What the project would add for `query`, planned against its current `riven.json`.
pub(super) async fn plan_for_project(
    view: &WeakEntity<DevView>,
    query: String,
    options: &Options,
    cx: &mut gpui::AsyncApp,
) -> Result<Plan, String> {
    let ws = view
        .read_with(cx, |view, _| view.workspace())
        .ok()
        .flatten()
        .ok_or_else(|| t!("dev.no_project").to_string())?;
    let request = request(query, options);
    runtime::spawn(async move { author::plan_add(&ws, &request).await })
        .await
        .map_err(|_| t!("launch.cancelled").to_string())?
        .map_err(|e| match e {
            AuthorError::Resolve(ResolveError::AlreadyPresent { .. }) => ALREADY.to_owned(),
            e => e.to_string(),
        })
}
