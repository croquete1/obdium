//! Optional local overrides. Imported settings and their rollback copy remain untouched.

use super::{
    ensure_config_directory, named_fields, parse_document, read_optional_regular_file,
    replace_file, string_choice, sync_directory, write_temporary, LegacyDistanceUnit,
    LegacyFlowRateUnit, LegacyPressureUnit, LegacySpeedUnit, LegacyTemperatureUnit,
    LegacyTorqueUnit, PreferencesError, PreferencesStore, UnitPreferences,
};
use serde::de::IntoDeserializer;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

const FILE: &str = "display-units.json";
const LOCK: &str = ".display-units.lock";
const FORMAT: &str = "obdium-display-units";
const VERSION: u32 = 2;

// A duplicated file description can outlive a save (for example during
// process creation). End the lock at the transaction boundary on every exit.
struct UnitLock(File);

impl Drop for UnitLock {
    fn drop(&mut self) {
        // Closing the handle remains the fallback if the OS refuses unlock.
        let _ = self.0.unlock();
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LegacyChoice {
    Inherit,
    Metric,
    Imperial,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OriginalUnits {
    #[serde(deserialize_with = "string_choice")]
    speed: LegacyChoice,
    #[serde(deserialize_with = "string_choice")]
    temperature: LegacyChoice,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredUnits {
    All(DisplayUnits),
    Original(OriginalUnits),
}

fn optional_choice<'de, D, T>(input: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<String>::deserialize(input)?
        .map(|value| T::deserialize(value.into_deserializer()))
        .transpose()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct DisplayUnits {
    #[serde(deserialize_with = "optional_choice")]
    speed: Option<LegacySpeedUnit>,
    #[serde(deserialize_with = "optional_choice")]
    temperature: Option<LegacyTemperatureUnit>,
    #[serde(deserialize_with = "optional_choice")]
    distance: Option<LegacyDistanceUnit>,
    #[serde(deserialize_with = "optional_choice")]
    torque: Option<LegacyTorqueUnit>,
    #[serde(deserialize_with = "optional_choice")]
    pressure: Option<LegacyPressureUnit>,
    #[serde(deserialize_with = "optional_choice")]
    flow_rate: Option<LegacyFlowRateUnit>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    version: u32,
    #[serde(deserialize_with = "named_fields")]
    units: StoredUnits,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct UnitIndices {
    pub speed: i32,
    pub temperature: i32,
    pub distance: i32,
    pub torque: i32,
    pub pressure: i32,
    pub flow_rate: i32,
}

const SPEED: &[LegacySpeedUnit] = &[
    LegacySpeedUnit::KilometersPerHour,
    LegacySpeedUnit::MilesPerHour,
];
const TEMPERATURE: &[LegacyTemperatureUnit] = &[
    LegacyTemperatureUnit::Celsius,
    LegacyTemperatureUnit::Fahrenheit,
];
const DISTANCE: &[LegacyDistanceUnit] = &[
    LegacyDistanceUnit::Kilometers,
    LegacyDistanceUnit::Meters,
    LegacyDistanceUnit::Miles,
    LegacyDistanceUnit::Feet,
];
const TORQUE: &[LegacyTorqueUnit] = &[LegacyTorqueUnit::NewtonMeters, LegacyTorqueUnit::FootPounds];
const PRESSURE: &[LegacyPressureUnit] = &[
    LegacyPressureUnit::KiloPascal,
    LegacyPressureUnit::Pascal,
    LegacyPressureUnit::Psi,
];
const FLOW_RATE: &[LegacyFlowRateUnit] = &[
    LegacyFlowRateUnit::LitresPerHour,
    LegacyFlowRateUnit::GallonsPerHour,
];

// Index zero inherits the imported value or the core default. An invalid index
// must never be treated as that explicit choice.
fn at_index<T: Copy>(values: &[T], index: i32) -> Option<Option<T>> {
    match usize::try_from(index).ok()? {
        0 => Some(None),
        index => values.get(index - 1).copied().map(Some),
    }
}

fn index_of<T: PartialEq>(values: &[T], selected: Option<T>) -> i32 {
    let Some(value) = selected else {
        return 0;
    };
    values
        .iter()
        .position(|candidate| *candidate == value)
        .and_then(|index| i32::try_from(index + 1).ok())
        .unwrap_or(-1)
}

impl DisplayUnits {
    pub(crate) fn from_indices(speed: i32, temperature: i32) -> Option<Self> {
        Self::from_form(UnitIndices {
            speed,
            temperature,
            ..Default::default()
        })
    }

    pub(crate) fn from_form(form: UnitIndices) -> Option<Self> {
        Some(Self {
            speed: at_index(SPEED, form.speed)?,
            temperature: at_index(TEMPERATURE, form.temperature)?,
            distance: at_index(DISTANCE, form.distance)?,
            torque: at_index(TORQUE, form.torque)?,
            pressure: at_index(PRESSURE, form.pressure)?,
            flow_rate: at_index(FLOW_RATE, form.flow_rate)?,
        })
    }

    pub(crate) fn transfer(
        self,
        imported: Option<super::ExportedPreferences>,
    ) -> Option<super::ExportedPreferences> {
        if let Some(profile) = imported {
            return Some(self.portable(profile));
        }
        if self == Self::default() {
            return None;
        }
        // The v1 envelope requires connection fields. Use the legacy
        // unconfigured protocol and baud sentinels, never an active port.
        let profile = super::ExportedPreferences {
            format: super::EXPORT_FORMAT.to_owned(),
            version: super::EXPORT_VERSION,
            settings: super::LegacyPreferences {
                save_dtcs: false,
                auto_check_codes: false,
                auto_connect: false,
                hide_notifications: false,
                show_partial_vin: true,
                delete_logs_on_exit: false,
                connection_config: super::LegacyConnectionConfig {
                    protocol: 0,
                    baud_rate: "0".to_owned(),
                    serial_port: String::new(),
                },
                unit_preferences: super::LegacyUnitPreferences {
                    speed: LegacySpeedUnit::KilometersPerHour,
                    distance: LegacyDistanceUnit::Kilometers,
                    temperature: LegacyTemperatureUnit::Celsius,
                    torque: LegacyTorqueUnit::NewtonMeters,
                    pressure: LegacyPressureUnit::KiloPascal,
                    flow_rate: LegacyFlowRateUnit::LitresPerHour,
                },
            },
        };
        let copy = self.portable(profile);
        // Do not export a different system of units if core defaults change.
        (copy.native_unit_preferences() == self.apply(UnitPreferences::default())).then_some(copy)
    }

    /// Materialize inherited choices only in the transferable copy.
    pub(crate) fn portable(
        self,
        mut profile: super::ExportedPreferences,
    ) -> super::ExportedPreferences {
        let settings = &mut profile.settings;
        settings.connection_config.serial_port.clear();
        settings.auto_connect = false;
        let units = &mut settings.unit_preferences;
        units.speed = self.speed.unwrap_or(units.speed);
        units.temperature = self.temperature.unwrap_or(units.temperature);
        units.distance = self.distance.unwrap_or(units.distance);
        units.torque = self.torque.unwrap_or(units.torque);
        units.pressure = self.pressure.unwrap_or(units.pressure);
        units.flow_rate = self.flow_rate.unwrap_or(units.flow_rate);
        profile
    }

    pub(crate) fn indices(self) -> UnitIndices {
        UnitIndices {
            speed: index_of(SPEED, self.speed),
            temperature: index_of(TEMPERATURE, self.temperature),
            distance: index_of(DISTANCE, self.distance),
            torque: index_of(TORQUE, self.torque),
            pressure: index_of(PRESSURE, self.pressure),
            flow_rate: index_of(FLOW_RATE, self.flow_rate),
        }
    }

    pub(crate) fn apply(self, mut base: UnitPreferences) -> UnitPreferences {
        if let Some(value) = self.speed {
            base.set_speed(value.as_core_unit());
        }
        if let Some(value) = self.temperature {
            base.set_temp(value.as_core_unit());
        }
        if let Some(value) = self.distance {
            base.set_distance(value.as_core_unit());
        }
        if let Some(value) = self.torque {
            base.set_torque(value.as_core_unit());
        }
        if let Some(value) = self.pressure {
            base.set_pressure(value.as_core_unit());
        }
        if let Some(value) = self.flow_rate {
            base.set_flow_rate(value.as_core_unit());
        }
        base
    }
}

impl From<OriginalUnits> for DisplayUnits {
    fn from(old: OriginalUnits) -> Self {
        Self {
            speed: match old.speed {
                LegacyChoice::Inherit => None,
                LegacyChoice::Metric => Some(LegacySpeedUnit::KilometersPerHour),
                LegacyChoice::Imperial => Some(LegacySpeedUnit::MilesPerHour),
            },
            temperature: match old.temperature {
                LegacyChoice::Inherit => None,
                LegacyChoice::Metric => Some(LegacyTemperatureUnit::Celsius),
                LegacyChoice::Imperial => Some(LegacyTemperatureUnit::Fahrenheit),
            },
            ..Default::default()
        }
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
    pub(super) fn with_unit_lock<T>(
        &self,
        action: impl FnOnce() -> Result<T, PreferencesError>,
    ) -> Result<T, PreferencesError> {
        let _lock = self
            .try_unit_lock()
            .map_err(|_| PreferencesError::StorageUnavailable)?;
        action()
    }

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
        if saved.format != FORMAT {
            return Err(PreferencesError::UnsupportedVersion);
        }
        match (saved.version, saved.units) {
            (1, StoredUnits::Original(units)) => Ok(units.into()),
            (VERSION, StoredUnits::All(units)) => Ok(units),
            _ => Err(PreferencesError::UnsupportedVersion),
        }
    }

    // Keep a separate lock across the read/compare/rename sequence: the data inode changes.
    fn try_unit_lock(&self) -> Result<UnitLock, SaveError> {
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
        Ok(UnitLock(lock))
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
            units: StoredUnits::All(selected),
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
    use obdium::scalar::Unit;

    #[test]
    fn native_display_unit_choices_are_bounded_and_independent() {
        for speed in 0..=2 {
            for temperature in 0..=2 {
                let selected = DisplayUnits::from_indices(speed, temperature).unwrap();
                assert_eq!(
                    selected.indices(),
                    UnitIndices {
                        speed,
                        temperature,
                        ..Default::default()
                    }
                );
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
    fn original_units_are_read_without_rewriting_and_extended_only_on_explicit_save() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let path = directory.0.join(FILE);
        let original = br#"{"format":"obdium-display-units","version":1,"units":{"speed":"imperial","temperature":"metric"}}"#;
        fs::write(&path, original).unwrap();
        let saved = store.load_display_units().unwrap();
        assert_eq!(saved, DisplayUnits::from_indices(2, 1).unwrap());
        store.save_display_units(saved, saved).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        let changed = DisplayUnits::from_form(UnitIndices {
            distance: 4,
            torque: 2,
            pressure: 3,
            flow_rate: 2,
            ..saved.indices()
        })
        .unwrap();
        store.save_display_units(saved, changed).unwrap();
        let updated = fs::read_to_string(&path).unwrap();
        assert!(updated.contains("\"version\":2"));
        assert_eq!(store.load_display_units().unwrap(), changed);
        let active = changed.apply(UnitPreferences::default());
        assert_eq!(
            (*active.speed(), *active.temp()),
            (Unit::MilesPerHour, Unit::Celsius)
        );
        assert_eq!(
            (*active.distance(), *active.torque()),
            (Unit::Feet, Unit::FootPounds)
        );
        assert_eq!(
            (*active.pressure(), *active.flow_rate()),
            (Unit::PSI, Unit::GallonsPerHour)
        );
        assert_eq!(
            store.save_display_units(saved, DisplayUnits::default()),
            Err(SaveError::Changed)
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);
    }

    #[test]
    fn typed_choices_reject_missing_duplicate_or_dimensionally_wrong_fields() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let path = directory.0.join(FILE);
        let valid = r#"{"format":"obdium-display-units","version":2,"units":{"speed":null,"temperature":"Fahrenheit","distance":"Meters","torque":null,"pressure":"Pascal","flowRate":"LitresPerHour"}}"#;
        fs::write(&path, valid).unwrap();
        let saved = store.load_display_units().unwrap();
        assert_eq!(
            saved.indices(),
            UnitIndices {
                speed: 0,
                temperature: 2,
                distance: 2,
                torque: 0,
                pressure: 2,
                flow_rate: 1
            }
        );
        for invalid in [
            valid.replace(":2,", ":1,"),
            valid.replace("\"torque\":null,", ""),
            valid.replace("\"speed\":null,", "\"speed\":null,\"speed\":null,"),
            valid.replace("Meters", "MilesPerHour"),
            valid.replace("Pascal", "LitresPerHour"),
            valid.replace("\"Fahrenheit\"", "{\"Fahrenheit\":null}"),
            valid.replace("\"LitresPerHour\"", "0"),
        ] {
            fs::write(&path, &invalid).unwrap();
            assert!(store.load_display_units().is_err(), "{invalid}");
            assert!(store
                .save_display_units(saved, DisplayUnits::default())
                .is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
    }

    #[test]
    fn all_six_choices_round_trip_with_independent_inheritance() {
        let mut inherited = UnitPreferences::default();
        inherited.set_speed(Unit::MilesPerHour);
        inherited.set_temp(Unit::Fahrenheit);
        inherited.set_distance(Unit::Feet);
        inherited.set_pressure(Unit::PSI);
        inherited.set_torque(Unit::FootPounds);
        inherited.set_flow_rate(Unit::GallonsPerHour);
        assert_eq!(DisplayUnits::default().apply(inherited), inherited);
        for distance in 0..=4 {
            for pressure in 0..=3 {
                for torque in 0..=2 {
                    for flow_rate in 0..=2 {
                        let form = UnitIndices {
                            distance,
                            pressure,
                            torque,
                            flow_rate,
                            ..Default::default()
                        };
                        let selection = DisplayUnits::from_form(form).unwrap();
                        assert_eq!(selection.indices(), form);
                        let active = selection.apply(inherited);
                        assert_eq!(
                            *active.distance(),
                            [
                                Unit::Feet,
                                Unit::Kilometers,
                                Unit::Meters,
                                Unit::Miles,
                                Unit::Feet
                            ][distance as usize]
                        );
                        assert_eq!(
                            *active.pressure(),
                            [Unit::PSI, Unit::KiloPascal, Unit::Pascal, Unit::PSI]
                                [pressure as usize]
                        );
                        assert_eq!(
                            *active.torque(),
                            if torque == 1 {
                                Unit::NewtonMeters
                            } else {
                                Unit::FootPounds
                            }
                        );
                        assert_eq!(
                            *active.flow_rate(),
                            if flow_rate == 1 {
                                Unit::LitresPerHour
                            } else {
                                Unit::GallonsPerHour
                            }
                        );
                        assert_eq!(active.speed(), inherited.speed());
                        assert_eq!(active.temp(), inherited.temp());
                    }
                }
            }
        }
        for form in [
            UnitIndices {
                distance: 5,
                ..Default::default()
            },
            UnitIndices {
                pressure: 4,
                ..Default::default()
            },
            UnitIndices {
                torque: -1,
                ..Default::default()
            },
            UnitIndices {
                flow_rate: i32::MAX,
                ..Default::default()
            },
        ] {
            assert!(DisplayUnits::from_form(form).is_none());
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
        #[cfg(target_os = "linux")]
        let duplicate = lock.0.try_clone().unwrap();
        assert_eq!(
            second.save_display_units(inherit, miles),
            Err(SaveError::Unavailable)
        );
        assert!(!directory.0.join(FILE).exists());
        drop(lock);
        first.save_display_units(inherit, miles).unwrap();
        #[cfg(target_os = "linux")]
        drop(duplicate);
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
