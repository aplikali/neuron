//! Safe browsing for local mouse backups. Pre-write copies provide only decoded axes.
use super::{Config, PresetBackup, PresetTarget, Presets, backup_name};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags};
use serde::Deserialize;
use std::{
    fs::File,
    io::{self, Read},
    os::fd::OwnedFd,
};
use time::Date;

const MAX_BYTES: u64 = 4096;
pub(super) const MAX_ENTRIES: usize = 4096;
const MAX_RESULTS: usize = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    device: String,
    address: String,
    profile: u8,
    active_profile: u8,
    selected: u8,
    dpi: Vec<(u16, u16)>,
    table: Vec<u8>,
}

fn stamp(name: &str) -> Option<(&str, u32)> {
    let (date, suffix) = name.strip_suffix(".txt")?.split_at_checked(17)?;
    if !date.bytes().enumerate().all(|(i, b)| if matches!(i, 4 | 7 | 10) { b == b'-' } else { b.is_ascii_digit() }) {
        return None;
    }
    let number = |i| date[i..i + 2].parse::<u8>().ok();
    let year = date[..4].parse().ok()?;
    Date::from_calendar_date(year, number(5)?.try_into().ok()?, number(8)?)
        .ok()?
        .with_hms(number(11)?, number(13)?, number(15)?)
        .ok()?;
    let n = if suffix.is_empty() {
        1
    } else {
        let n = suffix.strip_prefix('-')?.parse::<u32>().ok()?;
        if n < 2 || suffix != format!("-{n}") {
            return None;
        }
        n
    };
    (year >= 1970).then_some((date, n))
}

// Pin the directory and refuse links even if an entry changes between listing and open.
// NONBLOCK also protects against a regular file being replaced with a FIFO.
fn record(dir: &OwnedFd, name: &str, limit: u64) -> Option<Vec<u8>> {
    let stat = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return None;
    }
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = File::from(fs::openat(dir, name, flags, Mode::empty()).ok()?);
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = vec![];
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    // Serde also accepts positional arrays for structs. The writer emits an object.
    if bytes.len() as u64 > limit || !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    Some(bytes)
}

impl Record {
    fn compatible(self, prefix: &str, target: &PresetTarget, before: &Presets) -> Option<Vec<(u16, u16)>> {
        let source = PresetTarget {
            unit: self.device,
            address: self.address,
            active: self.active_profile,
            profile: self.profile,
        };
        let table = Presets::parse(source.profile, &self.table)?;
        if !source.supported()
            || source.unit != target.unit
            || source.profile != target.profile
            || source.backup_name() != prefix
            || table.bytes() != self.table
            || table.selected() != self.selected
            || table.axes().ne(self.dpi.iter().copied())
        {
            return None;
        }
        before.edit(&self.dpi)?;
        Some(self.dpi)
    }
}

impl Config {
    /// Blocking, local files only. A different USB port or a previously active
    /// slot is fine. Only the Basilisk has two supported connection IDs.
    pub fn preset_backups(&self, target: &PresetTarget, before: &Presets) -> io::Result<Vec<PresetBackup>> {
        if !target.supported() || before.profile() != target.profile {
            return Err(io::Error::other("Cible DPI invalide."));
        }
        let prefixes: Vec<_> = target.connections().iter().map(|id| backup_name(id, target.profile)).collect();
        self.backup_records(&prefixes, MAX_BYTES, |bytes, prefix, timestamp, _| {
            let axes = serde_json::from_slice::<Record>(bytes).ok()?.compatible(prefix, target, before)?;
            Some(PresetBackup { timestamp, axes })
        })
    }

    pub(super) fn backup_dir(&self, create: bool) -> io::Result<Option<OwnedFd>> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let root = fs::open(self.dir(), flags, Mode::empty())?;
        if create {
            match fs::mkdirat(&root, "backups", Mode::RWXU) {
                Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                Err(e) => return Err(e.into()),
            }
        }
        match fs::openat(&root, "backups", flags, Mode::empty()) {
            Ok(dir) => Ok(Some(dir)),
            Err(rustix::io::Errno::NOENT) if !create => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn backup_records<T>(
        &self,
        prefixes: &[String],
        limit: u64,
        decode: impl Fn(&[u8], &str, String, &str) -> Option<T>,
    ) -> io::Result<Vec<T>> {
        let Some(dir) = self.backup_dir(false)? else { return Ok(vec![]) };
        let mut files = vec![];
        visit_entries(&dir, MAX_ENTRIES, |name| {
            for prefix in prefixes {
                if let Some((date, n)) = name.strip_prefix(prefix).and_then(|s| s.strip_prefix('-')).and_then(stamp) {
                    files.push((date.to_owned(), n, prefix, name.to_owned()));
                }
            }
        })?;
        files.sort_unstable();
        Ok(files
            .into_iter()
            .rev()
            .filter_map(|(date, n, prefix, name)| {
                let bytes = record(&dir, &name, limit)?;
                let mut timestamp =
                    format!("{} · {}:{}:{} UTC", &date[..10], &date[11..13], &date[13..15], &date[15..]);
                if n > 1 {
                    timestamp.push_str(&format!(" · № {n}"));
                }
                let stamp_id = name.strip_prefix(prefix.as_str())?.strip_prefix('-')?.strip_suffix(".txt")?;
                decode(&bytes, prefix, timestamp, stamp_id)
            })
            .take(MAX_RESULTS)
            .collect())
    }
}

pub(super) fn visit_entries(dir: &OwnedFd, max: usize, mut visit: impl FnMut(&str)) -> io::Result<()> {
    let mut count = 0;
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        if matches!(entry.file_name().to_bytes(), b"." | b"..") {
            continue;
        }
        count += 1;
        if count > max {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "Trop de fichiers dans le dossier de sauvegardes.",
            ));
        }
        let Ok(name) = entry.file_name().to_str() else { continue };
        visit(name);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{fs, os::unix::fs::symlink};

    const PREFIX: &str = "razer-1532-00aa-profile-5-dpi";
    const DATE: &str = "2026-12-03-225953";

    fn target() -> PresetTarget {
        PresetTarget { unit: "razer:TEST123".into(), address: "1532:00ab@12345678".into(), active: 3, profile: 5 }
    }

    fn destination() -> Presets {
        Presets::parse(5, &[5, 2, 2, 1, 1, 144, 1, 144, 7, 9, 2, 3, 32, 3, 32, 8, 6]).unwrap()
    }

    fn saved() -> Value {
        json!({
            "device": "razer:TEST123", "address": "1532:00aa@0000002a", "profile": 5,
            "active_profile": 1, "selected": 1, "dpi": [[400, 450], [800, 800]],
            "table": [5, 1, 2, 0, 1, 144, 1, 194, 77, 99, 1, 3, 32, 3, 32, 88, 66]
        })
    }

    #[test]
    fn backup_axes_cross_basilisk_connections_but_never_models_or_serials() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let before = destination();
        let mut mouse = target();
        let list = |mouse: &PresetTarget| config.preset_backups(mouse, &before).unwrap();
        assert!(list(&mouse).is_empty());
        config.save_backup(PREFIX, &saved().to_string()).unwrap();
        let rows = list(&mouse);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].axes, [(400, 450), (800, 800)]);
        let edit = before.edit(&rows[0].axes).unwrap();
        assert_eq!(edit.after().bytes(), &[5, 2, 2, 1, 1, 144, 1, 194, 7, 9, 2, 3, 32, 3, 32, 8, 6]);
        mouse.unit = "razer:OTHER123".into();
        assert!(list(&mouse).is_empty());
        mouse = target();
        mouse.address = "1532:00e8@12345678".into();
        assert!(list(&mouse).is_empty());
        let mut naga = saved();
        naga["address"] = json!("1532:00e8@0000000b");
        config.save_backup(&mouse.backup_name(), &naga.to_string()).unwrap();
        assert_eq!(list(&mouse).len(), 1);
        assert_eq!(list(&target()).len(), 1);
        for unit in ["razer:", "razer:0000", "razer:test123", "1532:00ab"] {
            mouse.unit = unit.into();
            assert!(config.preset_backups(&mouse, &before).is_err());
        }
        let wrong_slot = PresetTarget { profile: 4, ..target() };
        assert!(config.preset_backups(&wrong_slot, &before).is_err());
    }

    #[test]
    fn invalid_or_inconsistent_records_and_no_ops_are_ignored() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let dir = home.path().join("backups");
        fs::create_dir(&dir).unwrap();
        let path = dir.join(format!("{PREFIX}-{DATE}.txt"));
        let check = |text: &str| {
            fs::write(&path, text).unwrap();
            assert!(config.preset_backups(&target(), &destination()).unwrap().is_empty(), "{text}");
        };
        let row = saved();
        check("{");
        check(&row.to_string().replacen('{', "{\"profile\":5,", 1));
        check(&format!("{}{}", row, " ".repeat(MAX_BYTES as usize)));
        for (field, value) in [
            ("extra", json!(1)),
            ("profile", json!(3)),
            ("device", json!("razer:TEST124")),
            ("address", json!("1532:00ab@0000002a")),
            ("address", json!("1532:00aa")),
            ("address", json!("1532:00aa@2a")),
            ("address", json!("1532:00aa@00000000")),
            ("active_profile", json!(0)),
            ("active_profile", json!(6)),
            ("selected", json!(2)),
            ("dpi", json!([[400, 400], [800, 800]])),
            ("dpi", json!([[400, 450]])),
            ("table", json!([5, 1, 1])),
            ("table", json!([5, 1, 1, 0, 1, 144, 1, 194, 0, 256])),
        ] {
            let mut bad = saved();
            bad[field] = value;
            check(&bad.to_string());
        }
        for field in row.as_object().unwrap().keys() {
            let mut bad = saved();
            bad.as_object_mut().unwrap().remove(field);
            check(&bad.to_string());
        }
        for (i, byte) in [(0, 3), (1, 2), (3, 2), (6, 2), (10, 0)] {
            let mut bad = saved();
            bad["table"][i] = json!(byte);
            check(&bad.to_string());
        }
        for y in [400u16, 405, 50, 30050] {
            let mut bad = saved();
            bad["dpi"][0][1] = json!(y);
            let [hi, lo] = y.to_be_bytes();
            bad["table"][6] = json!(hi);
            bad["table"][7] = json!(lo);
            check(&bad.to_string());
        }
        let mut padded = saved();
        padded["table"].as_array_mut().unwrap().push(json!(0));
        check(&padded.to_string());
    }

    #[test]
    fn only_dated_regular_files_inside_the_backup_directory_are_read() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let dir = home.path().join("backups");
        let external = home.path().join("elsewhere");
        fs::create_dir(&external).unwrap();
        let name = format!("{PREFIX}-{DATE}.txt");
        fs::write(external.join(&name), saved().to_string()).unwrap();
        symlink(&external, &dir).unwrap();
        assert!(config.preset_backups(&target(), &destination()).is_err());
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
        symlink(external.join(&name), dir.join(&name)).unwrap();
        fs::create_dir(dir.join(format!("{PREFIX}-{DATE}-2.txt"))).unwrap();
        assert!(
            std::process::Command::new("mkfifo")
                .arg(dir.join(format!("{PREFIX}-{DATE}-3.txt")))
                .status()
                .unwrap()
                .success()
        );
        for stamp in ["2026-02-29-101055", "2026-12-03-240000", "2026-12-03-225953-1", "2026-12-03-225953-02", "💡"] {
            fs::write(dir.join(format!("{PREFIX}-{stamp}.txt")), saved().to_string()).unwrap();
        }
        for prefix in ["razer-1532-00aa-profile-1-dpi", "razer-1532-00aa-profile-5", "other"] {
            fs::write(dir.join(format!("{prefix}-{DATE}.txt")), saved().to_string()).unwrap();
        }
        assert!(config.preset_backups(&target(), &destination()).unwrap().is_empty());
    }

    #[test]
    fn latest_backups_are_bounded_and_sorted_by_date_then_numeric_suffix() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let dir = home.path().join("backups");
        fs::create_dir(&dir).unwrap();
        for n in 2..=40 {
            fs::write(dir.join(format!("{PREFIX}-{DATE}-{n}.txt")), saved().to_string()).unwrap();
        }
        fs::write(dir.join(format!("{PREFIX}-2026-12-04-000000.txt")), saved().to_string()).unwrap();
        let rows = config.preset_backups(&target(), &destination()).unwrap();
        assert_eq!(rows.len(), MAX_RESULTS);
        assert_eq!(rows[0].timestamp, "2026-12-04 · 00:00:00 UTC");
        assert_eq!(rows[1].timestamp, "2026-12-03 · 22:59:53 UTC · № 40");
        assert!(rows.last().unwrap().timestamp.ends_with("№ 10"));
    }
}
