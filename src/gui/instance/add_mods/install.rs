use riven_launch::LaunchError;
use riven_launch::instances::Instances;
use riven_launch::instances::own::Workbench;
use riven_resolve::{Plan, ResolveError};
use tokio::sync::mpsc;

use super::{Job, Outcome, Queued, Replace};
use crate::gui::widgets::problem;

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

/// Installs one queued item with what it requires; each opens the instance anew, as the last one changed it.
async fn install_item(store: &Instances, id: &str, item: &Queued) -> Result<Plan, LaunchError> {
    match (&item.replace, &item.version) {
        (Some(Replace::Entry(entry)), None) => {
            let bench = Workbench::open(store, id).await?;
            let plan = bench.update(std::slice::from_ref(entry)).await?;
            bench.apply(&plan).await?;
            return Ok(plan);
        }
        (Some(Replace::Entry(entry)), Some(_)) => {
            let bench = Workbench::open(store, id).await?;
            let plan = bench.remove(entry)?;
            bench.apply(&plan).await?;
        }
        (Some(Replace::File(path)), _) => {
            // Put back if the new version cannot be had: the player's file is the only copy.
            let io = |source| LaunchError::Io {
                path: path.clone(),
                source,
            };
            let kept = std::fs::read(path).map_err(io)?;
            std::fs::remove_file(path).map_err(io)?;
            let added = add_item(store, id, item).await;
            if added.is_err() {
                let _ = std::fs::write(path, kept);
            }
            return added;
        }
        (None, _) => {}
    }
    add_item(store, id, item).await
}

async fn add_item(store: &Instances, id: &str, item: &Queued) -> Result<Plan, LaunchError> {
    let bench = Workbench::open(store, id).await?;
    let plan = match (&item.project, &item.link) {
        (Some(project), _) => bench.add_version(project, item.version.as_deref()).await?,
        (None, Some(link)) => match modrinth_slug(link) {
            Some(slug) => bench.add(&slug).await?,
            None => bench.add_url(link, item.kind).await?,
        },
        (None, None) => return Ok(Plan::default()),
    };
    bench.apply(&plan).await?;
    Ok(plan)
}

pub(super) async fn install(
    store: Instances,
    id: String,
    job: Job,
    progress: mpsc::UnboundedSender<(usize, usize, String)>,
) -> Result<Outcome, LaunchError> {
    let mut outcome = Outcome::default();
    match job {
        Job::Queue(items) => {
            let total = items.len();
            for (done, item) in items.into_iter().enumerate() {
                let _ = progress.send((done, total, item.title.clone()));
                match install_item(&store, &id, &item).await {
                    Ok(plan) => {
                        outcome.plans.push(plan);
                        outcome.done.push(item.key);
                    }
                    Err(LaunchError::Resolve(ResolveError::AlreadyPresent { .. })) => {
                        outcome.already.extend(item.project.clone());
                        outcome.done.push(item.key);
                    }
                    Err(e) if total == 1 => return Err(e),
                    Err(e) => outcome
                        .failed
                        .push((item.title, problem::content_error(&e))),
                }
            }
        }
        Job::Files(paths) => {
            let total = paths.len();
            for (done, path) in paths.into_iter().enumerate() {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let _ = progress.send((done, total, name.clone()));
                let added = async {
                    let bench = Workbench::open(&store, &id).await?;
                    let plan = bench.add_file(&path, None).await?;
                    bench.apply(&plan).await?;
                    Ok::<_, LaunchError>(plan)
                }
                .await;
                match added {
                    Ok(plan) => outcome.plans.push(plan),
                    Err(e) if total == 1 => return Err(e),
                    Err(e) => outcome.failed.push((name, problem::content_error(&e))),
                }
            }
        }
    }
    Ok(outcome)
}
