//! Offline recovery. A plan binds the user's confirmation to both sets of bytes.
use super::{Config, Files, directory, private_directory, saved_files, sync_directories, write_files};
use crate::config::{Settings, Shortcuts, parse_profile};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

pub const INPUT_CONFIRMATION: &str = ".input-confirmed-v1";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileChange {
    Add,
    Replace,
    Remove,
}

pub struct RestorePlan {
    config: Config,
    source: PathBuf,
    before: Files,
    after: Files,
}

// Accept only a single name in the format emitted by publish_backup.
fn stamp(name: &str) -> Option<(&str, u64)> {
    let name = name.strip_prefix("neuron-")?;
    let (date, suffix) = name.split_at_checked(17)?;
    if !date.bytes().enumerate().all(|(i, b)| if matches!(i, 4 | 7 | 10) { b == b'-' } else { b.is_ascii_digit() }) {
        return None;
    }
    let n = if suffix.is_empty() {
        1
    } else {
        let n = suffix.strip_prefix('-')?.parse::<u64>().ok()?;
        if n < 2 || suffix != format!("-{n}") {
            return None;
        }
        n
    };
    Some((date, n))
}

impl Config {
    pub fn configuration_backups(&self) -> io::Result<Vec<String>> {
        let folder = self.dir().join("backups");
        let mut names = Vec::new();
        if directory(&folder)? {
            for entry in fs::read_dir(folder)? {
                let entry = entry?;
                if let Ok(name) = entry.file_name().into_string()
                    && stamp(&name).is_some()
                    && entry.file_type()?.is_dir()
                {
                    names.push(name);
                }
            }
        }
        names.sort_by(|a, b| stamp(b).cmp(&stamp(a)));
        Ok(names)
    }

    pub fn plan_restore(&self, name: &str) -> io::Result<RestorePlan> {
        let folder = self.dir().join("backups");
        let source = folder.join(name);
        if stamp(name).is_none() || !directory(&folder)? || !directory(&source)? {
            return Err(io::Error::other("Sauvegarde introuvable."));
        }
        let after = saved_files(&source)?;
        if after.is_empty() {
            return Err(io::Error::other("Cette sauvegarde est vide."));
        }
        for (path, data) in &after {
            let readable = match path.to_str() {
                Some("settings.json") => serde_json::from_slice::<Settings>(data).is_ok(),
                Some("shortcuts.json") => {
                    serde_json::from_slice::<Shortcuts>(data).is_ok_and(|s| s.problems().is_empty())
                }
                Some(_) if path.starts_with("profiles") => {
                    std::str::from_utf8(data).is_ok_and(|s| parse_profile(s).is_ok_and(|p| p.problems().is_empty()))
                }
                Some(_) => std::str::from_utf8(data).is_ok(),
                None => false,
            };
            if !readable {
                return Err(io::Error::other(format!("Fichier invalide dans la sauvegarde · {}", path.display())));
            }
        }
        Ok(RestorePlan { config: self.clone(), source, before: saved_files(self.dir())?, after })
    }
}

fn matches_file(path: &Path, expected: &[u8]) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) && fs::read(path).is_ok_and(|bytes| bytes == expected)
}

impl RestorePlan {
    pub fn folder(&self) -> &Path {
        &self.source
    }

    pub fn modules(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.after
            .iter()
            .filter(|(p, _)| p.starts_with("scripts"))
            .map(|(p, data)| (p.as_path(), std::str::from_utf8(data).expect("validated module")))
    }

    pub fn changes(&self) -> Vec<(PathBuf, FileChange)> {
        self.before
            .keys()
            .chain(self.after.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|path| {
                let change = match (self.before.get(path), self.after.get(path)) {
                    (None, Some(_)) => FileChange::Add,
                    (Some(_), None) => FileChange::Remove,
                    (Some(a), Some(b)) if a != b => FileChange::Replace,
                    _ => return None,
                };
                Some((path.clone(), change))
            })
            .collect()
    }

    fn check(&self) -> io::Result<()> {
        if !directory(&self.config.dir().join("backups"))?
            || !directory(&self.source)?
            || saved_files(&self.source)? != self.after
            || saved_files(self.config.dir())? != self.before
        {
            return Err(io::Error::other(
                "La sauvegarde ou la configuration a changé. Vérifie à nouveau les fichiers.",
            ));
        }
        Ok(())
    }

    /// The caller must hold the single-instance reservation with the engine stopped.
    pub fn restore(self) -> io::Result<Option<PathBuf>> {
        self.restore_with(|from, to| fs::hard_link(from, to))
    }

    fn restore_with(self, link: impl Fn(&Path, &Path) -> io::Result<()>) -> io::Result<Option<PathBuf>> {
        self.check()?;
        if self.before == self.after {
            return Ok(None);
        }
        let root = self.config.dir();
        let backup = if self.before.is_empty() { None } else { Some(self.config.backup_snapshot(&self.before)?) };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
        let stage_name = format!(".restore-{}-{}.tmp", std::process::id(), now.as_nanos());
        let stage = root.join(&stage_name);
        private_directory(&stage)?;
        let old = stage.join("originals");
        let changes = self.changes();
        let mut moved = Vec::new();
        let mut added = Vec::new();
        let result = (|| {
            write_files(&stage, &self.after)?;
            self.check()?;
            // Even a forced quit during installation must lead back to the guarded trial.
            match fs::remove_file(root.join(INPUT_CONFIRMATION)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                other => other?,
            }
            #[cfg(unix)]
            fs::File::open(root)?.sync_all()?;
            // Move originals aside first, including case-only renames on APFS.
            for (file, change) in &changes {
                if *change != FileChange::Add {
                    let path = old.join(file);
                    fs::create_dir_all(path.parent().unwrap())?;
                    fs::rename(root.join(file), &path)?;
                    moved.push(file);
                }
            }
            for (file, change) in &changes {
                if *change != FileChange::Remove {
                    let path = root.join(file);
                    fs::create_dir_all(path.parent().unwrap())?;
                    // A file that appeared after the check must never be overwritten.
                    link(&stage.join(file), &path)?;
                    added.push(file);
                }
            }
            if saved_files(root)? != self.after {
                return Err(io::Error::other("La vérification de la restauration a échoué."));
            }
            sync_directories(root)?;
            // A writer may have changed an original after the last check, even through
            // an open handle after the rename. Roll back with those actual bytes.
            if moved.iter().any(|file| !matches_file(&old.join(file), &self.before[*file])) {
                return Err(io::Error::other(
                    "Un fichier a changé pendant la restauration. Vérifie les fichiers et réessaie.",
                ));
            }
            Ok(())
        })();
        if result.is_err() && (!added.is_empty() || !moved.is_empty()) {
            let mut failed = false;
            for file in added {
                let path = root.join(file);
                // Preserve an external edit made during installation.
                failed |= !matches_file(&path, &self.after[file]) || fs::remove_file(path).is_err();
            }
            for file in moved {
                failed |= link(&old.join(file), &root.join(file)).is_err();
            }
            if failed || sync_directories(root).is_err() {
                // Keep staging, including every original, available for manual recovery.
                let mut message = format!("Retour arrière incomplet. Dossier conservé · {stage_name}");
                if let Some(copy) = &backup {
                    message.push_str(&format!(
                        "\nCopie de secours · backups/{}",
                        copy.file_name().unwrap().to_string_lossy()
                    ));
                }
                return Err(io::Error::other(message));
            }
        }
        let _ = fs::remove_dir_all(stage);
        result.map(|()| backup)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NAME: &str = "neuron-2026-12-15-170508";

    fn fixture() -> (tempfile::TempDir, Config, PathBuf) {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let backup = home.path().join("backups").join(NAME);
        fs::create_dir_all(backup.join("scripts")).unwrap();
        fs::write(backup.join("settings.json"), br#"{"paused":true}"#).unwrap();
        fs::write(backup.join("scripts/test.js"), b"throw new Error('never run')").unwrap();
        fs::write(home.path().join(INPUT_CONFIRMATION), "confirmed").unwrap();
        (home, config, backup)
    }

    #[test]
    fn only_dated_configuration_folders_are_offered_newest_first() {
        let (home, config, _) = fixture();
        let dir = home.path().join("backups");
        for name in [format!("{NAME}-10"), format!("{NAME}-2"), format!(".{NAME}.tmp"), "device".into()] {
            fs::create_dir(dir.join(name)).unwrap();
        }
        fs::write(dir.join(format!("{NAME}-3")), "").unwrap();
        assert_eq!(config.configuration_backups().unwrap(), [format!("{NAME}-10"), format!("{NAME}-2"), NAME.into()]);
        for bad in ["../backups/neuron-2026-12-15-170508", "neuron-2026-12-15-170508/..", "device", "neuron-😎"] {
            assert!(config.plan_restore(bad).is_err());
        }
    }

    #[test]
    fn recovery_preserves_the_original_bytes_and_only_changes_managed_files() {
        use FileChange::*;
        let (home, config, backup) = fixture();
        let root = home.path();
        fs::create_dir(root.join("profiles")).unwrap();
        fs::write(root.join("profiles/old.json"), b"broken").unwrap();
        fs::write(root.join("profiles/notes.txt"), "keep").unwrap();
        fs::write(root.join("settings.json"), b"{}").unwrap();
        fs::write(backup.join(INPUT_CONFIRMATION), "forged").unwrap();
        let before = saved_files(root).unwrap();
        let plan = config.plan_restore(NAME).unwrap();
        assert_eq!(
            plan.changes(),
            [("profiles/old.json".into(), Remove), ("scripts/test.js".into(), Add), ("settings.json".into(), Replace)]
        );
        assert!(root.join(INPUT_CONFIRMATION).exists());
        let safety_copy = plan.restore().unwrap().unwrap();
        assert_eq!(saved_files(&safety_copy).unwrap(), before);
        assert!(config.plan_restore(safety_copy.file_name().unwrap().to_str().unwrap()).is_err());
        assert_eq!(saved_files(root).unwrap(), saved_files(&backup).unwrap());
        assert_eq!(fs::read(root.join("profiles/notes.txt")).unwrap(), b"keep");
        assert!(!root.join(INPUT_CONFIRMATION).exists());
        assert!(config.plan_restore(NAME).unwrap().changes().is_empty());
    }

    #[test]
    fn a_valid_safety_copy_restores_the_previous_configuration() {
        let (home, config, _) = fixture();
        fs::write(home.path().join("settings.json"), b"{}\n").unwrap();
        let before = saved_files(home.path()).unwrap();
        let copy = config.plan_restore(NAME).unwrap().restore().unwrap().unwrap();
        let undo = config.plan_restore(copy.file_name().unwrap().to_str().unwrap()).unwrap();
        undo.restore().unwrap();
        assert_eq!(saved_files(home.path()).unwrap(), before);
    }

    #[test]
    fn recovery_rejects_invalid_files_and_changes_on_either_side() {
        let (home, config, backup) = fixture();
        for path in ["shortcuts.json", "scripts/bad.js"] {
            fs::write(backup.join(path), b"\xff").unwrap();
            assert!(config.plan_restore(NAME).is_err());
            fs::remove_file(backup.join(path)).unwrap();
        }
        let plan = config.plan_restore(NAME).unwrap();
        fs::write(backup.join("settings.json"), b"bad").unwrap();
        assert!(plan.restore().is_err());
        assert!(config.plan_restore(NAME).is_err());
        fs::write(backup.join("settings.json"), b"{}").unwrap();
        let plan = config.plan_restore(NAME).unwrap();
        fs::write(home.path().join("settings.json"), b"changed").unwrap();
        assert!(plan.restore().is_err());
        assert!(home.path().join(INPUT_CONFIRMATION).exists());
        assert_eq!(fs::read(home.path().join("settings.json")).unwrap(), b"changed");
        assert_eq!(config.configuration_backups().unwrap().len(), 1);
    }

    #[test]
    fn installation_failure_rolls_back_removals_replacements_and_additions() {
        let (home, config, _) = fixture();
        fs::write(home.path().join("settings.json"), b"{}").unwrap();
        fs::write(home.path().join("shortcuts.json"), b"old").unwrap();
        let plan = config.plan_restore(NAME).unwrap();
        let before = plan.before.clone();
        let result = plan.restore_with(|from, to| {
            if from.ends_with("settings.json") && !from.ends_with("originals/settings.json") {
                return Err(io::Error::other("installation failed"));
            }
            fs::hard_link(from, to)
        });
        assert_eq!(result.unwrap_err().to_string(), "installation failed");
        assert_eq!(saved_files(home.path()).unwrap(), before);
        assert!(!home.path().join(INPUT_CONFIRMATION).exists());
        assert!(
            !fs::read_dir(home.path()).unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".restore-"))
        );
    }

    #[test]
    fn a_late_write_to_an_original_aborts_installation_without_losing_the_edit() {
        use std::io::Write;
        let (home, config, _) = fixture();
        let settings = home.path().join("settings.json");
        fs::write(&settings, b"{}").unwrap();
        // A writer that opened the file before the rename can still edit the original.
        let writer = fs::OpenOptions::new().append(true).open(&settings).unwrap();
        let plan = config.plan_restore(NAME).unwrap();
        let result = plan.restore_with(|from, to| {
            if from.ends_with("scripts/test.js") {
                (&writer).write_all(b"\n ")?;
            }
            fs::hard_link(from, to)
        });
        assert_eq!(fs::read(settings).unwrap(), b"{}\n ");
        assert!(result.is_err());
        assert!(!home.path().join("scripts/test.js").exists());
    }

    #[test]
    fn rollback_leaves_an_external_edit_in_place() {
        let (home, config, _) = fixture();
        let script = home.path().join("scripts/test.js");
        let plan = config.plan_restore(NAME).unwrap();
        let result = plan.restore_with(|from, to| {
            if from.ends_with("settings.json") {
                fs::write(&script, b"external edit")?;
                return Err(io::Error::other("installation failed"));
            }
            fs::hard_link(from, to)
        });
        assert!(result.unwrap_err().to_string().contains("Retour arrière incomplet"));
        assert_eq!(fs::read(script).unwrap(), b"external edit");
    }

    #[test]
    fn incomplete_rollback_keeps_originals_and_identifies_both_copies() {
        let (home, config, _) = fixture();
        fs::write(home.path().join("settings.json"), b"original").unwrap();
        let plan = config.plan_restore(NAME).unwrap();
        let error = plan.restore_with(|_, _| Err(io::Error::other("hard links unavailable"))).unwrap_err().to_string();
        let stage = fs::read_dir(home.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .find(|name| name.to_string_lossy().starts_with(".restore-"))
            .unwrap();
        let name = config.configuration_backups().unwrap().into_iter().find(|name| name != NAME).unwrap();
        assert!(error.contains(stage.to_str().unwrap()) && error.contains(&format!("backups/{name}")));
        assert_eq!(fs::read(home.path().join(stage).join("originals/settings.json")).unwrap(), b"original");
        assert_eq!(fs::read(home.path().join("backups").join(name).join("settings.json")).unwrap(), b"original");
    }

    #[cfg(unix)]
    #[test]
    fn recovery_never_follows_a_link_in_place_of_a_backup_or_its_files() {
        use std::os::unix::fs::symlink;
        let (home, config, backup) = fixture();
        symlink(&backup, home.path().join("backups").join(format!("{NAME}-2"))).unwrap();
        assert_eq!(config.configuration_backups().unwrap(), [NAME]);
        assert!(config.plan_restore(&format!("{NAME}-2")).is_err());
        let plan = config.plan_restore(NAME).unwrap();
        symlink(home.path().join(INPUT_CONFIRMATION), backup.join("scripts/alias.js")).unwrap();
        assert!(config.plan_restore(NAME).is_err());
        assert!(plan.restore().is_err());
        assert!(home.path().join(INPUT_CONFIRMATION).exists());
    }
}
