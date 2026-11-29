use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use riven_build::import::Scope;
use riven_build::release::export::{self as pack_export, Format};
use riven_build::release::{self, OverrideFile, ship::ExportKind};
use riven_format::{
    Entry, EntryFile, Hashes, Instance, Java, Kind, Loader, PackPath, Project, Reason, Release,
    Side, Source, UpdatePolicy,
};
use sha2::{Digest as _, Sha512};

use crate::instances::{Instances, own};
use crate::{LaunchError, io};

/// What a part of an instance holds, as the export lets the player pick it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// Files the pack installed, unchanged since.
    Pack,
    Mods,
    /// Configs and every other file mods keep beside the game.
    Configs,
    Options,
    Servers,
    Worlds,
    ResourcePacks,
    ShaderPacks,
    Screenshots,
}

/// Files no export carries: the game's logs and caches, and Riven's own records.
const NEVER: &[&str] = &[
    ".riven",
    "logs",
    "crash-reports",
    ".fabric",
    ".mixin.out",
    ".cache",
    "cache",
    "debug",
    "natives",
    "downloads",
    "usercache.json",
    "usernamecache.json",
    "command_history.txt",
    "servers.dat_old",
    "realms_persistence.json",
];

const OPTIONS: &[&str] = &["options.txt", "optionsof.txt", "optionsshaders.txt"];

/// A downloadable copy of a file, which an export can link instead of carrying.
#[derive(Debug, Clone)]
pub struct Link {
    pub url: String,
    pub hashes: Hashes,
    pub name: String,
    pub side: Side,
}

/// Links by sha512, from the pack's release and the player's own content.
pub type Links = HashMap<String, Link>;

/// One file of the game folder an export may carry.
#[derive(Debug, Clone)]
pub struct Item {
    pub path: PackPath,
    pub source: PathBuf,
    pub size: u64,
    pub part: Part,
    /// The world folder, for files under `saves/`.
    pub world: Option<String>,
    pub link: Option<Link>,
}

/// The files of an instance, sorted into the parts an export offers.
#[derive(Debug, Clone, Default)]
pub struct Contents {
    pub items: Vec<Item>,
    /// Files whose names no pack path allows, left out.
    pub skipped: Vec<String>,
}

impl Contents {
    /// The bytes an export of `kind` would carry for the picked files.
    pub fn carried(&self, kind: ExportKind, pick: &Pick) -> u64 {
        self.items
            .iter()
            .filter(|i| pick.takes(i))
            .filter(|i| !links(kind, i))
            .map(|i| i.size)
            .sum()
    }

    /// The bytes of `part` an export of `kind` would carry, were the part picked.
    pub fn carried_part(&self, kind: ExportKind, part: Part, pick: &Pick) -> u64 {
        self.items
            .iter()
            .filter(|i| i.part == part)
            .filter(|i| i.world.as_ref().is_none_or(|w| pick.worlds.contains(w)))
            .filter(|i| !links(kind, i))
            .map(|i| i.size)
            .sum()
    }

    /// How many picked files an export of `kind` links instead of carrying.
    pub fn linked(&self, kind: ExportKind, pick: &Pick) -> usize {
        self.items
            .iter()
            .filter(|i| pick.takes(i) && links(kind, i))
            .count()
    }

    /// The size and file count of a part on disk.
    pub fn part(&self, part: Part) -> (u64, usize) {
        self.items
            .iter()
            .filter(|i| i.part == part)
            .fold((0, 0), |(s, n), i| (s + i.size, n + 1))
    }

    /// Each world folder with its size, by name.
    pub fn worlds(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for item in &self.items {
            if let Some(world) = &item.world {
                *out.entry(world.clone()).or_default() += item.size;
            }
        }
        out
    }
}

/// What the player chose to put in an export.
#[derive(Debug, Clone, Default)]
pub struct Pick {
    pub parts: HashSet<Part>,
    /// World folders, when [`Part::Worlds`] is picked.
    pub worlds: HashSet<String>,
}

impl Pick {
    fn takes(&self, item: &Item) -> bool {
        // An instance's pack is what it is; leaving it out would export a broken pack.
        item.part == Part::Pack
            || self.parts.contains(&item.part)
                && item.world.as_ref().is_none_or(|w| self.worlds.contains(w))
    }
}

fn links(kind: ExportKind, item: &Item) -> bool {
    match (&item.link, kind) {
        (Some(_), ExportKind::Riven) => true,
        (Some(link), ExportKind::Mrpack) => pack_export::mrpack_allows(&link.url, &link.hashes),
        _ => false,
    }
}

fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Links of a pack release: its files that live at an absolute http(s) URL.
pub fn release_links(release: &Release) -> Links {
    release
        .files
        .iter()
        .filter_map(|f| {
            let url = f.urls.iter().find(|u| is_web(u))?.clone();
            let sha512 = f.hashes.sha512.clone()?;
            let link = Link {
                url,
                hashes: f.hashes.clone(),
                name: f.name.clone().unwrap_or_else(|| f.path.to_string()),
                side: f.side,
            };
            Some((sha512, link))
        })
        .collect()
}

fn own_links(game_dir: &Path) -> Links {
    own::load(game_dir)
        .map(|own| own.content)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let url = e.file.url.clone().filter(|u| is_web(u))?;
            let sha512 = e.file.hashes.sha512.clone()?;
            let link = Link {
                url,
                hashes: e.file.hashes,
                name: e.name,
                side: e.side,
            };
            Some((sha512, link))
        })
        .collect()
}

fn sha512_file(path: &Path) -> Result<String, LaunchError> {
    let mut file = std::fs::File::open(path).map_err(io(path))?;
    let mut hasher = Sha512::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(io(path))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn part_of(path: &str) -> Part {
    let top = path.split('/').next().unwrap_or(path);
    match top {
        "mods" => Part::Mods,
        "saves" => Part::Worlds,
        "resourcepacks" => Part::ResourcePacks,
        "shaderpacks" => Part::ShaderPacks,
        "screenshots" => Part::Screenshots,
        "servers.dat" => Part::Servers,
        _ if OPTIONS.contains(&top) => Part::Options,
        _ => Part::Configs,
    }
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, PathBuf, u64)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let path = format!("{rel}{name}");
        if rel.is_empty() && NEVER.contains(&name.as_str()) || name == "session.lock" {
            continue;
        }
        // Worlds being restored or set aside start with a dot.
        if rel == "saves/" && name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(&entry.path(), &format!("{path}/"), out);
        } else if kind.is_file() {
            let size = entry.metadata().map_or(0, |m| m.len());
            out.push((path, entry.path(), size));
        }
    }
}

/// Sorts the game folder of instance `id` into parts; `links` are the pack's downloadable files.
pub fn scan(store: &Instances, id: &str, links: &Links) -> Contents {
    let game_dir = store.game_dir(id);
    let state = riven_sync::install::load_state(&game_dir).ok().flatten();
    let own = own_links(&game_dir);
    let own_paths: HashMap<String, String> = own::load(&game_dir)
        .map(|o| o.content)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| Some((e.file.path.to_string(), e.file.hashes.sha512?)))
        .collect();
    let mut found = Vec::new();
    walk(&game_dir, "", &mut found);
    let mut contents = Contents::default();
    for (rel, source, size) in found {
        let Ok(path) = PackPath::new(rel.clone()) else {
            contents.skipped.push(rel);
            continue;
        };
        let installed = state.as_ref().and_then(|s| s.files.get(&path));
        let expected = installed
            .map(|f| f.sha512.clone())
            .or_else(|| own_paths.get(&rel).cloned());
        let hash = expected
            .as_ref()
            .and_then(|_| sha512_file(&source).ok())
            .filter(|h| Some(h) == expected.as_ref());
        let link = hash
            .as_ref()
            .and_then(|h| links.get(h).or_else(|| own.get(h)).cloned());
        let unchanged_pack = installed.is_some() && hash.is_some();
        let part = if unchanged_pack {
            Part::Pack
        } else {
            part_of(&rel)
        };
        let world = (part == Part::Worlds)
            .then(|| rel.split('/').nth(1).map(str::to_owned))
            .flatten();
        contents.items.push(Item {
            path,
            source,
            size,
            part,
            world,
            link,
        });
    }
    contents.items.sort_by(|a, b| a.path.cmp(&b.path));
    contents
}

/// How an export names and versions the pack it writes.
#[derive(Debug, Clone)]
pub struct Label {
    pub name: String,
    pub version: String,
}

fn kind_of(path: &str) -> Kind {
    match path.split('/').next() {
        Some("mods") => Kind::Mod,
        Some("resourcepacks") => Kind::ResourcePack,
        Some("shaderpacks") => Kind::ShaderPack,
        _ => Kind::File,
    }
}

fn project_id(name: &str) -> String {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let parts: Vec<&str> = slug.split('-').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        "pack".into()
    } else {
        parts.join("-")
    }
}

/// The file name an export of `kind` suggests, like `my-pack-1.0.0.riven`.
pub fn file_name(label: &Label, kind: ExportKind) -> String {
    let (suffix, ext) = match kind {
        ExportKind::Riven => ("", "riven"),
        ExportKind::Mrpack => ("", "mrpack"),
        ExportKind::Prism => ("-prism", "zip"),
    };
    // Versions keep their dots, unlike names: `1.0.0`, not `1-0-0`.
    let version: String = label
        .version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '+') {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("{}-{version}{suffix}.{ext}", project_id(&label.name))
}

/// One export of an instance: what goes in and how it is written.
pub struct Job<'a> {
    pub instance: &'a Instance,
    pub contents: &'a Contents,
    pub pick: &'a Pick,
    pub kind: ExportKind,
    pub label: &'a Label,
}

/// Writes the picked files of instance `id` to `out`.
pub fn export(store: &Instances, id: &str, job: &Job, out: &Path) -> Result<(), LaunchError> {
    let Job {
        instance,
        contents,
        pick,
        kind,
        label,
    } = *job;
    let loader: Loader = instance.loader.clone().ok_or(LaunchError::NoLoader)?;
    let mut content = Vec::new();
    let mut overrides = Vec::new();
    let mut ids = HashSet::new();
    for item in contents.items.iter().filter(|i| pick.takes(i)) {
        match (&item.link, links(kind, item)) {
            (Some(link), true) => {
                let stem = item.path.as_str().rsplit('/').next().unwrap_or("file");
                let base = project_id(stem);
                let id = (1..)
                    .map(|n| match n {
                        1 => base.clone(),
                        n => format!("{base}-{n}"),
                    })
                    .find(|id| !ids.contains(id))
                    .expect("some suffix is free");
                ids.insert(id.clone());
                content.push(Entry {
                    id,
                    kind: kind_of(item.path.as_str()),
                    name: link.name.clone(),
                    source: Source::Url {
                        url: link.url.clone(),
                    },
                    file: EntryFile {
                        path: item.path.clone(),
                        size: item.size,
                        hashes: link.hashes.clone(),
                        url: Some(link.url.clone()),
                    },
                    side: link.side,
                    group: None,
                    update: UpdatePolicy::Pinned,
                    reason: Reason::Explicit,
                    requires: Vec::new(),
                    disabled: false,
                });
            }
            _ => overrides.push(OverrideFile {
                scope: Scope::Common,
                path: item.path.clone(),
                source: item.source.clone(),
            }),
        }
    }
    let dir = store.dir(id);
    let icon = store.icon(id).and_then(|p| {
        let name = p.file_name()?.to_str()?.to_owned();
        PackPath::new(name).ok()
    });
    let project = Project {
        name: label.name.clone(),
        id: project_id(&label.name),
        version: label.version.clone(),
        authors: Vec::new(),
        description: None,
        icon: if kind == ExportKind::Riven {
            icon
        } else {
            None
        },
        minecraft: instance.minecraft.clone(),
        java: Java {
            major: crate::java::required_major(&instance.minecraft).unwrap_or(21),
            memory: None,
            jvm_args: Vec::new(),
        },
        loader,
        groups: Vec::new(),
        files: Default::default(),
        content,
    };
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(io(parent))?;
    }
    let failed = |e: release::Error| LaunchError::Export(e.to_string());
    let tmp = out.with_extension("part");
    let written = match kind {
        ExportKind::Riven => release::assemble(&project, &dir, overrides)
            .and_then(|built| release::write_archive(&built, None, &tmp))
            .map_err(failed),
        ExportKind::Mrpack | ExportKind::Prism => {
            let format = if kind == ExportKind::Mrpack {
                Format::Mrpack
            } else {
                Format::Prism
            };
            let game_dir = store.game_dir(id);
            let bytes = |entry: &Entry| -> Result<Vec<u8>, String> {
                std::fs::read(game_dir.join(entry.file.path.as_str())).map_err(|e| e.to_string())
            };
            pack_export::write(format, &project, overrides, None, &bytes, &tmp)
                .map_err(failed)
                .map(|_| ())
        }
    };
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, out).map_err(io(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha512(bytes: &[u8]) -> String {
        hex::encode(Sha512::digest(bytes))
    }

    #[test]
    fn pack_files_link_and_the_players_changes_travel_inside() {
        let root = std::env::temp_dir().join(format!("riven-export-inst-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Instances::new(&root);
        let game = store.game_dir("pack");
        for (path, bytes) in [
            ("mods/sodium.jar", "jar"),
            ("config/a.toml", "changed"),
            ("saves/World/level.dat", "lvl"),
            ("logs/latest.log", "log"),
            ("options.txt", "fov:90"),
        ] {
            let file = game.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        }
        let mut state: riven_format::State = riven_format::from_str(
            r#"{"format":1,"source":"https://x.github.io/p/channels/stable.json","side":"client","version":"1"}"#,
        )
        .unwrap();
        for (path, bytes) in [("mods/sodium.jar", "jar"), ("config/a.toml", "original")] {
            state.files.insert(
                PackPath::new(path).unwrap(),
                riven_format::StateFile {
                    sha512: sha512(bytes.as_bytes()),
                    name: None,
                    preserve: false,
                },
            );
        }
        riven_sync::install::save_state(&game, &state).unwrap();
        let link = Link {
            url: "https://cdn.modrinth.com/data/AANobbMI/versions/v1/sodium.jar".into(),
            hashes: Hashes {
                sha512: Some(sha512(b"jar")),
                sha1: Some("0".repeat(40)),
            },
            name: "Sodium".into(),
            side: Side::Client,
        };
        let links = Links::from([(sha512(b"jar"), link)]);

        let contents = scan(&store, "pack", &links);
        let part = |p: &str| {
            contents
                .items
                .iter()
                .find(|i| i.path.as_str() == p)
                .map(|i| i.part)
        };
        assert_eq!(part("mods/sodium.jar"), Some(Part::Pack));
        assert_eq!(part("config/a.toml"), Some(Part::Configs));
        assert_eq!(part("saves/World/level.dat"), Some(Part::Worlds));
        assert_eq!(part("logs/latest.log"), None);

        let pick = Pick {
            parts: HashSet::from([Part::Configs]),
            worlds: HashSet::new(),
        };
        assert_eq!(
            contents.carried(ExportKind::Riven, &pick),
            "changed".len() as u64
        );
        let instance: Instance = riven_format::from_str(
            r#"{"format":1,"name":"Pack","minecraft":"1.21.1","loader":{"type":"fabric","version":"0.16.10"}}"#,
        )
        .unwrap();
        let label = Label {
            name: "My Pack".into(),
            version: "1.0".into(),
        };
        let out = root.join(file_name(&label, ExportKind::Riven));
        let job = Job {
            instance: &instance,
            contents: &contents,
            pick: &pick,
            kind: ExportKind::Riven,
            label: &label,
        };
        export(&store, "pack", &job, &out).unwrap();
        let release = riven_sync::remote::read_archive(
            &std::fs::read(&out).unwrap(),
            &riven_sync::Store::new(root.join("store")),
        )
        .unwrap();
        let paths: Vec<(&str, &str)> = release
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.urls[0].as_str()))
            .collect();
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&(
            "mods/sodium.jar",
            "https://cdn.modrinth.com/data/AANobbMI/versions/v1/sodium.jar"
        )));
        assert!(
            paths
                .iter()
                .any(|(p, u)| *p == "config/a.toml" && u.starts_with("../blobs/"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
