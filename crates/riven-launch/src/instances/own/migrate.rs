use std::collections::HashSet;

use riven_format::{Entry, Kind, Loader, PackPath, Source, UpdatePolicy};
use riven_resolve::{Plan, Planner};

use super::{DISABLED, Workbench, from_pack, on_disk};
use crate::instances::Instances;
use crate::{LaunchError, io};

/// What moving an instance to another Minecraft or loader does to its content, before any of it is done.
pub struct Migration {
    bench: Workbench,
    plan: Plan,
    minecraft: String,
    loader: Option<Loader>,
    /// Files of `stranded` and `dependents`.
    held: Vec<PackPath>,
    /// Mods without a version for the target.
    pub stranded: Vec<String>,
    /// Mods that have one but need a stranded mod.
    pub dependents: Vec<String>,
    /// Mods not from Modrinth, which nothing can be told about.
    pub unknown: Vec<String>,
}

impl Migration {
    /// Looks up versions of the instance's content for `minecraft` and `loader`; changes nothing.
    pub async fn plan(
        store: &Instances,
        id: &str,
        minecraft: String,
        loader: Option<Loader>,
    ) -> Result<Self, LaunchError> {
        if from_pack(&store.game_dir(id)) {
            return Err(LaunchError::Locked);
        }
        let mut instance = store.load(id)?;
        instance.minecraft = minecraft.clone();
        instance.loader = loader.clone();
        let mut bench = Workbench::read(store, id, instance, true).await?;

        let mut target = bench.project.clone();
        // Without a loader mods are not loaded at all: they wait in the folder as they are.
        target
            .content
            .retain(|e| !(bench.vanilla && e.kind == Kind::Mod));
        // A pin keeps a version within one Minecraft; here it would only leave the mod behind.
        for entry in &mut target.content {
            entry.update = UpdatePolicy::Follow;
        }
        let modrinth = |e: &Entry| matches!(e.source, Source::Modrinth { .. });
        let mut plan = if target.content.iter().any(modrinth) {
            Planner::new(&bench.modrinth, &bench.jars, &target)
                .migrate()
                .await?
        } else {
            Plan::default()
        };

        // Mods dropped in by hand become the player's entries, so later update checks see them too.
        let ours: HashSet<String> = bench.own.content.iter().map(|e| e.id.clone()).collect();
        let moved: HashSet<&String> = plan
            .update
            .iter()
            .map(|(old, _)| &old.id)
            .chain(&plan.stranded)
            .collect();
        for entry in &mut bench.project.content {
            if moved.contains(&entry.id) && !ours.contains(&entry.id) {
                entry.update = UpdatePolicy::Follow;
                bench.own.content.push(entry.clone());
            }
        }
        for (_, new) in &mut plan.update {
            if let Some(own) = bench.own.content.iter().find(|e| e.id == new.id) {
                new.update = own.update;
            }
        }

        let mut off = HashSet::new();
        for entry in &target.content {
            if on_disk(&bench.game_dir, &entry.file.path)?
                .is_some_and(|p| p.to_string_lossy().ends_with(DISABLED))
            {
                off.insert(entry.id.clone());
            }
        }
        let mut after = target.clone();
        plan.apply(&mut after);
        let mods: Vec<&Entry> = after
            .content
            .iter()
            .filter(|e| e.kind == Kind::Mod && !off.contains(&e.id))
            .collect();
        let (stranded, dependents) = held_back(&mods, &plan.stranded);
        let names = |entries: &[&Entry]| entries.iter().map(|e| e.name.clone()).collect();
        Ok(Self {
            held: stranded
                .iter()
                .chain(&dependents)
                .map(|e| e.file.path.clone())
                .collect(),
            stranded: names(&stranded),
            dependents: names(&dependents),
            unknown: mods
                .iter()
                .filter(|e| !modrinth(e))
                .map(|e| e.name.clone())
                .collect(),
            bench,
            plan,
            minecraft,
            loader,
        })
    }

    /// Nothing to download, switch off or warn about: only the version changes.
    pub fn is_empty(&self) -> bool {
        self.plan.is_empty() && self.held.is_empty() && self.unknown.is_empty()
    }

    /// How many entries get another version.
    pub fn updated(&self) -> usize {
        self.plan.update.len()
    }

    /// Names of the dependencies the new versions bring along.
    pub fn added(&self) -> Vec<String> {
        self.plan.add.iter().map(|e| e.name.clone()).collect()
    }

    /// Moves the instance, or a copy of it named `copy`, and returns the id of the moved one.
    /// `switch_off` disables the mods that cannot run on the target.
    pub async fn apply(
        mut self,
        store: &Instances,
        id: &str,
        copy: Option<String>,
        switch_off: bool,
    ) -> Result<String, LaunchError> {
        // Everything is downloaded first: a lost connection then leaves the instance as it was.
        for entry in self
            .plan
            .update
            .iter()
            .map(|(_, n)| n)
            .chain(&self.plan.add)
        {
            self.bench
                .jars
                .stored(&entry.file)
                .await
                .map_err(LaunchError::Download)?;
        }
        let Some(name) = copy else {
            self.move_files(store, id, switch_off).await?;
            return Ok(id.to_owned());
        };
        let (from, source) = (store.clone(), id.to_owned());
        let new_id = tokio::task::spawn_blocking(move || from.duplicate(&source, &name))
            .await
            .map_err(|e| LaunchError::Interrupted(e.to_string()))??;
        self.bench.game_dir = store.game_dir(&new_id);
        if let Err(e) = self.move_files(store, &new_id, switch_off).await {
            let _ = store.delete(&new_id);
            return Err(e);
        }
        Ok(new_id)
    }

    async fn move_files(
        &self,
        store: &Instances,
        id: &str,
        switch_off: bool,
    ) -> Result<(), LaunchError> {
        self.bench.apply(&self.plan).await?;
        if switch_off {
            for path in &self.held {
                turn_off(&self.bench.game_dir, path)?;
            }
        }
        let mut instance = store.load(id)?;
        instance.minecraft = self.minecraft.clone();
        instance.loader = self.loader.clone();
        store.save(id, &instance)
    }
}

fn turn_off(game_dir: &std::path::Path, path: &PackPath) -> Result<(), LaunchError> {
    let Some(file) = on_disk(game_dir, path)? else {
        return Ok(());
    };
    if file.to_string_lossy().ends_with(DISABLED) {
        return Ok(());
    }
    let off = format!("{}{DISABLED}", file.display());
    std::fs::rename(&file, off).map_err(io(&file))
}

/// The `stranded` mods, and those that need one of them directly or through others.
fn held_back<'a>(mods: &[&'a Entry], stranded: &[String]) -> (Vec<&'a Entry>, Vec<&'a Entry>) {
    let (stuck, mut rest): (Vec<&Entry>, Vec<&Entry>) =
        mods.iter().partition(|e| stranded.contains(&e.id));
    let mut held: HashSet<&str> = stuck.iter().map(|e| e.id.as_str()).collect();
    let mut dependents = Vec::new();
    loop {
        let (needing, free): (Vec<&Entry>, Vec<&Entry>) = rest
            .into_iter()
            .partition(|e| e.requires.iter().any(|r| held.contains(r.as_str())));
        if needing.is_empty() {
            return (stuck, dependents);
        }
        held.extend(needing.iter().map(|e| e.id.as_str()));
        dependents.extend(needing);
        rest = free;
    }
}

#[cfg(test)]
mod tests {
    use riven_format::Instance;

    use super::super::tests::own_entry;
    use super::super::{load, save};
    use super::*;

    fn local(id: &str, requires: &[&str]) -> Entry {
        let path = format!("mods/{id}.jar");
        let source = Source::Local {
            path: PackPath::new(&path).unwrap(),
        };
        let mut entry = own_entry(id, &path, source);
        entry.requires = requires.iter().map(|r| (*r).to_owned()).collect();
        entry
    }

    #[test]
    fn mods_behind_a_stranded_one_are_held_back_through_the_whole_chain() {
        let all = [
            local("top", &["middle"]),
            local("middle", &["library"]),
            local("library", &[]),
            local("free", &[]),
        ];
        let mods: Vec<&Entry> = all.iter().collect();
        let (stuck, dependents) = held_back(&mods, &["library".into()]);
        let ids = |v: Vec<&Entry>| v.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(stuck), ["library"]);
        assert_eq!(ids(dependents), ["middle", "top"]);
    }

    #[tokio::test]
    async fn a_moved_copy_leaves_the_original_alone() {
        let root = std::env::temp_dir().join(format!("riven-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Instances::new(&root);
        let id = store.create("Mine", "1.21.1", None).unwrap();
        let game = store.game_dir(&id);
        std::fs::create_dir_all(game.join("mods")).unwrap();
        let mut own = load(&game).unwrap();
        for name in ["stuck", "fine"] {
            std::fs::write(game.join(format!("mods/{name}.jar")), name).unwrap();
            own.content.push(local(name, &[]));
        }
        save(&game, &own).unwrap();

        let target: Instance = Instance {
            minecraft: "26.4".into(),
            ..store.load(&id).unwrap()
        };
        let migration = Migration {
            bench: Workbench::read(&store, &id, target, false).await.unwrap(),
            plan: Plan::default(),
            minecraft: "26.4".into(),
            loader: None,
            held: vec![PackPath::new("mods/stuck.jar").unwrap()],
            stranded: vec!["stuck".into()],
            dependents: vec![],
            unknown: vec![],
        };
        let copy = migration
            .apply(&store, &id, Some("Mine 26.4".into()), true)
            .await
            .unwrap();

        assert_ne!(copy, id);
        assert_eq!(store.load(&copy).unwrap().minecraft, "26.4");
        let moved = store.game_dir(&copy);
        assert!(moved.join("mods/stuck.jar.disabled").is_file());
        assert!(moved.join("mods/fine.jar").is_file());
        assert_eq!(load(&moved).unwrap().content.len(), 2);
        assert_eq!(store.load(&id).unwrap().minecraft, "1.21.1");
        assert!(game.join("mods/stuck.jar").is_file());
        let _ = std::fs::remove_dir_all(root);
    }
}
