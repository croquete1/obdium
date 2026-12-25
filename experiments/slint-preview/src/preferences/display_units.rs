//! Optional local overrides. Imported settings and their rollback copy remain untouched.

use super::{
    ensure_config_directory, named_fields, parse_document, read_optional_regular_file,
    replace_file, string_choice, sync_directory, write_temporary, PreferencesError,
    PreferencesStore, Unit, UnitPreferences,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

const FILE: &str = "display-units.json";
const LOCK: &str = ".display-units.lock";
const FORMAT: &str = "obdium-display-units";
const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Choice {
    #[default]
    Inherit,
    Metric,
    Imperial,
}

impl Choice {
    fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::Inherit),
            1 => Some(Self::Metric),
            2 => Some(Self::Imperial),
            _ => None,
        }
    }

    fn index(self) -> i32 {
        match self {
            Self::Inherit => 0,
            Self::Metric => 1,
            Self::Imperial => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DisplayUnits {
    #[serde(deserialize_with = "string_choice")]
    speed: Choice,
    #[serde(deserialize_with = "string_choice")]
    temperature: Choice,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    version: u32,
    #[serde(deserialize_with = "named_fields")]
    units: DisplayUnits,
}

impl DisplayUnits {
    pub(crate) fn from_indices(speed: i32, temperature: i32) -> Option<Self> {
        Some(Self {
            speed: Choice::from_index(speed)?,
            temperature: Choice::from_index(temperature)?,
        })
    }

    pub(crate) fn indices(self) -> (i32, i32) {
        (self.speed.index(), self.temperature.index())
    }

    pub(crate) fn apply(self, mut base: UnitPreferences) -> UnitPreferences {
        match self.speed {
            Choice::Inherit => {}
            Choice::Metric => base.set_speed(Unit::KilometersPerHour),
            Choice::Imperial => base.set_speed(Unit::MilesPerHour),
        }
        match self.temperature {
            Choice::Inherit => {}
            Choice::Metric => base.set_temp(Unit::Celsius),
            Choice::Imperial => base.set_temp(Unit::Fahrenheit),
        }
        base
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SaveError {
    Changed,
    Unavailable,
}

impl From<PreferencesError> for SaveError {
    fn from(_: PreferencesError) -> Self {
        Self::Unavailable
    }
}

impl PreferencesStore {
    pub(crate) fn load_display_units(&self) -> Result<DisplayUnits, PreferencesError> {
        match fs::symlink_metadata(&self.config_directory) {
            Ok(meta) if meta.is_dir() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(DisplayUnits::default())
            }
            _ => return Err(PreferencesError::StorageUnavailable),
        }
        let Some(bytes) = read_optional_regular_file(&self.config_directory.join(FILE))? else {
            return Ok(DisplayUnits::default());
        };
        let saved: Document = parse_document(&bytes)?;
        if saved.format != FORMAT || saved.version != VERSION {
            return Err(PreferencesError::UnsupportedVersion);
        }
        Ok(saved.units)
    }

    // Keep a separate lock across the read/compare/rename sequence: the data inode changes.
    fn try_unit_lock(&self) -> Result<File, SaveError> {
        ensure_config_directory(&self.config_directory)?;
        let path = self.config_directory.join(LOCK);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() == 0 => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(SaveError::Unavailable),
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let lock = options.open(path).map_err(|_| SaveError::Unavailable)?;
        let metadata = lock.metadata().map_err(|_| SaveError::Unavailable)?;
        if !metadata.is_file() || metadata.len() != 0 {
            return Err(SaveError::Unavailable);
        }
        lock.try_lock().map_err(|_| SaveError::Unavailable)?;
        Ok(lock)
    }

    pub(crate) fn save_display_units(
        &self,
        expected: DisplayUnits,
        selected: DisplayUnits,
    ) -> Result<(), SaveError> {
        let _lock = self.try_unit_lock()?;
        if self.load_display_units()? != expected {
            return Err(SaveError::Changed);
        }
        if selected == expected {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&Document {
            format: FORMAT.to_owned(),
            version: VERSION,
            units: selected,
        })
        .map_err(|_| SaveError::Unavailable)?;
        let staged = write_temporary(&self.config_directory, &bytes)?;
        replace_file(&staged, &self.config_directory.join(FILE))?;
        sync_directory(&self.config_directory);
        if self.load_display_units()? != selected {
            return Err(SaveError::Changed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{store, TestDirectory};
    use super::*;

    #[test]
    fn native_display_unit_choices_are_bounded_and_independent() {
        for speed in 0..=2 {
            for temperature in 0..=2 {
                let selected = DisplayUnits::from_indices(speed, temperature).unwrap();
                assert_eq!(selected.indices(), (speed, temperature));
                let applied = selected.apply(UnitPreferences::default());
                assert_eq!(
                    *applied.speed(),
                    if speed == 2 {
                        Unit::MilesPerHour
                    } else {
                        Unit::KilometersPerHour
                    }
                );
                assert_eq!(
                    *applied.temp(),
                    if temperature == 2 {
                        Unit::Fahrenheit
                    } else {
                        Unit::Celsius
                    }
                );
                assert_eq!(*applied.distance(), Unit::Kilometers);
            }
        }
        for bad in [i32::MIN, -1, 3, i32::MAX] {
            assert!(DisplayUnits::from_indices(bad, 0).is_none());
            assert!(DisplayUnits::from_indices(0, bad).is_none());
        }
    }

    #[test]
    fn native_display_units_refuse_stale_writes_and_lock_contention() {
        let directory = TestDirectory::new();
        let first = store(&directory);
        let second = store(&directory);
        let inherit = DisplayUnits::default();
        let miles = DisplayUnits::from_indices(2, 0).unwrap();
        let fahrenheit = DisplayUnits::from_indices(0, 2).unwrap();
        let lock = first.try_unit_lock().unwrap();
        assert_eq!(
            second.save_display_units(inherit, miles),
            Err(SaveError::Unavailable)
        );
        assert!(!directory.0.join(FILE).exists());
        drop(lock);
        first.save_display_units(inherit, miles).unwrap();
        assert_eq!(
            second.save_display_units(inherit, fahrenheit),
            Err(SaveError::Changed)
        );
        assert_eq!(second.load_display_units(), Ok(miles));
        second.save_display_units(miles, fahrenheit).unwrap();
        assert_eq!(first.load_display_units(), Ok(fahrenheit));
    }

    #[test]
    fn native_display_units_leave_obstructed_paths_untouched() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let lock = directory.0.join(LOCK);
        fs::write(&lock, "reserved").unwrap();
        assert_eq!(
            store.save_display_units(
                DisplayUnits::default(),
                DisplayUnits::from_indices(1, 1).unwrap()
            ),
            Err(SaveError::Unavailable)
        );
        assert_eq!(fs::read(&lock).unwrap(), b"reserved");
        assert!(!directory.0.join(FILE).exists());
    }

    #[cfg(unix)]
    #[test]
    fn native_display_units_reject_symlinks_to_the_document_and_lock() {
        for name in [FILE, LOCK] {
            let directory = TestDirectory::new();
            let store = store(&directory);
            let target = directory.0.join("other");
            fs::write(&target, b"").unwrap();
            std::os::unix::fs::symlink(&target, directory.0.join(name)).unwrap();
            assert!(store
                .save_display_units(
                    DisplayUnits::default(),
                    DisplayUnits::from_indices(1, 2).unwrap()
                )
                .is_err());
            assert!(directory.0.join(name).is_symlink());
            assert!(fs::read(&target).unwrap().is_empty());
        }
    }

    #[test]
    fn native_display_units_never_overwrite_an_invalid_document() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let path = directory.0.join(FILE);
        let valid = r#"{"format":"obdium-display-units","version":1,"units":{"speed":"metric","temperature":"imperial"}}"#;
        for invalid in [
            valid.replace("obdium-display-units", "another-app"),
            valid.replace(":1,", ":2,"),
            valid.replace("\"metric\"", "{\"metric\":null}"),
            valid.replace("\"metric\"", "\"bogus\""),
            valid.replace("\"speed\"", "\"speed\":\"metric\",\"speed\""),
            valid.replace("\"temperature\"", "\"other\""),
            valid.replace(
                "{\"speed\":\"metric\",\"temperature\":\"imperial\"}",
                "[\"metric\",\"imperial\"]",
            ),
            format!("{valid} {{}}"),
            "x".repeat(super::super::MAX_PREFERENCES_BYTES as usize + 1),
        ] {
            fs::write(&path, &invalid).unwrap();
            assert!(store.load_display_units().is_err());
            assert!(store
                .save_display_units(
                    DisplayUnits::default(),
                    DisplayUnits::from_indices(2, 2).unwrap()
                )
                .is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
    }
}
