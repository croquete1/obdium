//! Settings imports have a read-only review phase. Slint receives the public
//! fields only. The validated candidate remains in Rust until confirmation.
pub(super) mod portable;

use crate::{
    display_preferences, import_dialog,
    preferences::{display_units::DisplayUnits, review::Review, ExportedPreferences},
    preferences_error_status, render_preferences, ImportPicker, PreferenceReview, PreferencesError,
    PreferencesStore, PreviewWindow, UiStatus, UnitImpact, UnitPreferences,
};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

struct Controller {
    store: Rc<Option<PreferencesStore>>,
    units: Rc<display_preferences::State>,
    pending: Cell<Option<Review>>,
}

pub(crate) fn impact(
    current: UnitPreferences,
    candidate: &ExportedPreferences,
    overrides: Option<DisplayUnits>,
    restore: bool,
) -> PreferenceReview {
    let source = candidate.native_unit_preferences();
    let choices = overrides.unwrap_or_default();
    let next = choices.apply(source);
    let local = choices.indices();
    let units = |group: &UnitPreferences| {
        [
            group.speed().as_str(),
            group.temp().as_str(),
            group.distance().as_str(),
            group.torque().as_str(),
            group.pressure().as_str(),
            group.flow_rate().as_str(),
        ]
    };
    let rows = units(&current)
        .into_iter()
        .zip(units(&source))
        .zip(units(&next))
        .zip([
            local.speed,
            local.temperature,
            local.distance,
            local.torque,
            local.pressure,
            local.flow_rate,
        ])
        .map(|(((before, imported), after), index)| UnitImpact {
            before: before.into(),
            imported: imported.into(),
            after: after.into(),
            local: index > 0,
        })
        .collect::<Vec<_>>();
    PreferenceReview {
        conflicts: rows
            .iter()
            .filter(|row| row.local && row.imported != row.after)
            .count() as i32,
        changes: rows.iter().filter(|row| row.before != row.after).count() as i32,
        rows: ModelRc::new(VecModel::from(rows)),
        candidate: candidate.summary(),
        overrides_unreadable: overrides.is_none(),
        restore,
    }
}

impl Controller {
    fn reset(&self, ui: &PreviewWindow) {
        self.pending.take();
        ui.set_restore_preferences_confirmed(false);
        ui.set_preference_review(PreferenceReview::default());
    }

    fn failure(&self, ui: &PreviewWindow, error: PreferencesError) {
        // A bad selection is not evidence that the stored profile disappeared.
        // Re-read the actual persisted state, including local overrides.
        render_preferences(ui, self.store.as_ref().as_ref(), true, &self.units);
        ui.set_preference_operation(preferences_error_status(error));
    }

    fn review(&self, ui: &PreviewWindow, path: Option<&Path>) {
        self.reset(ui);
        ui.set_preference_operation(UiStatus::None);
        if ui.get_current_destination() != 6 {
            return;
        }
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let request = match path {
            Some(path) if ui.get_preferences_import_available() => store.review_file(path),
            None if ui.get_preferences_backup_available() => store.review_backup(),
            _ => return,
        };
        match request {
            Ok(review) => {
                if ui.get_empty_import() == ImportPicker::Preferences {
                    ui.set_empty_import(ImportPicker::None);
                }
                let public = impact(
                    self.units.get(),
                    review.snapshot(),
                    review.local_units(),
                    review.restores_backup(),
                );
                self.pending.set(Some(review));
                ui.set_preference_review(public);
                ui.invoke_focus_review();
            }
            Err(error) => {
                self.failure(ui, error);
                ui.invoke_focus_migration();
            }
        }
    }

    fn confirm(&self, ui: &PreviewWindow, restore: bool) {
        let consent = ui.get_restore_preferences_confirmed();
        let pending = self.pending.take();
        self.reset(ui);
        let (Some(review), Some(store)) = (pending, self.store.as_ref()) else {
            return;
        };
        if ui.get_current_destination() != 6
            || review.restores_backup() != restore
            || (restore && !consent)
        {
            return;
        }
        match store.apply_review(review) {
            Err(error) => self.failure(ui, error),
            Ok(saved) => {
                render_preferences(ui, Some(store), true, &self.units);
                let result = if ui.get_preference_summary() != saved.summary() {
                    UiStatus::PreferencesReviewChanged
                } else if restore {
                    UiStatus::PreferencesRestored
                } else {
                    UiStatus::PreferencesImported
                };
                ui.set_preference_operation(result);
            }
        }
        ui.invoke_focus_migration();
    }
}

pub(super) fn configure(
    ui: &PreviewWindow,
    store: &Rc<Option<PreferencesStore>>,
    units: &Rc<display_preferences::State>,
) {
    configure_with_picker(ui, store, units, |ui| {
        import_dialog::pick(ui, ImportPicker::Preferences)
    });
}

fn configure_with_picker(
    ui: &PreviewWindow,
    store: &Rc<Option<PreferencesStore>>,
    units: &Rc<display_preferences::State>,
    pick: impl Fn(&PreviewWindow) -> Option<std::path::PathBuf> + 'static,
) {
    let controller = Rc::new(Controller {
        store: Rc::clone(store),
        units: Rc::clone(units),
        pending: Cell::new(None),
    });

    let owner = Rc::clone(&controller);
    let weak = ui.as_weak();
    ui.on_import_preferences(move || {
        let Some(ui) = weak.upgrade() else { return };
        owner.reset(&ui);
        ui.set_preference_operation(UiStatus::None);
        if ui.get_current_destination() != 6
            || !ui.get_preferences_import_available()
            || owner.store.is_none()
        {
            return;
        }
        if let Some(path) = pick(&ui) {
            owner.review(&ui, Some(&path));
        }
    });

    let owner = Rc::clone(&controller);
    let weak = ui.as_weak();
    ui.on_review_backup(move || {
        if let Some(ui) = weak.upgrade() {
            owner.review(&ui, None);
        }
    });

    let owner = Rc::clone(&controller);
    let weak = ui.as_weak();
    ui.on_cancel_preferences(move || {
        if let Some(ui) = weak.upgrade() {
            owner.reset(&ui);
        }
    });

    let owner = Rc::clone(&controller);
    let weak = ui.as_weak();
    ui.on_apply_preferences(move || {
        if let Some(ui) = weak.upgrade() {
            owner.confirm(&ui, false);
        }
    });

    let weak = ui.as_weak();
    ui.on_restore_preferences(move || {
        if let Some(ui) = weak.upgrade() {
            controller.confirm(&ui, true);
        }
    });
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::{core_boundary_tests::headless_window, imported_connection};
    use slint::Model;
    use std::{fs, path::PathBuf};

    struct Settings {
        ui: PreviewWindow,
        store: Rc<Option<PreferencesStore>>,
        source: PathBuf,
        _temp: crate::preferences::tests::TestDirectory,
    }

    impl Settings {
        fn open() -> Self {
            let temp = crate::preferences::tests::TestDirectory::new();
            let store = Rc::new(Some(PreferencesStore::new(temp.0.clone())));
            let ui = headless_window();
            let units = Rc::new(display_preferences::State::default());
            imported_connection::configure(&ui);
            ui.invoke_prepare_visual_evidence(6, 1, true, true, false);
            ui.window().set_size(slint::LogicalSize::new(960., 540.));
            ui.show().unwrap();
            let source = temp.0.join("legacy.json");
            let path = source.clone();
            configure_with_picker(&ui, &store, &units, move |_| Some(path.clone()));
            store
                .as_ref()
                .as_ref()
                .unwrap()
                .save_display_units(
                    DisplayUnits::default(),
                    DisplayUnits::from_indices(1, 1).unwrap(),
                )
                .unwrap();
            render_preferences(&ui, store.as_ref().as_ref(), true, &units);
            let result = Self {
                ui,
                store,
                source,
                _temp: temp,
            };
            result.select(&imported_connection::synthetic_preferences().unwrap());
            result
        }

        fn saved(&self) -> &PreferencesStore {
            self.store.as_ref().as_ref().unwrap()
        }

        fn select(&self, candidate: &ExportedPreferences) {
            fs::write(&self.source, serde_json::to_vec(candidate).unwrap()).unwrap();
            self.ui.invoke_import_preferences();
        }
    }

    impl Drop for Settings {
        fn drop(&mut self) {
            self.ui.hide().unwrap();
        }
    }

    #[test]
    fn migration_review_keeps_the_six_rows_and_decision_buttons_visible_in_a_compact_window() {
        let view = Settings::open();
        let ui = &view.ui;
        for language in [
            crate::UiLanguage::English,
            crate::UiLanguage::PortuguesePortugal,
        ] {
            crate::apply_ui_language(ui, language).unwrap();
            for restore in [false, true] {
                let mut review = ui.get_preference_review();
                review.restore = restore;
                ui.set_preferences_backup_available(true);
                ui.set_preference_review(review);
                ui.invoke_focus_review();
                slint::platform::update_timers_and_animations();
                ui.window().take_snapshot().unwrap();
                assert!(ui.get_page_fits());
                assert!(
                    ui.get_review_notice_overflow() <= 1.,
                    "{language:?} restore={restore}, privacy overflow {} px",
                    ui.get_review_notice_overflow()
                );
                assert!(
                    ui.invoke_review_width_overflow() <= 1.,
                    "{language:?} restore={restore}, horizontal overflow {} px",
                    ui.invoke_review_width_overflow()
                );
                assert!(
                    ui.get_preference_review_fits(),
                    "{language:?}, restore={restore}, table overflow {} px, reference overflow {} px",
                    ui.get_review_table_overflow(),ui.get_review_reference_overflow()
                );
            }
        }
    }

    #[test]
    fn backup_review_reflows_while_open_without_confirming_or_hiding_the_reference() {
        let view = Settings::open();
        let ui = &view.ui;
        let mut review = ui.get_preference_review();
        review.restore = true;
        ui.set_preferences_backup_available(true);
        ui.set_preference_review(review);
        ui.invoke_focus_review();
        for (width, height, language) in [
            (1440., 810., crate::UiLanguage::English),
            (960., 540., crate::UiLanguage::PortuguesePortugal),
            (1024., 576., crate::UiLanguage::PortuguesePortugal),
            (960., 540., crate::UiLanguage::English),
        ] {
            ui.window().set_size(slint::LogicalSize::new(width, height));
            crate::apply_ui_language(ui, language).unwrap();
            slint::platform::update_timers_and_animations();
            ui.window().take_snapshot().unwrap();
            assert!(ui.get_preference_review_fits(), "{width} {language:?}");
            assert!(ui.invoke_review_width_overflow() <= 1.);
            assert!(!ui.get_restore_preferences_confirmed());
            assert!(ui.get_preference_review().restore);
        }
    }

    #[test]
    fn migration_review_marks_only_the_changed_rows_at_the_start_of_the_table() {
        let view = Settings::open();
        let ui = &view.ui;
        slint::platform::update_timers_and_animations();
        let snapshot = ui.window().take_snapshot().unwrap();
        let x = ui.get_review_table_left().round() as usize + 1;
        let y = ui.get_review_table_top().round() as usize;
        let height = ui.get_review_table_height().round() as usize;
        let markers = snapshot
            .as_bytes()
            .chunks_exact(snapshot.width() as usize * 4)
            .skip(y)
            .take(height)
            .map(|row| row[x * 4..x * 4 + 4] == [0x16, 0x66, 0x75, 0xff])
            .collect::<Vec<_>>();
        let runs: Vec<_> = markers
            .split(|on| !on)
            .filter(|run| !run.is_empty())
            .map(<[_]>::len)
            .collect();
        assert_eq!(
            runs.len(),
            4,
            "Expected four distinct markers at the left edge: {runs:?}"
        );
        assert!(runs.iter().all(|length| *length >= 20));
        assert!(markers[..height * 3 / 7].iter().all(|on| !on));
    }

    #[test]
    fn migration_review_reports_the_effective_six_units_and_does_not_connect() {
        let view = Settings::open();
        let ui = &view.ui;
        assert!(ui.get_review_active());
        let review = ui.get_preference_review();
        assert_eq!(review.rows.row_count(), 6);
        assert_eq!(review.changes, 4);
        assert_eq!(review.conflicts, 2);
        for (index, row) in review.rows.iter().enumerate() {
            assert_ne!(row.before, row.imported, "{index}");
            assert_eq!(row.local, index < 2);
            assert_eq!(row.after, if row.local { row.before } else { row.imported });
        }
        assert!(review.candidate.auto_connect);
        assert_eq!(view.saved().load(), Ok(None));
        assert!(!ui.get_preference_summary().loaded);
        ui.invoke_apply_preferences();
        assert_eq!(ui.get_preference_operation(), UiStatus::PreferencesImported);
        assert_eq!(ui.get_preference_summary(), review.candidate);
        assert_eq!(ui.get_port_index(), -1);
        assert_eq!(ui.get_protocol_index(), 0);
        assert_eq!(ui.get_baud_index(), 0);
        assert!(!ui.get_review_active());
        assert_eq!(
            view.saved().load_display_units().unwrap(),
            DisplayUnits::from_indices(1, 1).unwrap()
        );
    }

    #[test]
    fn migration_review_cancels_on_navigation_and_rejects_repeated_or_mismatched_confirmations() {
        let view = Settings::open();
        let ui = &view.ui;
        ui.invoke_cancel_preferences();
        ui.invoke_apply_preferences();
        assert!(!ui.get_review_active());
        assert_eq!(view.saved().load(), Ok(None));
        ui.invoke_import_preferences();
        ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
        ui.invoke_prepare_visual_evidence(6, 1, true, true, false);
        assert!(!ui.get_review_active());
        ui.invoke_apply_preferences();
        assert_eq!(view.saved().load(), Ok(None));
        ui.invoke_import_preferences();
        ui.set_restore_preferences_confirmed(true);
        ui.invoke_restore_preferences();
        assert_eq!(view.saved().load(), Ok(None));
        assert!(!ui.get_restore_preferences_confirmed());
        ui.invoke_import_preferences();
        view.saved()
            .save_display_units(
                DisplayUnits::from_indices(1, 1).unwrap(),
                DisplayUnits::default(),
            )
            .unwrap();
        ui.invoke_apply_preferences();
        assert_eq!(
            ui.get_preference_operation(),
            UiStatus::PreferencesReviewChanged
        );
        assert!(!ui.get_review_active());
        ui.invoke_apply_preferences();
        assert_eq!(view.saved().load(), Ok(None));
    }

    #[test]
    fn migration_review_rejects_bad_selection_without_hiding_the_saved_connection_or_losing_drafts()
    {
        let view = Settings::open();
        let ui = &view.ui;
        ui.invoke_apply_preferences();
        let summary = ui.get_preference_summary();
        let data = view.saved().load().unwrap().unwrap();
        ui.set_speed_choice(2);
        assert!(ui.get_units_dirty());
        fs::write(&view.source, b"{").unwrap();
        ui.invoke_import_preferences();
        assert_eq!(
            ui.get_preference_operation(),
            UiStatus::PreferencesMalformed
        );
        assert!(!ui.get_review_active());
        assert_eq!(
            ui.get_preferences_status_key(),
            UiStatus::PreferencesSnapshotLoaded
        );
        assert_eq!(ui.get_preference_summary(), summary);
        assert_eq!(view.saved().load(), Ok(Some(data)));
        assert_eq!(ui.get_speed_choice(), 2);
        assert!(ui.get_units_dirty());
        ui.invoke_apply_preferences();
        assert_eq!(view.saved().backup_available(), Ok(false));
    }

    fn verify_profile_position(ui: &PreviewWindow, step: &str) {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        assert!(
            ui.get_migration_current()
                && ui.get_migration_top() >= -1.
                && ui.get_migration_overflow() <= 1.,
            "{step}, selected {}, offset {}, import at {}, six units overflow {}",
            ui.get_migration_current(),
            ui.get_migration_misalignment(),
            ui.get_migration_top(),
            ui.get_migration_overflow()
        );
    }

    #[test]
    fn migration_review_reveals_both_rows_on_the_first_import_and_after_restore() {
        let view = Settings::open();
        let ui = &view.ui;
        ui.invoke_prepare_visual_evidence(6, 1, false, true, false);
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        ui.invoke_apply_preferences();
        assert!(ui.get_preference_summary().loaded);
        verify_profile_position(ui, "first import");

        crate::apply_ui_language(ui, crate::UiLanguage::PortuguesePortugal).unwrap();
        view.select(&crate::preferences::tests::exported_settings());
        ui.invoke_apply_preferences();
        verify_profile_position(ui, "second import");
        ui.invoke_review_backup();
        ui.set_restore_preferences_confirmed(true);
        ui.invoke_restore_preferences();
        verify_profile_position(ui, "restored");
        ui.invoke_prepare_visual_evidence(6, 2, true, true, false);
        ui.invoke_focus_migration();
        verify_profile_position(ui, "both panels");
    }

    #[test]
    fn migration_review_shows_the_error_and_saved_profile_without_scrolling_after_bad_input() {
        let view = Settings::open();
        let ui = &view.ui;
        ui.invoke_apply_preferences();
        let profile = ui.get_preference_summary();
        assert!(profile.loaded);
        fs::write(&view.source, b"{").unwrap();
        for language in [
            crate::UiLanguage::English,
            crate::UiLanguage::PortuguesePortugal,
        ] {
            crate::apply_ui_language(ui, language).unwrap();
            for (width, height, open) in [
                (960., 540., true),
                (960., 540., false),
                (1440., 900., false),
            ] {
                ui.window().set_size(slint::LogicalSize::new(width, height));
                ui.set_preference_operation(UiStatus::PreferencesImported);
                ui.invoke_prepare_visual_evidence(6, 1, open, true, false);
                slint::platform::update_timers_and_animations();
                ui.window().take_snapshot().unwrap();
                ui.invoke_import_preferences();
                slint::platform::update_timers_and_animations();
                ui.window().take_snapshot().unwrap();
                assert_eq!(
                    ui.get_preference_operation(),
                    UiStatus::PreferencesMalformed
                );
                assert_eq!(ui.get_preference_summary(), profile);
                verify_profile_position(ui, &format!("{language:?} at {width}, open={open}"));
            }
        }
    }

    #[test]
    fn migration_review_requires_fresh_consent_for_the_specific_backup() {
        let view = Settings::open();
        let ui = &view.ui;
        ui.invoke_apply_preferences();
        let first = ui.get_preference_summary();
        let next = crate::preferences::tests::exported_settings();
        view.select(&next);
        assert_eq!(ui.get_preference_summary(), first);
        ui.invoke_apply_preferences();
        assert_eq!(ui.get_preference_summary(), next.summary());
        assert!(ui.get_preferences_backup_available());
        ui.invoke_review_backup();
        assert!(ui.get_preference_review().restore);
        assert_eq!(ui.get_preference_review().candidate, first);
        ui.set_restore_preferences_confirmed(true);
        ui.invoke_cancel_preferences();
        ui.invoke_review_backup();
        assert!(!ui.get_restore_preferences_confirmed());
        ui.invoke_restore_preferences();
        assert_eq!(view.saved().load(), Ok(Some(next.clone())));
        ui.invoke_review_backup();
        ui.set_restore_preferences_confirmed(true);
        ui.invoke_restore_preferences();
        assert_eq!(ui.get_preference_operation(), UiStatus::PreferencesRestored);
        assert_eq!(ui.get_preference_summary(), first);
        assert_eq!(view.saved().read_backup(), Ok(next));
        assert!(!ui.get_restore_preferences_confirmed());
        assert!(!ui.get_review_active());
    }
}
