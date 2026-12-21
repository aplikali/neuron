//! Explicit local comparisons. Never archive button reports or opaque DPI bytes.
use super::{ButtonActions, Config, MouseSnapshot, PresetTarget, Presets, history};
use crate::{config::backup_stem, units};
use neuron_devices::razer::{mapping::Action, report::ARGS_LEN};
use rustix::fs::{self, AtFlags, Mode, OFlags};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Write},
    os::fd::OwnedFd,
};

const SCHEMA: &str = "neuron.mouse-snapshot.v1";
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: String,
    target: PresetTarget,
    buttons: Vec<Button>,
    selected: u8,
    dpi: Vec<(u16, u16)>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Button {
    button: u8,
    normal: Layer,
    hypershift: Layer,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Layer {
    Unknown,
    Known(Action),
}

impl Layer {
    fn capture(action: &Action) -> io::Result<Self> {
        // A zero axis is not a usable clutch. Keep the rest of the profile
        // while making this assignment unavailable for staging.
        if matches!(action, Action::DpiClutch { x: 0, .. } | Action::DpiClutch { y: 0, .. }) {
            return Ok(Self::Unknown);
        }
        Self::validate(action)?;
        Ok(match action {
            Action::Unknown { .. } => Self::Unknown,
            _ => Self::Known(action.clone()),
        })
    }

    fn validate(action: &Action) -> io::Result<()> {
        // The mouse can report a clutch outside the editor's range. Preserve
        // both nonzero axes for comparison. Staging still checks Action::check.
        if matches!(action, Action::DpiClutch { x: 1.., y: 1.. }) {
            return Ok(());
        }
        action.check().map_err(io::Error::other)
    }

    fn decoded(self) -> Option<Action> {
        match self {
            Self::Unknown => Some(Action::Unknown { kind: 0xff, data: vec![] }),
            Self::Known(Action::Unknown { .. }) => None,
            Self::Known(action) => Self::validate(&action).ok().map(|()| action),
        }
    }
}

fn prefix(connection: &str, profile: u8) -> String {
    format!("mouse-snapshot-{}-profile-{profile}", connection.replace(':', "-"))
}

fn ids(target: &PresetTarget, buttons: &[ButtonActions]) -> io::Result<BTreeSet<u8>> {
    // The first byte of a button inventory is the number of IDs that follow.
    if !target.supported() || buttons.is_empty() || buttons.len() >= ARGS_LEN {
        return Err(io::Error::other("Profil de souris invalide."));
    }
    let ids: BTreeSet<_> = buttons.iter().map(|b| b.button).collect();
    if ids.len() != buttons.len() {
        return Err(io::Error::other("Bouton en double dans le profil."));
    }
    Ok(ids)
}

impl Record {
    fn snapshot(
        self,
        timestamp: String,
        stamp_id: &str,
        target: &PresetTarget,
        expected: &BTreeSet<u8>,
        name: &str,
    ) -> Option<MouseSnapshot> {
        if self.schema != SCHEMA
            || self.target.unit != target.unit
            || self.target.profile != target.profile
            || prefix(units::connection(&self.target.address), self.target.profile) != name
            || self.buttons.len() != expected.len()
            || !(1..=5).contains(&self.dpi.len())
        {
            return None;
        }
        let buttons = self
            .buttons
            .into_iter()
            .map(|b| {
                Some(ButtonActions {
                    button: b.button,
                    normal: b.normal.decoded()?,
                    hypershift: b.hypershift.decoded()?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        if &ids(&self.target, &buttons).ok()? != expected {
            return None;
        }
        // Presets validates the selector, count and both axes. Supply neutral
        // indices and padding because comparison uses only decoded values.
        let mut table = vec![target.profile, self.selected, self.dpi.len() as u8];
        for (i, (x, y)) in self.dpi.into_iter().enumerate() {
            table.push(i as u8 + 1);
            table.extend(x.to_be_bytes());
            table.extend(y.to_be_bytes());
            table.extend([0, 0]);
        }
        let dpi = Presets::parse(target.profile, &table)?;
        Some(MouseSnapshot {
            stamp_id: stamp_id.to_owned(),
            connection: units::connection(&self.target.address).to_owned(),
            timestamp,
            buttons,
            dpi,
        })
    }
}

impl Config {
    pub fn save_mouse_snapshot(
        &self,
        target: &PresetTarget,
        buttons: &[ButtonActions],
        dpi: &Presets,
    ) -> io::Result<()> {
        ids(target, buttons)?;
        if dpi.profile() != target.profile {
            return Err(io::Error::other("Cible DPI invalide."));
        }
        let buttons = buttons
            .iter()
            .map(|b| {
                Ok(Button {
                    button: b.button,
                    normal: Layer::capture(&b.normal)?,
                    hypershift: Layer::capture(&b.hypershift)?,
                })
            })
            .collect::<io::Result<_>>()?;
        let bytes = serde_json::to_vec(&Record {
            schema: SCHEMA.into(),
            target: target.clone(),
            buttons,
            selected: dpi.selected(),
            dpi: dpi.axes().collect(),
        })?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let stem = backup_stem(&prefix(units::connection(&target.address), target.profile))?;
        let dir = self.backup_dir(true)?.ok_or(io::ErrorKind::NotFound)?;
        publish(&dir, &stem, &bytes)
    }

    pub fn mouse_snapshots(&self, target: &PresetTarget, buttons: &[ButtonActions]) -> io::Result<Vec<MouseSnapshot>> {
        let expected = ids(target, buttons)?;
        let prefixes: Vec<_> = target.connections().iter().map(|id| prefix(id, target.profile)).collect();
        self.backup_records(&prefixes, MAX_BYTES, |bytes, name, timestamp, stamp_id| {
            let record: Record = serde_json::from_slice(bytes).ok()?;
            // Action also accepts unrecognised fields, and Serde can decode
            // structs from arrays. Require the exact JSON shapes we write.
            if serde_json::to_value(&record).ok()? != serde_json::from_slice::<serde_json::Value>(bytes).ok()? {
                return None;
            }
            record.snapshot(timestamp, stamp_id, target, &expected, name)
        })
    }
}

// Create the staging file exclusively and publish it without replacing any
// existing entry, even when two saves choose the same UTC second.
fn publish(dir: &OwnedFd, stem: &str, bytes: &[u8]) -> io::Result<()> {
    history::visit_entries(dir, history::MAX_ENTRIES - 1, |_| {})?;
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    for n in 1..=history::MAX_ENTRIES {
        let name = if n == 1 { format!("{stem}.txt") } else { format!("{stem}-{n}.txt") };
        // Avoid rewriting and syncing the same data for every occupied suffix.
        if fs::statat(dir, &name, AtFlags::SYMLINK_NOFOLLOW).is_ok() {
            continue;
        }
        let temp = format!(".{name}.tmp");
        let mut file = match fs::openat(dir, &temp, flags, Mode::RUSR | Mode::WUSR) {
            Ok(fd) => File::from(fd),
            Err(rustix::io::Errno::EXIST) => continue,
            Err(e) => return Err(e.into()),
        };
        let result = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::linkat(dir, &temp, dir, &name, AtFlags::empty()).map_err(io::Error::from));
        // Once published, cleanup cannot undo the save. An orphaned
        // staging name is excluded from discovery.
        let cleanup = fs::unlinkat(dir, &temp, AtFlags::empty());
        if result.is_err() {
            cleanup?;
        }
        match result {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            _ => return result,
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{fs, os::unix::fs::symlink, path::PathBuf};

    const STEM: &str = "mouse-snapshot-1532-00aa-profile-5-2026-12-03-225953";

    fn mouse() -> PresetTarget {
        PresetTarget { unit: "razer:TEST123".into(), address: "1532:00aa@0000002a".into(), active: 3, profile: 5 }
    }

    fn buttons() -> Vec<ButtonActions> {
        vec![
            ButtonActions {
                button: 3,
                normal: Action::Key { modifiers: 1, key: neuron_core::Key::W },
                hypershift: Action::Unknown { kind: 42, data: vec![111, 222] },
            },
            ButtonActions { button: 9, normal: Action::MouseButton { button: 9 }, hypershift: Action::Disabled },
        ]
    }

    fn dpi() -> Presets {
        Presets::parse(5, &[5, 2, 2, 0, 1, 144, 1, 194, 7, 9, 1, 3, 32, 3, 32, 8, 6]).unwrap()
    }

    fn save(config: &Config) -> PathBuf {
        config.save_mouse_snapshot(&mouse(), &buttons(), &dpi()).unwrap();
        fs::read_dir(config.dir().join("backups")).unwrap().next().unwrap().unwrap().path()
    }

    #[test]
    fn decoded_comparisons_follow_only_the_same_unit_model_slot_and_button_set() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let list = |t: &PresetTarget, b: &[ButtonActions]| config.mouse_snapshots(t, b).unwrap();
        assert!(list(&mouse(), &buttons()).is_empty());
        let path = save(&config);
        let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["buttons"][0]["hypershift"], "unknown");
        assert!(saved.get("table").is_none());
        assert!(config.preset_backups(&mouse(), &dpi()).unwrap().is_empty());
        let mut current = buttons();
        current[0].normal = Action::Disabled;
        current.reverse();
        let cable = PresetTarget { address: "1532:00ab@12345678".into(), active: 1, ..mouse() };
        let rows = list(&cable, &current);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.connection, "1532:00aa");
        assert_eq!(row.buttons[0].normal, buttons()[0].normal);
        assert!(matches!(&row.buttons[0].hypershift, Action::Unknown { data, .. } if data.is_empty()));
        assert_eq!(row.buttons[1], buttons()[1]);
        assert_eq!(row.dpi.profile(), 5);
        assert_eq!(row.dpi.selected(), 2);
        assert!(row.dpi.axes().eq(dpi().axes()));
        assert!(list(&PresetTarget { unit: "razer:OTHER123".into(), ..mouse() }, &current).is_empty());
        assert!(list(&PresetTarget { profile: 1, ..mouse() }, &current).is_empty());
        assert!(list(&mouse(), &current[..1]).is_empty());
        current[0].button = 4;
        assert!(list(&mouse(), &current).is_empty());
        let naga = PresetTarget { address: "1532:00e8@12345678".into(), ..mouse() };
        assert!(list(&naga, &buttons()).is_empty());
        config.save_mouse_snapshot(&naga, &buttons(), &dpi()).unwrap();
        assert_eq!(list(&naga, &buttons()).len(), 1);
        assert_eq!(list(&mouse(), &buttons()).len(), 1);
    }

    #[test]
    fn an_out_of_range_clutch_is_preserved_for_comparison_only() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let target = PresetTarget { address: "1532:00e8@12345678".into(), ..mouse() };
        let mut saved = buttons();
        saved[0].normal = Action::DpiClutch { x: 35_000, y: 450 };
        config.save_mouse_snapshot(&target, &saved, &dpi()).unwrap();
        let copies = Config::new(home.path()).mouse_snapshots(&target, &buttons()).unwrap();
        assert_eq!(copies.len(), 1);
        let action = &copies[0].buttons[0].normal;
        assert_eq!(action, &saved[0].normal);
        assert!(action.check().is_err());
    }

    #[test]
    fn a_zero_clutch_axis_marks_only_that_assignment_unknown() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let mut saved = buttons();
        saved[0].normal = Action::DpiClutch { x: 0, y: 400 };
        saved[0].hypershift = Action::DpiClutch { x: 400, y: 0 };
        config.save_mouse_snapshot(&mouse(), &saved, &dpi()).unwrap();
        let copies = config.mouse_snapshots(&mouse(), &saved).unwrap();
        assert_eq!(copies.len(), 1);
        let b = &copies[0].buttons;
        assert!(matches!(b[0].normal, Action::Unknown { .. }));
        assert!(matches!(b[0].hypershift, Action::Unknown { .. }));
        assert_eq!(b[1], saved[1]);
    }

    #[test]
    fn invalid_inputs_never_create_a_backup() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let invalid = |t: &PresetTarget, b: &[ButtonActions]| {
            assert!(config.save_mouse_snapshot(t, b, &dpi()).is_err());
            assert!(config.mouse_snapshots(t, b).is_err());
        };
        invalid(&mouse(), &[]);
        invalid(&mouse(), &[buttons()[0].clone(), buttons()[0].clone()]);
        invalid(&PresetTarget { unit: "razer:test123".into(), ..mouse() }, &buttons());
        invalid(&PresetTarget { address: "1532:00aa".into(), ..mouse() }, &buttons());
        let other = PresetTarget { profile: 1, ..mouse() };
        assert!(config.save_mouse_snapshot(&other, &buttons(), &dpi()).is_err());
        assert!(!home.path().join("backups").exists());
    }

    #[test]
    fn corrupted_or_ambiguous_records_are_skipped() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let path = save(&config);
        let text = fs::read_to_string(&path).unwrap();
        let check = |data: &str| {
            fs::write(&path, data).unwrap();
            assert!(config.mouse_snapshots(&mouse(), &buttons()).unwrap().is_empty(), "{data}");
        };
        check("{");
        check(&text.replacen('{', "{\"selected\":2,", 1));
        check(&format!("{text}{}", " ".repeat(MAX_BYTES as usize)));
        let row: Value = serde_json::from_str(&text).unwrap();
        for (field, value) in [
            ("/schema", json!("neuron.mouse-snapshot.v2")),
            ("/target/active", json!(0)),
            ("/target/profile", json!(1)),
            ("/target/unit", json!("razer:OTHER123")),
            ("/target/address", json!("1532:00ab@0000002a")),
            ("/target/address", json!("1532:00aa@00000000")),
            ("/selected", json!(3)),
            ("/dpi", json!([[400, 450], [800, 0]])),
            ("/buttons/0/button", json!(9)),
            ("/buttons/0/normal/known/key", json!("0x100")),
            ("/buttons/0/hypershift", json!({"known":{"type":"unknown","kind":1,"data":[1]}})),
            ("/buttons/1/hypershift", json!({"known":{"type":"disabled","data":[1]}})),
        ] {
            let mut bad = row.clone();
            *bad.pointer_mut(field).unwrap() = value;
            check(&bad.to_string());
        }
    }

    #[test]
    fn only_the_newest_valid_snapshots_count_towards_the_limit() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let path = save(&config);
        let dir = path.parent().unwrap();
        let data = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        for n in 2..=36 {
            fs::write(dir.join(format!("{STEM}-{n}.txt")), &data).unwrap();
        }
        fs::write(dir.join("razer-1532-00aa-profile-5-dpi-2026-12-04-000000.txt"), &data).unwrap();
        fs::write(dir.join(format!("{STEM}-37.txt")), b"{}").unwrap();
        let rows = config.mouse_snapshots(&mouse(), &buttons()).unwrap();
        assert_eq!(rows.len(), 32);
        assert!(rows[0].timestamp.ends_with("№ 36"));
        assert!(rows.last().unwrap().timestamp.ends_with("№ 5"));
    }

    #[test]
    fn links_and_fifos_are_never_followed_or_overwritten() {
        let home = tempfile::tempdir().unwrap();
        let config = Config::new(home.path());
        let dir = home.path().join("backups");
        let external = home.path().join("elsewhere");
        fs::create_dir(&external).unwrap();
        symlink(&external, &dir).unwrap();
        assert!(config.save_mouse_snapshot(&mouse(), &buttons(), &dpi()).is_err());
        assert!(config.mouse_snapshots(&mouse(), &buttons()).is_err());
        assert!(fs::read_dir(&external).unwrap().next().is_none());
        fs::remove_file(&dir).unwrap();
        let saved = save(&config);
        let other = external.join("outside");
        fs::rename(saved, &other).unwrap();
        let bytes = fs::read(&other).unwrap();
        symlink(&other, dir.join(format!("{STEM}.txt"))).unwrap();
        symlink(&other, dir.join(format!(".{STEM}-2.txt.tmp"))).unwrap();
        let fifo = dir.join(format!("{STEM}-3.txt"));
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        assert!(config.mouse_snapshots(&mouse(), &buttons()).unwrap().is_empty());
        let fd = config.backup_dir(false).unwrap().unwrap();
        publish(&fd, STEM, &bytes).unwrap();
        publish(&fd, STEM, &bytes).unwrap();
        assert_eq!(fs::read(&other).unwrap(), bytes);
        let rows = config.mouse_snapshots(&mouse(), &buttons()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].timestamp, "2026-12-03 · 22:59:53 UTC · № 5");
        assert!(rows[1].timestamp.ends_with("№ 4"));
        assert_eq!(rows[0].stamp_id, "2026-12-03-225953-5");
        assert_eq!(rows[1].stamp_id, "2026-12-03-225953-4");
    }
}
