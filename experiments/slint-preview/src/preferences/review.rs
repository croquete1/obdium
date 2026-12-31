//! A migration is an explicit choice of one validated, in-memory snapshot.
//! No path, serial port or untrusted JSON is supplied by the UI at commit.
use super::{
    display_units::DisplayUnits, read_bounded_file, ExportedPreferences, PreferencesError,
    PreferencesStore,
};
use std::path::Path;

#[derive(PartialEq)]
struct Baseline {
    current: Result<Option<ExportedPreferences>, PreferencesError>,
    previous: Option<ExportedPreferences>,
    overrides: Result<DisplayUnits, PreferencesError>,
}

pub(crate) struct Review {
    before: Baseline,
    candidate: ExportedPreferences,
    restore: bool,
}

impl Review {
    pub(crate) fn snapshot(&self) -> &ExportedPreferences {
        &self.candidate
    }

    pub(crate) fn restores_backup(&self) -> bool {
        self.restore
    }

    pub(crate) fn local_units(&self) -> Option<DisplayUnits> {
        self.before.overrides.ok()
    }
}

impl PreferencesStore {
    fn baseline(&self) -> Result<Baseline, PreferencesError> {
        Ok(Baseline {
            current: self.load(),
            previous: self.optional_backup()?,
            overrides: self.load_display_units(),
        })
    }

    pub(crate) fn review_file(&self, path: &Path) -> Result<Review, PreferencesError> {
        let candidate = ExportedPreferences::parse(&read_bounded_file(path)?)?;
        let before = self.baseline()?;
        // An ordinary import must never replace a corrupt current file.
        before.current.as_ref().map_err(|e| *e)?;
        Ok(Review {
            before,
            candidate,
            restore: false,
        })
    }

    pub(crate) fn review_backup(&self) -> Result<Review, PreferencesError> {
        let before = self.baseline()?;
        let candidate = before
            .previous
            .clone()
            .ok_or(PreferencesError::BackupUnavailable)?;
        if let Err(error) = before.current {
            if !matches!(
                error,
                PreferencesError::CorruptSavedState | PreferencesError::TooLarge
            ) {
                return Err(error);
            }
        }
        Ok(Review {
            before,
            candidate,
            restore: true,
        })
    }

    pub(crate) fn apply_review(
        &self,
        review: Review,
    ) -> Result<ExportedPreferences, PreferencesError> {
        // Use the display-unit transaction lock because local overrides change
        // the impact the user just reviewed. Never lock while the dialog is open.
        self.with_unit_lock(|| {
            if self.baseline()? != review.before {
                return Err(PreferencesError::ReviewChanged);
            }
            if review.restore {
                self.preserve_corrupt_current()?;
            }
            self.store(&review.candidate)?;
            if self.load()?.as_ref() != Some(&review.candidate) {
                return Err(PreferencesError::ReviewChanged);
            }
            Ok(review.candidate)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{
        tests::{exported_settings, store, TestDirectory},
        BACKUP_FILE, PREFERENCES_FILE,
    };
    use std::fs;

    #[test]
    fn migration_review_commits_the_validated_copy_without_rereading_the_selected_path() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let source = directory.0.join("export.json");
        let first = exported_settings();
        fs::write(&source, serde_json::to_vec(&first).unwrap()).unwrap();
        let review = store.review_file(&source).unwrap();
        assert_eq!(store.load(), Ok(None));
        assert_eq!(store.backup_available(), Ok(false));
        let mut replaced = first.clone();
        replaced.settings.connection_config.serial_port = "COM8".to_owned();
        fs::write(&source, serde_json::to_vec(&replaced).unwrap()).unwrap();
        assert_eq!(store.apply_review(review), Ok(first.clone()));
        assert_eq!(store.load(), Ok(Some(first)));
        assert_eq!(store.backup_available(), Ok(false));
    }

    #[test]
    fn migration_review_rejects_changes_to_either_profile_even_if_the_public_summary_matches() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let first = exported_settings();
        store.store(&first).unwrap();
        let mut other = first.clone();
        other.settings.connection_config.serial_port = "COM6".to_owned();
        assert_eq!(other.summary(), first.summary());
        let review = store
            .review_file(&directory.0.join(PREFERENCES_FILE))
            .unwrap();
        // Keep the backup absent, so only the change in current is detectable.
        fs::write(
            directory.0.join(PREFERENCES_FILE),
            serde_json::to_vec(&other).unwrap(),
        )
        .unwrap();
        assert_eq!(
            store.apply_review(review),
            Err(PreferencesError::ReviewChanged)
        );
        assert_eq!(store.load(), Ok(Some(other.clone())));
        assert_eq!(store.backup_available(), Ok(false));
        store.store(&first).unwrap();
        let restore = store.review_backup().unwrap();
        assert_eq!(restore.snapshot(), &other);
        fs::write(
            directory.0.join(BACKUP_FILE),
            serde_json::to_vec(&first).unwrap(),
        )
        .unwrap();
        assert_eq!(
            store.apply_review(restore),
            Err(PreferencesError::ReviewChanged)
        );
        assert_eq!(store.load(), Ok(Some(first.clone())));
        assert_eq!(store.read_backup(), Ok(first));
    }

    #[test]
    fn migration_review_respects_unit_edits_and_another_writers_lock() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let source = directory.0.join("settings.json");
        let example = exported_settings();
        fs::write(&source, serde_json::to_vec(&example).unwrap()).unwrap();
        let first = store.review_file(&source).unwrap();
        let saved = DisplayUnits::from_indices(1, 1).unwrap();
        store
            .save_display_units(DisplayUnits::default(), saved)
            .unwrap();
        assert_eq!(
            store.apply_review(first),
            Err(PreferencesError::ReviewChanged)
        );
        assert_eq!(store.load_display_units(), Ok(saved));
        let second = store.review_file(&source).unwrap();
        store
            .with_unit_lock(|| {
                assert_eq!(
                    store.apply_review(second),
                    Err(PreferencesError::StorageUnavailable)
                );
                Ok(())
            })
            .unwrap();
        assert_eq!(store.load(), Ok(None));
        assert_eq!(
            store.apply_review(store.review_file(&source).unwrap()),
            Ok(example)
        );
        assert_eq!(store.load_display_units(), Ok(saved));
    }

    #[test]
    fn migration_review_never_rotates_over_an_unreadable_backup() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let first = exported_settings();
        store.store(&first).unwrap();
        let source = directory.0.join("settings.json");
        let mut next = first.clone();
        next.settings.auto_connect = false;
        fs::write(&source, serde_json::to_vec(&next).unwrap()).unwrap();
        let review = store.review_file(&source).unwrap();
        let backup = directory.0.join(BACKUP_FILE);
        fs::write(&backup, b"{").unwrap();
        assert_eq!(
            store.apply_review(review),
            Err(PreferencesError::BackupUnavailable)
        );
        assert_eq!(
            store.review_backup().err(),
            Some(PreferencesError::BackupUnavailable)
        );
        assert_eq!(
            store.review_file(&source).err(),
            Some(PreferencesError::BackupUnavailable)
        );
        assert_eq!(store.load(), Ok(Some(first)));
        assert_eq!(fs::read(&backup).unwrap(), b"{");
    }
}
