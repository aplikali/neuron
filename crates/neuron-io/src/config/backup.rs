//! A local copy of saved files, independent of onboard hardware backups.
pub(super) mod restore;

use super::{Config, utc};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

impl Config {
    pub fn backup_configuration(&self) -> io::Result<PathBuf> {
        self.backup_snapshot(&saved_files(self.dir())?)
    }

    fn backup_snapshot(&self, files: &Files) -> io::Result<PathBuf> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
        self.publish_backup(now.as_secs(), files)
    }

    fn publish_backup(&self, seconds: u64, files: &Files) -> io::Result<PathBuf> {
        if files.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "Aucun fichier enregistré à sauvegarder."));
        }
        let backups = self.dir().join("backups");
        if !directory(&backups)? {
            fs::create_dir(&backups)?;
        }
        let stem = format!("neuron-{}", utc(seconds));
        for n in 1.. {
            let name = if n == 1 { stem.clone() } else { format!("{stem}-{n}") };
            let dest = backups.join(&name);
            let staging = backups.join(format!(".{name}.tmp"));
            if dest.try_exists()? {
                continue;
            }
            match private_directory(&staging) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                result => result?,
            }
            // Only publish complete copies. Another editor or the background
            // engine may have saved a change while the files were being copied.
            let result = (|| {
                write_files(&staging, files)?;
                if saved_files(self.dir())? != *files {
                    return Err(io::Error::other("La configuration a changé. Réessaie."));
                }
                fs::rename(&staging, &dest)
            })();
            if let Err(e) = result {
                let _ = fs::remove_dir_all(&staging);
                return Err(e);
            }
            #[cfg(unix)]
            fs::File::open(&backups)?.sync_all()?;
            return Ok(dest);
        }
        unreachable!()
    }
}

fn private_directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

type Files = BTreeMap<PathBuf, Vec<u8>>;

fn write_files(staging: &Path, files: &Files) -> io::Result<()> {
    for (relative, bytes) in files {
        let path = staging.join(relative);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut file = fs::File::create_new(path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    sync_directories(staging)
}

// Flush directory entries from the leaves up before reporting success.
fn sync_directories(root: &Path) -> io::Result<()> {
    #[cfg(unix)]
    for dir in [root.join("profiles"), root.join("scripts"), root.to_owned()] {
        if directory(&dir)? {
            fs::File::open(dir)?.sync_all()?;
        }
    }
    Ok(())
}

// Limit the copy to the same file names and extensions the configuration loaders use.
// Preserve the original bytes even when a file is damaged or from a newer version.
fn saved_files(root: &Path) -> io::Result<Files> {
    let mut files = BTreeMap::new();
    for file in ["settings.json", "shortcuts.json"] {
        let path = root.join(file);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Ok(meta) if meta.is_file() => {
                files.insert(file.into(), fs::read(path)?);
            }
            Ok(_) => return Err(unexpected(&path)),
            Err(e) => return Err(e),
        }
    }
    for (folder, ext) in [("profiles", "json"), ("scripts", "js")] {
        let path = root.join(folder);
        if directory(&path)? {
            for entry in fs::read_dir(path)? {
                let entry = entry?;
                let relative = Path::new(folder).join(entry.file_name());
                if relative.extension().is_some_and(|e| e == ext) {
                    if !entry.file_type()?.is_file() {
                        return Err(unexpected(&relative));
                    }
                    files.insert(relative, fs::read(entry.path())?);
                }
            }
        }
    }
    Ok(files)
}

fn directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(unexpected(path)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn unexpected(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("Lien ou fichier inattendu « {} ».", path.file_name().unwrap().to_string_lossy()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_preserves_raw_configuration_only_and_never_replaces_a_copy() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        assert_eq!(config.backup_configuration().unwrap_err().kind(), io::ErrorKind::NotFound);
        for (name, data) in [
            ("profiles/Mon jeu.json", b"{ broken".as_slice()),
            ("settings.json", b"{}\r\n"),
            ("shortcuts.json", b"\xff"),
            ("scripts/test.js", b"throw new Error('do not run');"),
            ("profiles/scratch.json.tmp", b"pending"),
            ("scripts/notes.txt", b"private"),
            ("backups/device.txt", b"hardware"),
            (".input-confirmed-v1", b"confirmed"),
        ] {
            let path = home.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        let first = config.publish_backup(0, &saved_files(home.path()).unwrap()).unwrap();
        assert_eq!(first, home.path().join("backups/neuron-1970-01-01-000000"));
        assert_eq!(saved_files(&first).unwrap(), saved_files(home.path()).unwrap());
        assert_eq!(fs::read_dir(&first).unwrap().count(), 4);
        for folder in ["profiles", "scripts"] {
            assert_eq!(fs::read_dir(first.join(folder)).unwrap().count(), 1);
        }
        fs::remove_file(home.path().join("shortcuts.json")).unwrap();
        let second = config.publish_backup(0, &saved_files(home.path()).unwrap()).unwrap();
        assert_eq!(second, home.path().join("backups/neuron-1970-01-01-000000-2"));
        assert!(!second.join("shortcuts.json").exists());
        assert_eq!(fs::read(first.join("shortcuts.json")).unwrap(), b"\xff");
    }

    #[test]
    fn backup_skips_interrupted_copies_and_reserved_names() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let backups = home.path().join("backups");
        let interrupted = backups.join(".neuron-1970-01-01-000000.tmp");
        let reserved = backups.join("neuron-1970-01-01-000000-2");
        fs::create_dir_all(&interrupted).unwrap();
        fs::write(interrupted.join("settings.json"), b"unfinished").unwrap();
        fs::create_dir(&reserved).unwrap();
        fs::write(home.path().join("settings.json"), b"{}").unwrap();
        let copy = config.publish_backup(0, &saved_files(home.path()).unwrap()).unwrap();
        assert_eq!(copy, backups.join("neuron-1970-01-01-000000-3"));
        assert_eq!(fs::read(copy.join("settings.json")).unwrap(), b"{}");
        assert_eq!(fs::read(interrupted.join("settings.json")).unwrap(), b"unfinished");
        assert_eq!(fs::read_dir(reserved).unwrap().count(), 0);
    }

    #[test]
    fn backup_discards_the_staging_folder_when_settings_change() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let path = home.path().join("settings.json");
        fs::write(&path, b"{}").unwrap();
        let snapshot = saved_files(home.path()).unwrap();
        fs::write(&path, br#"{"paused":true}"#).unwrap();
        assert!(config.publish_backup(0, &snapshot).is_err());
        assert_eq!(fs::read_dir(home.path().join("backups")).unwrap().count(), 0);
        assert!(config.load_settings().paused);
    }

    #[cfg(unix)]
    #[test]
    fn backup_refuses_links_in_source_and_destination() {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        fs::create_dir(home.path().join("profiles")).unwrap();
        fs::write(home.path().join("settings.json"), b"{}").unwrap();
        let secret = other.path().join("secret");
        fs::write(&secret, b"private").unwrap();
        for name in ["shortcuts.json", "profiles/a.json", "scripts", "backups"] {
            let path = home.path().join(name);
            symlink(if name.ends_with("json") { &secret } else { other.path() }, &path).unwrap();
            assert_eq!(config.backup_configuration().unwrap_err().kind(), io::ErrorKind::InvalidInput);
            fs::remove_file(path).unwrap();
        }
        assert!(!home.path().join("backups").exists());
        assert_eq!(fs::read_dir(other.path()).unwrap().count(), 1);
    }
}
