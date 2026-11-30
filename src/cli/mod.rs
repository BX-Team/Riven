mod author;
mod complete;
mod help;
mod import;
mod output;
mod project;
mod release;
mod sync;
mod test;
mod upgrade;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{FromArgMatches as _, Parser, Subcommand, ValueEnum};
use riven_format::{LoaderKind, Side};

pub use complete::answer as answer_completion;
use output::Output;

#[derive(Parser)]
#[command(
    name = "riven",
    version,
    about = "Riven Launcher — Minecraft launcher and modpack toolkit"
)]
struct Cli {
    /// Print machine-readable JSON to stdout.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create `riven.json` in the current directory.
    Init {
        /// Minecraft version (default: latest release).
        #[arg(long)]
        mc: Option<String>,
        /// Mod loader, optionally with a version: `neoforge`, `fabric@0.16.10`.
        #[arg(long, default_value = "fabric")]
        loader: String,
    },
    /// Add content and its dependencies.
    Add {
        /// Modrinth slug, id, search query or URL; a GitHub repo or release URL; a file URL; a local file. Several at once are fine.
        #[arg(required = true)]
        queries: Vec<String>,
        /// Where `query` points (default: guessed from it).
        #[arg(long, value_enum)]
        source: Option<SourceArg>,
        /// GitHub asset name pattern, `*` matching the version: `mymod-neoforge-*.jar`.
        #[arg(long)]
        asset: Option<String>,
        #[arg(long, value_enum)]
        side: Option<SideArg>,
        #[arg(long, add = complete::groups())]
        group: Option<String>,
        /// Keep this version on `riven update`.
        #[arg(long)]
        pin: bool,
        /// Take the newest beta or alpha too, not only the newest release.
        #[arg(long)]
        beta: bool,
    },
    /// Search Modrinth for content that fits the pack.
    Search {
        query: String,
        #[arg(long, value_enum, default_value = "mod")]
        kind: SearchKind,
        #[arg(long, default_value_t = 10)]
        limit: u32,
    },
    /// Add (or with `--remove` take out) tab completion in the PowerShell profiles.
    #[command(hide = true)]
    PowershellProfile {
        #[arg(long)]
        remove: bool,
    },
    /// Remove an entry and the dependencies only it needed.
    Remove {
        #[arg(add = complete::entries())]
        id: String,
        #[arg(long)]
        keep_deps: bool,
    },
    /// Update entries (all `follow` ones by default) to their newest versions.
    Update {
        #[arg(add = complete::entries())]
        ids: Vec<String>,
        /// Show the changes without writing `riven.json`.
        #[arg(long)]
        dry_run: bool,
        /// Point a URL entry at a new file.
        #[arg(long)]
        url: Option<String>,
    },
    /// Keep an entry at its current version.
    Pin {
        #[arg(add = complete::entries())]
        id: String,
    },
    /// Let `riven update` move an entry again.
    Unpin {
        #[arg(add = complete::entries())]
        id: String,
    },
    /// Set where an entry is installed.
    Side {
        #[arg(add = complete::entries())]
        id: String,
        #[arg(value_enum)]
        side: SideArg,
    },
    /// Manage optional groups.
    #[command(subcommand)]
    Group(GroupCommand),
    /// List the pack's content.
    List {
        /// Show explicit entries with what they require.
        #[arg(long)]
        tree: bool,
        /// Only entries with a newer compatible version.
        #[arg(long)]
        outdated: bool,
    },
    /// Show what requires an entry.
    Why {
        #[arg(add = complete::entries())]
        id: String,
    },
    /// Check dependencies, conflicts and loader mismatches.
    Check,
    /// Create `riven.json` from an existing modpack archive.
    Import {
        #[arg(value_enum)]
        format: ImportFormat,
        /// Path or URL of the archive or pack.
        source: String,
    },
    /// Move the pack to another Minecraft version, with its loader and content.
    Migrate {
        /// Minecraft version (default: latest release).
        minecraft: Option<String>,
        /// Accept every suggested change without asking.
        #[arg(long, short)]
        yes: bool,
    },
    /// Build the pack as it is and play it in its test instance of the launcher.
    Test {
        /// Instead of playing, copy configs the test instance changed back into `overrides/`.
        #[arg(long)]
        pull: bool,
        /// With `--pull`, also take config files the game created.
        #[arg(long, requires = "pull")]
        new: bool,
    },
    /// Bump the pack version.
    Bump {
        /// `major`, `minor`, `patch` or an explicit version.
        #[arg(default_value = "patch")]
        to: String,
    },
    /// Create the signing key for this pack, or show the existing one.
    Keygen,
    /// Install or update a pack into a game directory.
    Install(InstallArgs),
    /// Show what is installed in a game directory and whether an update is out.
    Status {
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Remove files from the store that no launcher instance uses.
    Gc {
        /// Game directories installed with `riven install` whose files to keep too.
        #[arg(long)]
        dir: Vec<PathBuf>,
        /// Only report what would be removed.
        #[arg(long)]
        dry_run: bool,
    },
    /// Manage keys pinned for installed packs.
    #[command(subcommand)]
    Trust(TrustCommand),
    /// Build the current version into `dist/` and point a channel at it.
    Build {
        #[arg(long, default_value = "stable")]
        channel: String,
        #[arg(long, default_value = "dist")]
        out: PathBuf,
        /// Build without a signature.
        #[arg(long)]
        unsigned: bool,
        /// What changed, for players; shown by launchers when they update.
        #[arg(long)]
        notes: Option<String>,
    },
    /// Point a channel at an already built release; also how to roll back.
    Publish {
        channel: String,
        version: String,
        #[arg(long, default_value = "dist")]
        out: PathBuf,
    },
    /// Commit `dist/` to a branch served by GitHub Pages and push it.
    Deploy {
        #[arg(long, default_value = "dist")]
        out: PathBuf,
        #[arg(long, default_value = "gh-pages")]
        branch: String,
        #[arg(long, default_value = "origin")]
        remote: String,
        /// Only commit to the local branch.
        #[arg(long)]
        no_push: bool,
    },
    /// Export the pack for other launchers.
    Export {
        #[arg(value_enum)]
        format: ExportFormat,
        /// Only content for this side (Prism defaults to client).
        #[arg(long, value_enum)]
        side: Option<InstallSideArg>,
        /// Output file (default: exports/<id>-<version>.<ext>).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Update Riven itself from its GitHub releases.
    SelfUpdate {
        /// Only report whether a new version is out.
        #[arg(long)]
        check: bool,
    },
}

#[derive(clap::Args)]
pub struct InstallArgs {
    /// Pack URL, channel pointer URL, `gh:owner/repo` (optionally `#key=ed25519:…`) or a `.riven` file; default: the installed one.
    source: Option<String>,
    /// Game directory (default: the current one).
    #[arg(long)]
    dir: Option<PathBuf>,
    #[arg(long, value_enum)]
    side: Option<InstallSideArg>,
    #[arg(long)]
    channel: Option<String>,
    /// Optional groups: `shaders,+minimap,-music`.
    #[arg(long, value_delimiter = ',')]
    groups: Vec<String>,
    /// Never prompt (servers, scripts).
    #[arg(long)]
    headless: bool,
    /// Apply without asking.
    #[arg(long, short)]
    yes: bool,
}

#[derive(Subcommand)]
enum TrustCommand {
    /// Show pinned keys.
    List,
    /// Forget the key pinned for a pack URL, to accept a rotated key.
    Reset { url: String },
}

#[derive(Clone, Copy, ValueEnum)]
enum ExportFormat {
    Mrpack,
    Prism,
    /// A `.riven` archive: the release manifest plus its own files, content linked.
    Riven,
}

#[derive(Clone, Copy, ValueEnum)]
enum InstallSideArg {
    Client,
    Server,
}

impl From<InstallSideArg> for riven_format::InstallSide {
    fn from(side: InstallSideArg) -> Self {
        match side {
            InstallSideArg::Client => Self::Client,
            InstallSideArg::Server => Self::Server,
        }
    }
}

#[derive(Subcommand)]
enum GroupCommand {
    /// Define a group.
    Add {
        id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        description: Option<String>,
        /// Enabled unless the user opts out.
        #[arg(long)]
        default: bool,
    },
    /// Delete a group; its entries become unconditional.
    Rm {
        #[arg(add = complete::groups())]
        id: String,
    },
    /// Put an entry into a group, or `none` to take it out.
    Set {
        #[arg(add = complete::entries())]
        entry: String,
        #[arg(add = complete::groups_or_none())]
        group: String,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ImportFormat {
    Mrpack,
    /// A packwiz pack: its directory, `pack.toml`, or the URL of `pack.toml`.
    Packwiz,
}

#[derive(Clone, Copy, ValueEnum)]
enum SourceArg {
    Modrinth,
    Github,
    Url,
    Local,
}

#[derive(Clone, Copy, ValueEnum)]
enum SearchKind {
    Mod,
    Resourcepack,
    Shader,
    Datapack,
}

impl From<SearchKind> for riven_format::Kind {
    fn from(kind: SearchKind) -> Self {
        match kind {
            SearchKind::Mod => Self::Mod,
            SearchKind::Resourcepack => Self::ResourcePack,
            SearchKind::Shader => Self::ShaderPack,
            SearchKind::Datapack => Self::DataPack,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum SideArg {
    Client,
    Server,
    Both,
}

impl From<SideArg> for Side {
    fn from(side: SideArg) -> Self {
        match side {
            SideArg::Client => Side::Client,
            SideArg::Server => Side::Server,
            SideArg::Both => Side::Both,
        }
    }
}

fn parse_loader(raw: &str) -> anyhow::Result<(LoaderKind, Option<String>)> {
    let (name, version) = match raw.split_once('@') {
        Some((name, version)) => (name, Some(version.to_owned())),
        None => (raw, None),
    };
    let kind = match name.to_ascii_lowercase().as_str() {
        "fabric" => LoaderKind::Fabric,
        "quilt" => LoaderKind::Quilt,
        "forge" => LoaderKind::Forge,
        "neoforge" => LoaderKind::NeoForge,
        other => anyhow::bail!("unknown loader `{other}` (fabric, quilt, forge, neoforge)"),
    };
    Ok((kind, version))
}

pub fn run() -> ExitCode {
    restore_sigpipe();
    let cli = Cli::from_arg_matches(&help::command().get_matches()).unwrap_or_else(|e| e.exit());
    let out = Output::new(cli.json);
    let runtime = tokio::runtime::Runtime::new().expect("tokio runtime starts");
    match runtime.block_on(dispatch(cli.command, &out)) {
        Ok(code) => code,
        Err(e) => {
            out.error(&e);
            ExitCode::FAILURE
        }
    }
}

/// Dies quietly when stdout is a closed pipe (`riven list | head`), as other Unix tools do.
#[cfg(unix)]
fn restore_sigpipe() {
    // Rust ignores SIGPIPE, which turns every println! after the reader is gone into a panic.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}

#[cfg(not(unix))]
fn restore_sigpipe() {}

async fn dispatch(command: Command, out: &Output) -> anyhow::Result<ExitCode> {
    match command {
        Command::Init { mc, loader } => author::init(out, mc, &loader).await,
        Command::Add {
            queries,
            source,
            asset,
            side,
            group,
            pin,
            beta,
        } => {
            let options = author::AddArgs {
                source,
                asset,
                side: side.map(Into::into),
                group,
                pin,
                beta,
            };
            author::add(out, &queries, options).await
        }
        Command::Search { query, kind, limit } => {
            author::search(out, &query, kind.into(), limit).await
        }
        Command::PowershellProfile { remove } => {
            complete::powershell_profile(remove)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Remove { id, keep_deps } => author::remove(out, &id, keep_deps).await,
        Command::Update { ids, dry_run, url } => {
            author::update(out, &ids, dry_run, url.as_deref()).await
        }
        Command::Pin { id } => author::set_pinned(out, &id, true),
        Command::Unpin { id } => author::set_pinned(out, &id, false),
        Command::Side { id, side } => author::set_side(out, &id, side.into()),
        Command::Group(group) => author::group(out, group),
        Command::List { tree, outdated } => author::list(out, tree, outdated).await,
        Command::Why { id } => author::why(out, &id),
        Command::Check => author::check(out).await,
        Command::Import { format, source } => import::import(out, format, &source).await,
        Command::Migrate { minecraft, yes } => author::migrate(out, minecraft, yes).await,
        Command::Test { pull: false, .. } => test::run(out).await,
        Command::Test { pull: true, new } => test::pull(out, new),
        Command::Bump { to } => author::bump(out, &to),
        Command::Install(args) => sync::install(out, args).await,
        Command::Status { dir } => sync::status(out, dir).await,
        Command::Gc { dir, dry_run } => sync::gc(out, &dir, dry_run),
        Command::Keygen => release::keygen(out),
        Command::Trust(command) => release::trust(out, command),
        Command::Build {
            channel,
            out: dist,
            unsigned,
            notes,
        } => release::build(out, &channel, &dist, unsigned, notes.as_deref()),
        Command::Publish {
            channel,
            version,
            out: dist,
        } => release::publish(out, &channel, &version, &dist),
        Command::Deploy {
            out: dist,
            branch,
            remote,
            no_push,
        } => release::deploy(out, &dist, &branch, &remote, !no_push),
        Command::Export {
            format,
            side,
            out: path,
        } => release::export(out, format, side.map(Into::into), path).await,
        Command::SelfUpdate { check } => upgrade::self_update(out, check).await,
    }
}
