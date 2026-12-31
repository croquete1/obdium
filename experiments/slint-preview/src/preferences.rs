//! Bounded local preferences and explicit import of legacy desktop settings.
//!
//! This module never connects an adapter or performs a diagnostic operation.

pub(crate) mod display_units;
pub(crate) mod review;
use crate::staged_file::TemporaryFile;
use obdium::scalar::{Unit, UnitPreferences};
use serde::de::{
    value::MapAccessDeserializer, DeserializeOwned, IntoDeserializer, MapAccess, Visitor,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;

const EXPORT_FORMAT: &str = "obdium-legacy-preferences";
const EXPORT_VERSION: u32 = 1;
const MAX_PREFERENCES_BYTES: u64 = 65_536;
const APPLICATION_CONFIG_DIRECTORY: &str = "obdium";
const PREFERENCES_FILE: &str = "preferences.json";
const BACKUP_FILE: &str = "preferences.json.bak";
const UI_LANGUAGE_FILE: &str = "ui-language.json";
const UI_LANGUAGE_FORMAT: &str = "obdium-ui-language";
const UI_LANGUAGE_VERSION: u32 = 1;
static NEXT_TEMPORARY_FILE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreferencesError {
    TooLarge,
    Read,
    Malformed,
    UnsupportedVersion,
    InvalidValues,
    CorruptSavedState,
    StorageUnavailable,
    BackupUnavailable,
    ReviewChanged,
    Write,
}

impl std::fmt::Display for PreferencesError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::TooLarge => "preferences file is larger than the allowed limit",
            Self::Read => "preferences file could not be read",
            Self::Malformed => "preferences file is not valid JSON",
            Self::UnsupportedVersion => "preferences format or version is unsupported",
            Self::InvalidValues => "preferences contain invalid values",
            Self::CorruptSavedState => {
                "saved preferences are corrupt; existing files were preserved"
            }
            Self::StorageUnavailable => "preferences storage is unavailable",
            Self::BackupUnavailable => "no valid backup is available",
            Self::ReviewChanged => "saved settings changed; review them again",
            Self::Write => "preferences could not be written; the previous file was preserved",
        })
    }
}

impl std::error::Error for PreferencesError {}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportedPreferences {
    format: String,
    version: u32,
    #[serde(deserialize_with = "named_fields")]
    settings: LegacyPreferences,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LegacyPreferences {
    save_dtcs: bool,
    auto_check_codes: bool,
    auto_connect: bool,
    hide_notifications: bool,
    #[serde(deserialize_with = "named_fields")]
    connection_config: LegacyConnectionConfig,
    show_partial_vin: bool,
    delete_logs_on_exit: bool,
    #[serde(deserialize_with = "named_fields")]
    unit_preferences: LegacyUnitPreferences,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyConnectionConfig {
    protocol: u8,
    baud_rate: String,
    serial_port: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyUnitPreferences {
    #[serde(deserialize_with = "string_choice")]
    speed: LegacySpeedUnit,
    #[serde(deserialize_with = "string_choice")]
    distance: LegacyDistanceUnit,
    #[serde(deserialize_with = "string_choice")]
    temperature: LegacyTemperatureUnit,
    #[serde(deserialize_with = "string_choice")]
    torque: LegacyTorqueUnit,
    #[serde(deserialize_with = "string_choice")]
    pressure: LegacyPressureUnit,
    #[serde(deserialize_with = "string_choice")]
    flow_rate: LegacyFlowRateUnit,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
enum LegacySpeedUnit {
    KilometersPerHour,
    MilesPerHour,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
enum LegacyDistanceUnit {
    Meters,
    Kilometers,
    Miles,
    Feet,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
enum LegacyTemperatureUnit {
    Celsius,
    Fahrenheit,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
enum LegacyTorqueUnit {
    NewtonMeters,
    FootPounds,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
enum LegacyPressureUnit {
    Pascal,
    #[serde(alias = "Kilopascal")]
    KiloPascal,
    #[serde(rename = "PSI")]
    Psi,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
enum LegacyFlowRateUnit {
    LitresPerHour,
    GallonsPerHour,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UiLanguage {
    English,
    PortuguesePortugal,
}

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedUiLanguage {
    format: String,
    version: u32,
    #[serde(deserialize_with = "string_choice")]
    language: UiLanguage,
}

// Serde also accepts positional structs and externally tagged unit variants.
// The versioned JSON files require named objects and plain string choices.
fn named_fields<'de, D: Deserializer<'de>, T: Deserialize<'de>>(input: D) -> Result<T, D::Error> {
    struct Object<T>(std::marker::PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a JSON object")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<T, M::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    input.deserialize_map(Object(std::marker::PhantomData))
}

fn string_choice<'de, D: Deserializer<'de>, T: Deserialize<'de>>(input: D) -> Result<T, D::Error> {
    T::deserialize(String::deserialize(input)?.into_deserializer())
}

fn parse_document<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, PreferencesError> {
    if bytes.len() as u64 > MAX_PREFERENCES_BYTES {
        return Err(PreferencesError::TooLarge);
    }
    let mut input = serde_json::Deserializer::from_slice(bytes);
    let value = named_fields(&mut input).map_err(|error| {
        if error.classify() == serde_json::error::Category::Data {
            PreferencesError::InvalidValues
        } else {
            PreferencesError::Malformed
        }
    })?;
    input.end().map_err(|_| PreferencesError::Malformed)?;
    Ok(value)
}

impl SavedUiLanguage {
    fn new(language: UiLanguage) -> Self {
        Self {
            format: UI_LANGUAGE_FORMAT.to_owned(),
            version: UI_LANGUAGE_VERSION,
            language,
        }
    }

    fn parse(bytes: &[u8]) -> Result<Self, PreferencesError> {
        let saved: Self = parse_document(bytes)?;
        if saved.format != UI_LANGUAGE_FORMAT || saved.version != UI_LANGUAGE_VERSION {
            return Err(PreferencesError::UnsupportedVersion);
        }
        Ok(saved)
    }
}

impl ExportedPreferences {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, PreferencesError> {
        let imported: Self = parse_document(bytes)?;
        imported.validate()?;
        Ok(imported)
    }

    fn validate(&self) -> Result<(), PreferencesError> {
        if self.format != EXPORT_FORMAT || self.version != EXPORT_VERSION {
            return Err(PreferencesError::UnsupportedVersion);
        }
        let connection = &self.settings.connection_config;
        if connection.protocol > 9
            || connection.baud_rate.is_empty()
            || connection.baud_rate.len() > 6
            || !connection
                .baud_rate
                .bytes()
                .all(|byte| byte.is_ascii_digit())
            || connection.serial_port.len() > 256
            || connection.serial_port.chars().any(char::is_control)
        {
            return Err(PreferencesError::InvalidValues);
        }
        Ok(())
    }

    pub(crate) fn native_unit_preferences(&self) -> UnitPreferences {
        let mut preferences = UnitPreferences::default();
        preferences.set_speed(self.settings.unit_preferences.speed.as_core_unit());
        preferences.set_temp(self.settings.unit_preferences.temperature.as_core_unit());
        preferences.set_distance(self.settings.unit_preferences.distance.as_core_unit());
        preferences.set_torque(self.settings.unit_preferences.torque.as_core_unit());
        preferences.set_pressure(self.settings.unit_preferences.pressure.as_core_unit());
        preferences.set_flow_rate(self.settings.unit_preferences.flow_rate.as_core_unit());
        preferences
    }

    pub(crate) fn summary(&self) -> crate::PreferenceSummary {
        let settings = &self.settings;
        let units = &settings.unit_preferences;
        let config = &settings.connection_config;
        let (baud_index, protocol_index) =
            crate::ports::imported_selection(&config.baud_rate, config.protocol)
                .unwrap_or((-1, -1));
        crate::PreferenceSummary {
            baud_index,
            protocol_index,
            loaded: true,
            save_dtcs: settings.save_dtcs,
            auto_check_codes: settings.auto_check_codes,
            hide_notifications: settings.hide_notifications,
            show_partial_vin: settings.show_partial_vin,
            delete_logs_on_exit: settings.delete_logs_on_exit,
            auto_connect: settings.auto_connect,
            speed: units.speed.label().into(),
            distance: units.distance.label().into(),
            temperature: units.temperature.label().into(),
            torque: units.torque.label().into(),
            pressure: units.pressure.label().into(),
            flow_rate: units.flow_rate.label().into(),
        }
    }
}

impl LegacySpeedUnit {
    fn as_core_unit(self) -> Unit {
        match self {
            Self::KilometersPerHour => Unit::KilometersPerHour,
            Self::MilesPerHour => Unit::MilesPerHour,
        }
    }

    fn label(self) -> &'static str {
        self.as_core_unit().as_str()
    }
}

impl LegacyTemperatureUnit {
    fn as_core_unit(self) -> Unit {
        match self {
            Self::Celsius => Unit::Celsius,
            Self::Fahrenheit => Unit::Fahrenheit,
        }
    }

    fn label(self) -> &'static str {
        self.as_core_unit().as_str()
    }
}

impl LegacyDistanceUnit {
    fn as_core_unit(self) -> Unit {
        match self {
            Self::Kilometers => Unit::Kilometers,
            Self::Meters => Unit::Meters,
            Self::Miles => Unit::Miles,
            Self::Feet => Unit::Feet,
        }
    }

    fn label(self) -> &'static str {
        self.as_core_unit().as_str()
    }
}

impl LegacyTorqueUnit {
    fn as_core_unit(self) -> Unit {
        match self {
            Self::NewtonMeters => Unit::NewtonMeters,
            Self::FootPounds => Unit::FootPounds,
        }
    }

    fn label(self) -> &'static str {
        self.as_core_unit().as_str()
    }
}

impl LegacyPressureUnit {
    fn as_core_unit(self) -> Unit {
        match self {
            Self::KiloPascal => Unit::KiloPascal,
            Self::Pascal => Unit::Pascal,
            Self::Psi => Unit::PSI,
        }
    }

    fn label(self) -> &'static str {
        self.as_core_unit().as_str()
    }
}

impl LegacyFlowRateUnit {
    fn as_core_unit(self) -> Unit {
        match self {
            Self::LitresPerHour => Unit::LitresPerHour,
            Self::GallonsPerHour => Unit::GallonsPerHour,
        }
    }

    fn label(self) -> &'static str {
        self.as_core_unit().as_str()
    }
}

#[derive(Clone)]
pub(crate) struct PreferencesStore {
    config_directory: PathBuf,
}

impl PreferencesStore {
    #[cfg(test)]
    pub(crate) fn new(config_directory: PathBuf) -> Self {
        Self { config_directory }
    }

    pub(crate) fn for_current_user() -> Result<Self, PreferencesError> {
        app_config_directory()
            .map(|config_directory| Self { config_directory })
            .map_err(|_| PreferencesError::StorageUnavailable)
    }

    pub(crate) fn contains_destination(&self, parent: &Path) -> bool {
        self.config_directory
            .canonicalize()
            .map_or(true, |root| parent.starts_with(root))
    }

    pub(crate) fn load(&self) -> Result<Option<ExportedPreferences>, PreferencesError> {
        let path = self.config_directory.join(PREFERENCES_FILE);
        let Some(bytes) = read_optional_regular_file(&path)? else {
            return Ok(None);
        };
        ExportedPreferences::parse(&bytes)
            .map(Some)
            .map_err(|_| PreferencesError::CorruptSavedState)
    }

    pub(crate) fn load_ui_language(&self) -> Result<Option<UiLanguage>, PreferencesError> {
        let path = self.config_directory.join(UI_LANGUAGE_FILE);
        let Some(bytes) = read_optional_regular_file(&path)? else {
            return Ok(None);
        };
        SavedUiLanguage::parse(&bytes)
            .map(|saved| Some(saved.language))
            .map_err(|_| PreferencesError::CorruptSavedState)
    }

    pub(crate) fn save_ui_language(&self, language: UiLanguage) -> Result<(), PreferencesError> {
        ensure_config_directory(&self.config_directory)?;
        let path = self.config_directory.join(UI_LANGUAGE_FILE);
        if let Some(bytes) = read_optional_regular_file(&path)? {
            SavedUiLanguage::parse(&bytes).map_err(|_| PreferencesError::CorruptSavedState)?;
        }
        let bytes = serde_json::to_vec(&SavedUiLanguage::new(language))
            .map_err(|_| PreferencesError::Write)?;
        let staged = write_temporary(&self.config_directory, &bytes)?;
        replace_file(&staged, &path)?;
        sync_directory(&self.config_directory);
        Ok(())
    }

    fn optional_backup(&self) -> Result<Option<ExportedPreferences>, PreferencesError> {
        read_optional_regular_file(&self.config_directory.join(BACKUP_FILE))?
            .as_deref()
            .map(ExportedPreferences::parse)
            .transpose()
            .map_err(|_| PreferencesError::BackupUnavailable)
    }

    pub(crate) fn backup_available(&self) -> Result<bool, PreferencesError> {
        match self.optional_backup() {
            Ok(backup) => Ok(backup.is_some()),
            Err(PreferencesError::BackupUnavailable) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(super) fn read_backup(&self) -> Result<ExportedPreferences, PreferencesError> {
        self.optional_backup()?
            .ok_or(PreferencesError::BackupUnavailable)
    }

    #[cfg(test)]
    fn import_file(&self, path: &Path) -> Result<ExportedPreferences, PreferencesError> {
        self.apply_review(self.review_file(path)?)
    }

    #[cfg(test)]
    fn restore_backup(&self) -> Result<ExportedPreferences, PreferencesError> {
        self.apply_review(self.review_backup()?)
    }

    fn preserve_corrupt_current(&self) -> Result<(), PreferencesError> {
        let current_path = self.config_directory.join(PREFERENCES_FILE);
        match fs::symlink_metadata(&current_path) {
            Ok(metadata) if metadata.file_type().is_file() => {}
            Ok(_) => return Err(PreferencesError::CorruptSavedState),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(PreferencesError::Read),
        }

        let corrupted = match read_bounded_file(&current_path) {
            Ok(bytes) => ExportedPreferences::parse(&bytes).is_err(),
            Err(PreferencesError::TooLarge) => true,
            Err(error) => return Err(error),
        };
        if !corrupted {
            return Ok(());
        }

        for _ in 0..32 {
            let sequence = NEXT_TEMPORARY_FILE.fetch_add(1, Ordering::Relaxed);
            let recovery_path = self.config_directory.join(format!(
                ".preferences-corrupt-{}-{sequence}.bak",
                std::process::id()
            ));
            match fs::hard_link(&current_path, &recovery_path) {
                Ok(()) => {
                    if fs::remove_file(&current_path).is_err() {
                        let _ = fs::remove_file(&recovery_path);
                        return Err(PreferencesError::Write);
                    }
                    sync_directory(&self.config_directory);
                    return Ok(());
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(PreferencesError::Write),
            }
        }
        Err(PreferencesError::Write)
    }

    fn store(&self, preferences: &ExportedPreferences) -> Result<(), PreferencesError> {
        ensure_config_directory(&self.config_directory)?;
        let current_path = self.config_directory.join(PREFERENCES_FILE);
        let backup_path = self.config_directory.join(BACKUP_FILE);
        let current = read_optional_regular_file(&current_path)?;
        if let Some(bytes) = current.as_deref() {
            let saved = ExportedPreferences::parse(bytes)
                .map_err(|_| PreferencesError::CorruptSavedState)?;
            // Rotating an unchanged snapshot would discard the last distinct backup.
            if &saved == preferences {
                return Ok(());
            }
        }
        let bytes = serde_json::to_vec_pretty(preferences).map_err(|_| PreferencesError::Write)?;
        if bytes.len() as u64 > MAX_PREFERENCES_BYTES {
            return Err(PreferencesError::TooLarge);
        }

        let staged = write_temporary(&self.config_directory, &bytes)?;
        if let Some(previous) = current {
            let backup_stage = write_temporary(&self.config_directory, &previous)?;
            replace_file(&backup_stage, &backup_path)?;
        }
        replace_file(&staged, &current_path)?;
        sync_directory(&self.config_directory);
        Ok(())
    }
}

fn write_temporary(directory: &Path, bytes: &[u8]) -> Result<TemporaryFile, PreferencesError> {
    TemporaryFile::write(directory, bytes).map_err(|_| PreferencesError::Write)
}

fn replace_file(source: &TemporaryFile, destination: &Path) -> Result<(), PreferencesError> {
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => return Err(PreferencesError::Write),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(PreferencesError::Write),
    }
    fs::rename(source.path(), destination).map_err(|_| PreferencesError::Write)
}

fn ensure_config_directory(path: &Path) -> Result<(), PreferencesError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
        Ok(_) => Err(PreferencesError::StorageUnavailable),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let parent = path.parent().ok_or(PreferencesError::StorageUnavailable)?;
            fs::create_dir_all(parent).map_err(|_| PreferencesError::StorageUnavailable)?;
            #[cfg(unix)]
            {
                let mut builder = fs::DirBuilder::new();
                builder.mode(0o700);
                builder
                    .create(path)
                    .map_err(|_| PreferencesError::StorageUnavailable)?;
            }
            #[cfg(not(unix))]
            fs::DirBuilder::new()
                .create(path)
                .map_err(|_| PreferencesError::StorageUnavailable)?;
            match fs::symlink_metadata(path) {
                Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
                _ => Err(PreferencesError::StorageUnavailable),
            }
        }
        Err(_) => Err(PreferencesError::StorageUnavailable),
    }
}

fn read_optional_regular_file(path: &Path) -> Result<Option<Vec<u8>>, PreferencesError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => read_bounded_file(path).map(Some),
        Ok(_) => Err(PreferencesError::CorruptSavedState),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(PreferencesError::Read),
    }
}

fn read_bounded_file(path: &Path) -> Result<Vec<u8>, PreferencesError> {
    // Reject stable special files (including FIFOs) before opening them.
    // The byte cap alone cannot bound the time spent opening a special file.
    let metadata = fs::symlink_metadata(path).map_err(|_| PreferencesError::Read)?;
    if !metadata.file_type().is_file() {
        return Err(PreferencesError::Read);
    }
    if metadata.len() > MAX_PREFERENCES_BYTES {
        return Err(PreferencesError::TooLarge);
    }

    let file = File::open(path).map_err(|_| PreferencesError::Read)?;
    let metadata = file.metadata().map_err(|_| PreferencesError::Read)?;
    if !metadata.is_file() {
        return Err(PreferencesError::Read);
    }
    if metadata.len() > MAX_PREFERENCES_BYTES {
        return Err(PreferencesError::TooLarge);
    }
    let limit = MAX_PREFERENCES_BYTES + 1;
    let mut bytes = Vec::new();
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|_| PreferencesError::Read)?;
    if bytes.len() as u64 > MAX_PREFERENCES_BYTES {
        return Err(PreferencesError::TooLarge);
    }
    Ok(bytes)
}

fn sync_directory(path: &Path) {
    #[cfg(unix)]
    if let Ok(directory) = File::open(path) {
        let _ = directory.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(target_os = "windows")]
fn app_config_directory() -> io::Result<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA is unavailable"))?;
    if !base.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "APPDATA must be an absolute path",
        ));
    }
    Ok(base.join(APPLICATION_CONFIG_DIRECTORY))
}

#[cfg(target_os = "linux")]
fn app_config_directory() -> io::Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".config"))
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "XDG_CONFIG_HOME and HOME are unavailable",
            )
        })?;
    Ok(base.join(APPLICATION_CONFIG_DIRECTORY))
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn app_config_directory() -> io::Result<PathBuf> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "preferences storage is not configured for this platform",
    ))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    pub(crate) struct TestDirectory(pub(crate) PathBuf);

    impl TestDirectory {
        pub(crate) fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "obdium-preferences-{}-{}",
                std::process::id(),
                NEXT_TEST_DIRECTORY.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("create isolated test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn exported_settings() -> ExportedPreferences {
        ExportedPreferences::parse(
            br#"{
                "format":"obdium-legacy-preferences",
                "version":1,
                "settings":{
                    "saveDtcs":true,
                    "autoCheckCodes":false,
                    "autoConnect":true,
                    "hideNotifications":false,
                    "connectionConfig":{"protocol":6,"baudRate":"38400","serialPort":"COM4"},
                    "showPartialVin":false,
                    "deleteLogsOnExit":false,
                    "unitPreferences":{
                        "speed":"MilesPerHour",
                        "distance":"Miles",
                        "temperature":"Fahrenheit",
                        "torque":"FootPounds",
                        "pressure":"PSI",
                        "flowRate":"GallonsPerHour"
                    }
                }
            }"#,
        )
        .expect("valid legacy export")
    }

    pub(super) fn store(directory: &TestDirectory) -> PreferencesStore {
        PreferencesStore::new(directory.0.clone())
    }

    #[test]
    fn native_display_units_preserve_import_backup_and_language() {
        use display_units::DisplayUnits;
        let directory = TestDirectory::new();
        let store = store(&directory);
        let inherit = DisplayUnits::default();
        let first = DisplayUnits::from_indices(2, 1).unwrap();
        assert_eq!(store.load_display_units(), Ok(inherit));
        store.save_display_units(inherit, first).unwrap();
        assert!(!directory.0.join(PREFERENCES_FILE).exists());
        assert!(!directory.0.join(BACKUP_FILE).exists());
        assert_eq!(
            first.indices(),
            display_units::UnitIndices {
                speed: 2,
                temperature: 1,
                ..Default::default()
            }
        );
        assert_eq!(
            *first.apply(UnitPreferences::default()).speed(),
            Unit::MilesPerHour
        );
        assert_eq!(
            *first.apply(UnitPreferences::default()).temp(),
            Unit::Celsius
        );
        let mut imported = exported_settings();
        store.store(&imported).unwrap();
        imported.settings.auto_connect = false;
        store.store(&imported).unwrap();
        store
            .save_ui_language(UiLanguage::PortuguesePortugal)
            .unwrap();
        let snapshots = || {
            [PREFERENCES_FILE, BACKUP_FILE, UI_LANGUAGE_FILE]
                .map(|file| fs::read(directory.0.join(file)).unwrap())
        };
        let before = snapshots();
        let reopened = PreferencesStore::new(directory.0.clone());
        let base = reopened.load().unwrap().unwrap().native_unit_preferences();
        assert_eq!(reopened.load_display_units(), Ok(first));
        let partial = DisplayUnits::from_indices(1, 0).unwrap();
        reopened.save_display_units(first, partial).unwrap();
        let applied = reopened.load_display_units().unwrap().apply(base);
        assert_eq!(*applied.speed(), Unit::KilometersPerHour);
        assert_eq!(*applied.temp(), Unit::Fahrenheit);
        reopened.save_display_units(partial, inherit).unwrap();
        let reset = reopened.load_display_units().unwrap().apply(base);
        assert_eq!(*reset.speed(), Unit::MilesPerHour);
        assert_eq!(*reset.temp(), Unit::Fahrenheit);
        assert_eq!(snapshots(), before);
        assert_eq!(reopened.restore_backup().unwrap(), exported_settings());
        assert_eq!(reopened.load_display_units(), Ok(inherit));
    }

    #[test]
    fn ui_language_preference_is_versioned_and_round_trips() {
        let directory = TestDirectory::new();
        let store = store(&directory);

        assert_eq!(store.load_ui_language(), Ok(None));
        store
            .save_ui_language(UiLanguage::PortuguesePortugal)
            .expect("save PT-PT selection");
        assert_eq!(
            store.load_ui_language(),
            Ok(Some(UiLanguage::PortuguesePortugal))
        );
        store
            .save_ui_language(UiLanguage::English)
            .expect("replace with English selection");
        assert_eq!(store.load_ui_language(), Ok(Some(UiLanguage::English)));
    }

    #[test]
    fn corrupt_ui_language_is_preserved_and_refuses_replacement() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let path = directory.0.join(UI_LANGUAGE_FILE);
        let corrupt = b"{\"format\":\"unknown\",\"version\":1}";
        fs::write(&path, corrupt).expect("write corrupt preference fixture");

        assert_eq!(
            store.load_ui_language(),
            Err(PreferencesError::CorruptSavedState)
        );
        assert_eq!(
            store.save_ui_language(UiLanguage::PortuguesePortugal),
            Err(PreferencesError::CorruptSavedState)
        );
        assert_eq!(
            fs::read(path).expect("read preserved corrupt state"),
            corrupt
        );
    }

    #[test]
    fn invalid_language_shapes_are_preserved_on_selection() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let path = directory.0.join(UI_LANGUAGE_FILE);
        for invalid in [
            r#"["obdium-ui-language",1,"english"]"#,
            r#"{"format":"obdium-ui-language","version":1,"language":{"english":null}}"#,
            r#"{"format":"obdium-ui-language","version":1,"language":"english","language":"portuguese_portugal"}"#,
        ] {
            fs::write(&path, invalid).expect("write invalid language");
            let loaded = store.load_ui_language();
            let saved = store.save_ui_language(UiLanguage::PortuguesePortugal);
            assert_eq!(fs::read(&path).expect("preserved file"), invalid.as_bytes());
            assert_eq!(loaded, Err(PreferencesError::CorruptSavedState));
            assert_eq!(saved, Err(PreferencesError::CorruptSavedState));
        }
    }

    #[test]
    fn preference_import_requires_named_fields() {
        let settings = serde_json::to_value(exported_settings()).expect("valid preferences");
        let positional = serde_json::json!([EXPORT_FORMAT, EXPORT_VERSION, settings["settings"]]);
        assert_eq!(
            ExportedPreferences::parse(positional.to_string().as_bytes()),
            Err(PreferencesError::InvalidValues)
        );
    }

    #[test]
    fn rejects_positional_connection_tagged_units_and_trailing_documents() {
        let valid = serde_json::to_value(exported_settings()).expect("valid preferences");
        for (field, invalid) in [
            (
                "/settings/connectionConfig",
                serde_json::json!([6, "38400", "COM4"]),
            ),
            (
                "/settings/unitPreferences/speed",
                serde_json::json!({"MilesPerHour":null}),
            ),
        ] {
            let mut document = valid.clone();
            *document.pointer_mut(field).expect("fixture field") = invalid;
            assert_eq!(
                ExportedPreferences::parse(document.to_string().as_bytes()),
                Err(PreferencesError::InvalidValues)
            );
        }
        assert_eq!(
            ExportedPreferences::parse(format!("{valid} {{}}").as_bytes()),
            Err(PreferencesError::Malformed)
        );
    }

    #[test]
    fn ui_language_rejects_unsupported_versions_and_unknown_fields() {
        assert_eq!(
            SavedUiLanguage::parse(
                br#"{"format":"obdium-ui-language","version":2,"language":"english"}"#
            ),
            Err(PreferencesError::UnsupportedVersion)
        );
        assert_eq!(
            SavedUiLanguage::parse(
                br#"{"format":"obdium-ui-language","version":1,"language":"english","extra":true}"#
            ),
            Err(PreferencesError::InvalidValues)
        );
        assert_eq!(
            SavedUiLanguage::parse(
                br#"{"format":"obdium-ui-language","version":1,"language":"fr"}"#
            ),
            Err(PreferencesError::InvalidValues)
        );
    }

    #[test]
    fn imports_allowlisted_preferences_and_hides_serial_port_in_summary() {
        let preferences = exported_settings();
        let summary = preferences.summary();
        assert!(summary.loaded && summary.save_dtcs && summary.auto_connect);
        assert!(!summary.auto_check_codes);
        assert_eq!((summary.baud_index, summary.protocol_index), (0, 6));
        assert_eq!(summary.speed.as_str(), "mph");
        assert_eq!(summary.pressure.as_str(), "PSI");
        for label in [
            summary.speed,
            summary.distance,
            summary.temperature,
            summary.torque,
            summary.pressure,
            summary.flow_rate,
        ] {
            assert!(!label.contains("COM4"));
        }
    }

    #[test]
    fn unsupported_rate_retains_the_snapshot_but_neither_selector() {
        let mut preferences = exported_settings();
        preferences.settings.connection_config.baud_rate = "12345".into();
        preferences.validate().unwrap();
        let summary = preferences.summary();
        assert!(summary.loaded);
        assert_eq!((summary.baud_index, summary.protocol_index), (-1, -1));
        assert_eq!(summary.speed.as_str(), "mph");
        assert_eq!(preferences.settings.connection_config.baud_rate, "12345");
    }

    #[test]
    fn legacy_speed_and_temperature_units_map_to_native_preferences() {
        let native = exported_settings().native_unit_preferences();
        assert_eq!(*native.distance(), Unit::Miles);
        assert_eq!(*native.torque(), Unit::FootPounds);
        assert_eq!(*native.pressure(), Unit::PSI);
        assert_eq!(*native.flow_rate(), Unit::GallonsPerHour);
        let speed = obdium::scalar::Scalar::new(100.0, Unit::KilometersPerHour, Some(native));
        let temperature = obdium::scalar::Scalar::new(0.0, Unit::Celsius, Some(native));

        assert_eq!(speed.unit, Unit::MilesPerHour);
        assert!((speed.value - 62.13712).abs() < 0.001);
        assert_eq!(temperature.unit, Unit::Fahrenheit);
        assert!((temperature.value - 32.0).abs() < 0.001);
    }

    #[test]
    fn rejects_wrong_versions_unknown_fields_and_invalid_connection_values() {
        let valid = String::from_utf8(
            serde_json::to_vec(&exported_settings()).expect("serialize valid fixture"),
        )
        .expect("UTF-8 JSON");
        let unsupported = valid.replace("\"version\":1", "\"version\":2");
        assert_eq!(
            ExportedPreferences::parse(unsupported.as_bytes()),
            Err(PreferencesError::UnsupportedVersion)
        );
        let unknown = valid.replace("\"settings\":", "\"unexpected\":true,\"settings\":");
        assert_eq!(
            ExportedPreferences::parse(unknown.as_bytes()),
            Err(PreferencesError::InvalidValues)
        );
        let invalid_port = valid.replace("\"protocol\":6", "\"protocol\":255");
        assert_eq!(
            ExportedPreferences::parse(invalid_port.as_bytes()),
            Err(PreferencesError::InvalidValues)
        );
    }

    #[test]
    fn rejects_oversized_and_truncated_files() {
        assert_eq!(
            ExportedPreferences::parse(&vec![b' '; MAX_PREFERENCES_BYTES as usize + 1]),
            Err(PreferencesError::TooLarge)
        );
        assert_eq!(
            ExportedPreferences::parse(br#"{"format":"obdium-legacy-preferences""#),
            Err(PreferencesError::Malformed)
        );
    }

    #[test]
    fn accepts_legacy_distance_and_pressure_values_used_by_the_settings_ui() {
        let valid = String::from_utf8(
            serde_json::to_vec(&exported_settings()).expect("serialize valid fixture"),
        )
        .expect("UTF-8 JSON");
        let with_ui_values = valid
            .replace("\"distance\":\"Miles\"", "\"distance\":\"Feet\"")
            .replace("PSI", "Kilopascal");
        assert_eq!(
            ExportedPreferences::parse(with_ui_values.as_bytes())
                .expect("legacy UI selections are supported")
                .settings
                .unit_preferences
                .pressure
                .label(),
            "kPa"
        );
    }

    #[test]
    fn import_rejects_non_regular_and_oversized_files_without_saving() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let oversized = directory.0.join("oversized.json");
        File::create(&oversized)
            .unwrap()
            .set_len(MAX_PREFERENCES_BYTES + 1)
            .unwrap();

        assert_eq!(store.import_file(&directory.0), Err(PreferencesError::Read));
        assert_eq!(
            store.import_file(&oversized),
            Err(PreferencesError::TooLarge)
        );
        assert_eq!(store.load(), Ok(None));
        assert!(!store.backup_available().unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn import_rejects_symlink_and_socket_without_saving() {
        use std::os::unix::fs::symlink;
        use std::os::unix::net::UnixListener;

        let directory = TestDirectory::new();
        let store = store(&directory);
        let input = directory.0.join("input.json");
        let link = directory.0.join("link.json");
        let socket = directory.0.join("socket.json");
        fs::write(&input, serde_json::to_vec(&exported_settings()).unwrap()).unwrap();
        symlink(&input, &link).unwrap();
        let _listener = UnixListener::bind(&socket).unwrap();

        assert_eq!(store.import_file(&link), Err(PreferencesError::Read));
        assert_eq!(store.import_file(&socket), Err(PreferencesError::Read));
        assert_eq!(store.load(), Ok(None));
        assert!(!store.backup_available().unwrap());

        assert!(store.import_file(&input).is_ok());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn import_rejects_fifo_without_blocking_or_changing_saved_state() {
        use std::process::Command;
        use std::time::{Duration, Instant};

        const FIFO_ENV: &str = "OBDIUM_TEST_PREFERENCES_FIFO";

        // The child runs the potentially blocking operation. A marker prevents
        // a misconfigured test filter from passing without executing it.
        if let Some(path) = std::env::var_os(FIFO_ENV) {
            let fifo = PathBuf::from(path);
            let directory = fifo.parent().expect("FIFO test directory");
            let store = PreferencesStore::new(directory.to_path_buf());
            assert_eq!(store.import_file(&fifo), Err(PreferencesError::Read));
            fs::write(directory.join("fifo-rejected"), b"ok").unwrap();
            return;
        }

        let directory = TestDirectory::new();
        let store = store(&directory);
        let first = exported_settings();
        store.store(&first).unwrap();
        let mut second = first;
        second.settings.auto_connect = false;
        store.store(&second).unwrap();
        let current = directory.0.join(PREFERENCES_FILE);
        let backup = directory.0.join(BACKUP_FILE);
        let previous_current = fs::read(&current).unwrap();
        let previous_backup = fs::read(&backup).unwrap();

        let fifo = directory.0.join("input.json");
        assert!(Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("create FIFO")
            .success());

        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "preferences::tests::import_rejects_fifo_without_blocking_or_changing_saved_state",
                "--nocapture",
            ])
            .env(FIFO_ENV, &fifo)
            .spawn()
            .expect("start isolated FIFO regression");
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = child.try_wait().expect("poll FIFO regression") {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                child.wait().expect("reap blocked FIFO regression");
                panic!("preference import blocked on a FIFO without a writer");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(status.success());
        assert_eq!(fs::read(directory.0.join("fifo-rejected")).unwrap(), b"ok");
        assert_eq!(fs::read(current).unwrap(), previous_current);
        assert_eq!(fs::read(backup).unwrap(), previous_backup);
    }

    /// Contract with the legacy exporter: this file is produced byte for
    /// byte by frontend/scripts/legacy-preferences-export.mjs (checked in
    /// frontend/tests/legacy-preferences-export.test.mjs), so a format drift
    /// on either side fails a test instead of a user's migration.
    const LEGACY_EXPORT_V1: &[u8] =
        include_bytes!("../../../frontend/tests/fixtures/legacy-preferences-v1.json");

    #[test]
    fn legacy_exporter_output_migrates_and_rolls_back() {
        let directory = TestDirectory::new();
        let input = directory.0.join("legacy-export.json");
        fs::write(&input, LEGACY_EXPORT_V1).expect("write legacy export");
        let store = store(&directory);

        let migrated = store.import_file(&input).expect("import legacy export");
        assert_eq!(migrated, exported_settings_with_logs_deleted());
        assert_eq!(store.load().expect("load migrated"), Some(migrated.clone()));
        assert!(!store.backup_available().expect("no backup on first import"));

        let mut changed = migrated.clone();
        changed.settings.auto_connect = false;
        store.store(&changed).expect("change after migration");
        assert_eq!(store.restore_backup().expect("roll back"), migrated);
        assert_eq!(store.load().expect("load rolled back"), Some(migrated));
    }

    fn exported_settings_with_logs_deleted() -> ExportedPreferences {
        let mut expected = exported_settings();
        expected.settings.delete_logs_on_exit = true;
        expected
    }

    #[test]
    fn importing_a_file_persists_only_a_valid_bounded_snapshot() {
        let directory = TestDirectory::new();
        let input = directory.0.join("legacy-export.json");
        fs::write(
            &input,
            serde_json::to_vec(&exported_settings()).expect("serialize valid fixture"),
        )
        .expect("write input snapshot");

        let imported = store(&directory)
            .import_file(&input)
            .expect("import valid bounded snapshot");
        assert_eq!(
            store(&directory).load().expect("load saved state"),
            Some(imported)
        );
    }

    #[test]
    fn reimporting_equivalent_preferences_preserves_the_last_distinct_backup() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let path = directory.0.join("legacy.json");
        let first = exported_settings();
        let mut second = first.clone();
        second.settings.auto_connect = !first.settings.auto_connect;
        for snapshot in [&first, &second, &second] {
            fs::write(&path, serde_json::to_vec(snapshot).expect("encode")).expect("write export");
            assert_eq!(store.import_file(&path).as_ref(), Ok(snapshot));
        }
        assert_eq!(store.load(), Ok(Some(second.clone())));
        assert_eq!(store.restore_backup(), Ok(first));
        assert_eq!(store.restore_backup(), Ok(second));
    }

    #[test]
    fn replacement_keeps_the_previous_settings_in_a_recoverable_backup() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let first = exported_settings();
        store.store(&first).expect("write first settings");

        let mut second = first.clone();
        second.settings.auto_connect = false;
        store.store(&second).expect("replace with second settings");

        assert_eq!(store.load().expect("load current"), Some(second));
        assert!(store.backup_available().expect("inspect backup"));
        assert_eq!(
            ExportedPreferences::parse(
                &read_bounded_file(&directory.0.join(BACKUP_FILE)).expect("read backup")
            )
            .expect("valid backup"),
            first
        );
    }

    #[test]
    fn restore_backup_swaps_current_and_previous_settings_without_losing_either() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let first = exported_settings();
        store.store(&first).expect("write first settings");
        let mut second = first.clone();
        second.settings.auto_connect = false;
        store.store(&second).expect("write second settings");

        assert_eq!(store.restore_backup(), Ok(first.clone()));
        assert_eq!(store.load().expect("load restored"), Some(first));
        let backup_bytes = read_bounded_file(&directory.0.join(BACKUP_FILE)).expect("read backup");
        let backup = ExportedPreferences::parse(&backup_bytes).expect("valid backup");
        assert!(!backup.settings.auto_connect);
    }

    #[test]
    fn restore_keeps_a_corrupt_current_file_in_a_recovery_link() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let first = exported_settings();
        store.store(&first).expect("write first settings");
        let mut second = first.clone();
        second.settings.auto_connect = false;
        store.store(&second).expect("write second settings");
        fs::write(directory.0.join(PREFERENCES_FILE), b"corrupt").expect("corrupt current");

        assert_eq!(store.restore_backup(), Ok(first.clone()));
        assert_eq!(store.load().expect("load restored current"), Some(first));
        let recovery_file = fs::read_dir(&directory.0)
            .expect("read settings directory")
            .filter_map(Result::ok)
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".preferences-corrupt-")
            })
            .expect("corrupt file is retained");
        assert_eq!(
            fs::read(recovery_file.path()).expect("read preserved corrupt file"),
            b"corrupt"
        );
    }

    #[test]
    fn corrupt_existing_settings_block_replacement_and_remain_untouched() {
        let directory = TestDirectory::new();
        let current = directory.0.join(PREFERENCES_FILE);
        fs::write(&current, b"corrupt").expect("write corrupt user file");
        let error = store(&directory)
            .store(&exported_settings())
            .expect_err("corrupt file is not overwritten");
        assert_eq!(error, PreferencesError::CorruptSavedState);
        assert_eq!(fs::read(current).expect("read preserved file"), b"corrupt");
    }

    #[test]
    fn invalid_backup_cannot_replace_the_current_settings() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let first = exported_settings();
        store.store(&first).expect("write current settings");
        fs::write(directory.0.join(BACKUP_FILE), b"invalid").expect("write invalid backup");
        assert_eq!(
            store.restore_backup(),
            Err(PreferencesError::BackupUnavailable)
        );
        assert_eq!(store.load().expect("current remains"), Some(first));
    }

    #[test]
    fn failed_backup_replacement_preserves_the_current_snapshot() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let first = exported_settings();
        store.store(&first).expect("write current settings");
        fs::create_dir(directory.0.join(BACKUP_FILE)).expect("block backup replacement");

        let mut second = first.clone();
        second.settings.auto_connect = false;
        assert_eq!(store.store(&second), Err(PreferencesError::Write));
        assert_eq!(store.load().expect("current remains"), Some(first));
    }
}
