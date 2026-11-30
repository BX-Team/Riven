use std::process::ExitCode;

use anyhow::{Context as _, bail};
use console::style;
use riven_build::author::pull;
use riven_build::release::ship;
use riven_format::InstallSide;
use riven_launch::game::{self, Progress, Stage};
use riven_launch::instances::Instances;
use riven_sync::update::Request;
use serde_json::json;

use super::output::{Output, plural};
use super::project::Workspace;

/// The test instance of a pack; ids made from names never contain `_`, so it cannot clash with one.
fn test_id(pack: &str) -> String {
    format!("_dev-{pack}")
}

fn instances() -> anyhow::Result<Instances> {
    Instances::default_location().context("cannot locate the launcher's instances")
}

fn stage_label(stage: Stage) -> &'static str {
    match stage {
        Stage::SignIn => "Signing in",
        Stage::Pack => "Checking the pack",
        Stage::Convert => "Converting the modpack",
        Stage::Backup => "Backing up worlds",
        Stage::PackDownload => "Downloading pack files",
        Stage::PackInstall => "Installing pack files",
        Stage::Metadata => "Reading game metadata",
        Stage::Java => "Preparing Java",
        Stage::Game => "Downloading the game",
        Stage::Loader => "Installing the loader",
        Stage::Starting => "Starting the game",
    }
}

/// Builds the project as it is now, installs it into its test instance and plays it until the game exits.
pub async fn run(out: &Output) -> anyhow::Result<ExitCode> {
    let ws = Workspace::find()?;
    let store = instances()?;
    let settings = riven_launch::load_settings()?;
    let accounts = riven_launch::accounts::load()?;
    let account = settings
        .selected_account
        .as_ref()
        .and_then(|id| accounts.accounts.iter().find(|a| &a.id == id))
        .or_else(|| accounts.accounts.first())
        .cloned()
        .context("no account: add one in the launcher first")?;

    let spinner = out.spinner("Building the pack");
    let archive = ship::test_archive(&ws)?;
    let id = test_id(&ws.project.id);
    store.ensure(
        &id,
        &format!("{} · test", ws.project.name),
        &ws.project.minecraft,
        Some(ws.project.loader.clone()),
    )?;
    let backup_worlds = settings
        .backup_worlds
        .then_some(settings.backup_copies as usize);
    let request = Request {
        source: Some(archive.display().to_string()),
        side: Some(InstallSide::Client),
        ..Request::default()
    };
    let bar = spinner.clone();
    game::install_pack(&store, &id, request, backup_worlds, move |p| {
        if let Progress::Stage(stage) = p {
            bar.set_message(stage_label(stage));
        }
    })
    .await?;

    let start = game::Start {
        skip_update: true,
        ..game::Start::default()
    };
    let bar = spinner.clone();
    let json = out.is_json();
    let exit = std::sync::Arc::new(std::sync::Mutex::new(None));
    let exited = exit.clone();
    game::play(
        &store,
        &id,
        &account,
        &settings.launch,
        start,
        move |p| match p {
            Progress::Stage(stage) => bar.set_message(stage_label(stage)),
            Progress::Started { .. } => bar.finish_and_clear(),
            Progress::Line { text, .. } if !json => println!("{text}"),
            Progress::Exited { code, crash, .. } => {
                let crash = crash
                    .and_then(|d| d.source)
                    .map(|p| p.display().to_string());
                *exited.lock().expect("not poisoned") = Some((code, crash));
            }
            _ => {}
        },
    )
    .await?;
    spinner.finish_and_clear();

    let (code, crash) = exit
        .lock()
        .expect("not poisoned")
        .take()
        .unwrap_or_default();
    let ok = code == Some(0);
    out.emit(
        json!({ "instance": id, "code": code, "crash": crash }),
        || match (ok, &crash) {
            (true, _) => out.success("The game exited normally"),
            (false, Some(report)) => out.warn(&format!("The game crashed, see {report}")),
            (false, None) => out.warn(&format!(
                "The game exited with code {}",
                code.map_or("unknown".into(), |c| c.to_string())
            )),
        },
    );
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Copies the configs the test instance changed back into `overrides/`; `new` takes the ones it created too.
pub fn pull(out: &Output, new: bool) -> anyhow::Result<ExitCode> {
    let ws = Workspace::find()?;
    let store = instances()?;
    let id = test_id(&ws.project.id);
    if store.load(&id).is_err() {
        bail!("no test instance yet: run `riven test` first");
    }
    let found = pull::drift(&ws, &store.game_dir(&id))?;
    let (picked, left): (Vec<_>, Vec<_>) = found.into_iter().partition(|d| new || !d.new);
    let taken = pull::take(&ws, &store.game_dir(&id), &picked)?;
    out.emit(
        json!({
            "taken": picked.iter().map(|d| format!("{}/{}", d.scope.dir(), d.path)).collect::<Vec<_>>(),
            "new": left.iter().map(|d| d.path.to_string()).collect::<Vec<_>>(),
        }),
        || {
            for d in &picked {
                eprintln!("  {} overrides/{}/{}", style("~").yellow(), d.scope.dir(), d.path);
            }
            if taken == 0 && left.is_empty() {
                out.success("The test instance changed no configs");
            } else if taken > 0 {
                out.success(&format!("Took {}", plural(taken, "file", "files")));
            }
            if !left.is_empty() {
                for d in &left {
                    eprintln!("  {} {}", style("?").dim(), d.path);
                }
                out.note(&format!(
                    "{} the game created, left out; `--new` takes them too",
                    plural(left.len(), "file", "files")
                ));
            }
        },
    );
    Ok(ExitCode::SUCCESS)
}
