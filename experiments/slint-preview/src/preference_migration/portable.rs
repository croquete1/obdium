//! A portable profile is derived from saved Rust settings, never UI text.
use super::{display_preferences, ExportedPreferences, PreferencesStore, PreviewWindow};
use crate::{
    report_export::{self, Export},
    ReportStatus,
};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

const MAX_SELECTION: Duration = Duration::from_secs(300);

fn save(
    store: &PreferencesStore,
    profile: &ExportedPreferences,
    started: Instant,
    pick: impl FnOnce() -> Option<PathBuf>,
) -> Result<(), ReportStatus> {
    let current = || {
        started.elapsed() < MAX_SELECTION
            && store
                .load()
                .ok()
                .zip(store.load_display_units().ok())
                .and_then(|(saved, units)| units.transfer(saved))
                .as_ref()
                == Some(profile)
    };
    if !current() {
        return Err(ReportStatus::Expired);
    }
    let path = pick().ok_or(ReportStatus::Cancelled)?;
    let path = report_export::destination(&path, "json").ok_or(ReportStatus::Invalid)?;
    if store.contains_destination(path.parent().ok_or(ReportStatus::Invalid)?) {
        return Err(ReportStatus::Invalid);
    }
    let bytes = serde_json::to_vec_pretty(profile).map_err(|_| ReportStatus::Failed)?;
    if ExportedPreferences::parse(&bytes).as_ref() != Ok(profile) {
        return Err(ReportStatus::Failed);
    }
    if !current() {
        return Err(ReportStatus::Expired);
    }
    report_export::publish(&path, &bytes, current)
}

struct Pending {
    _parent: Rc<()>,
    worker: std::thread::JoinHandle<Result<(), ReportStatus>>,
}

impl Pending {
    fn start(
        exports: &mut Export,
        task: impl FnOnce() -> Result<(), ReportStatus> + Send + 'static,
    ) -> Result<Self, ReportStatus> {
        let parent = exports.reserve_picker().ok_or(ReportStatus::Failed)?;
        let worker = std::thread::Builder::new()
            .name("profile-export".into())
            .spawn(task)
            .map_err(|_| ReportStatus::Failed)?;
        Ok(Self {
            _parent: parent,
            worker,
        })
    }

    fn finish(self) -> ReportStatus {
        match self.worker.join() {
            Ok(Ok(())) => ReportStatus::Saved,
            Ok(Err(status)) => status,
            Err(_) => ReportStatus::Unverified,
        }
    }
}

#[derive(Default)]
pub(crate) struct Transfer(RefCell<Option<Pending>>);

impl Transfer {
    pub(crate) fn poll(&self, ui: &PreviewWindow) {
        if self
            .0
            .borrow()
            .as_ref()
            .is_some_and(|job| job.worker.is_finished())
        {
            let job = self.0.take();
            if let Some(job) = job {
                ui.set_portable_save_status(job.finish());
            }
        }
    }
}

pub(crate) fn attach(
    ui: &PreviewWindow,
    store: &Rc<Option<PreferencesStore>>,
    units: &Rc<display_preferences::State>,
    exports: &Rc<RefCell<Export>>,
) -> Rc<Transfer> {
    attach_with_picker(ui, store, units, exports, |ui| {
        let picker = report_export::dialog(ui)
            .add_filter("JSON", &["json"])
            .set_file_name("obdium-preferences.json");
        move || picker.save_file()
    })
}

fn attach_with_picker<F>(
    ui: &PreviewWindow,
    store: &Rc<Option<PreferencesStore>>,
    units: &Rc<display_preferences::State>,
    exports: &Rc<RefCell<Export>>,
    picker: impl Fn(&PreviewWindow) -> F + 'static,
) -> Rc<Transfer>
where
    F: FnOnce() -> Option<PathBuf> + Send + 'static,
{
    let transfer = Rc::new(Transfer::default());
    let pending = Rc::clone(&transfer);
    let store = Rc::clone(store);
    let units = Rc::clone(units);
    let exports = Rc::clone(exports);
    let weak = ui.as_weak();
    ui.on_save_portable_profile(move || {
        let Some(ui) = weak.upgrade() else { return };
        if ui.get_current_destination() != 6
            || ui.get_review_active()
            || ui.get_units_dirty()
            || exports.borrow().busy()
        {
            return;
        }
        let (Some(store), Some(profile)) = (store.as_ref().clone(), units.portable()) else {
            ui.set_portable_save_status(ReportStatus::Expired);
            return;
        };
        let pick = picker(&ui);
        let started = Instant::now();
        let job = Pending::start(&mut exports.borrow_mut(), move || {
            save(&store, &profile, started, pick)
        });
        match job {
            Ok(job) => {
                pending.0.replace(Some(job));
                ui.set_portable_save_status(ReportStatus::Choosing);
            }
            Err(status) => ui.set_portable_save_status(status),
        }
    });
    transfer
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::preferences::{
        display_units::{DisplayUnits, UnitIndices},
        tests::{exported_settings, TestDirectory},
    };
    use std::fs;

    fn setup() -> (TestDirectory, PreferencesStore, ExportedPreferences) {
        let temp = TestDirectory::new();
        let store = PreferencesStore::new(temp.0.join("settings"));
        let source = temp.0.join("source.json");
        let profile = exported_settings();
        fs::write(&source, serde_json::to_vec(&profile).unwrap()).unwrap();
        store
            .apply_review(store.review_file(&source).unwrap())
            .unwrap();
        let units = DisplayUnits::from_form(UnitIndices {
            speed: 1,
            temperature: 1,
            distance: 2,
            torque: 1,
            pressure: 2,
            flow_rate: 1,
        })
        .unwrap();
        store
            .save_display_units(DisplayUnits::default(), units)
            .unwrap();
        let expected = units.apply(profile.native_unit_preferences());
        let portable = units.portable(profile);
        assert_eq!(portable.native_unit_preferences(), expected);
        (temp, store, portable)
    }

    #[test]
    fn settings_export_respects_unsaved_edits_and_uses_the_rendered_profile() {
        let (temp, store, profile) = setup();
        let store = Rc::new(Some(store));
        let units = Rc::new(display_preferences::State::default());
        let exports = Rc::new(RefCell::new(Export::default()));
        let ui = crate::core_boundary_tests::headless_window();
        ui.invoke_prepare_visual_evidence(6, 1, true, true, false);
        ui.show().unwrap();
        crate::render_preferences(&ui, store.as_ref().as_ref(), true, &units);
        assert_eq!(units.portable(), Some(profile.clone()));
        let file = temp.0.join("portable.json");
        let target = file.clone();
        let transfer = attach_with_picker(&ui, &store, &units, &exports, move |_| {
            let path = target.clone();
            move || Some(path)
        });
        ui.set_speed_choice(2);
        assert!(ui.get_units_dirty());
        ui.invoke_save_portable_profile();
        assert!(!exports.borrow().busy());
        assert!(!file.exists());
        ui.invoke_discard_unit_changes();
        ui.invoke_save_portable_profile();
        assert_eq!(ui.get_portable_save_status(), ReportStatus::Choosing);
        assert!(exports.borrow().busy());
        ui.invoke_save_portable_profile();
        let job = transfer.0.take().unwrap();
        assert_eq!(job.finish(), ReportStatus::Saved);
        assert_eq!(
            ExportedPreferences::parse(&fs::read(file).unwrap()).unwrap(),
            profile
        );
        assert!(!exports.borrow().busy());
        ui.hide().unwrap();
    }

    #[test]
    fn portable_copy_round_trips_without_identifiers_or_altering_the_source() {
        let (temp, store, profile) = setup();
        let path = temp.0.join("transfer.json");
        let target = path.clone();
        let original = store.clone();
        let mut export = Export::default();
        let job = Pending::start(&mut export, move || {
            save(&original, &profile, Instant::now(), || Some(target))
        })
        .unwrap();
        assert!(export.busy());
        assert!(export.reserve_picker().is_none());
        assert_eq!(job.finish(), ReportStatus::Saved);
        assert!(!export.busy());
        let bytes = fs::read(&path).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["settings"]["connectionConfig"]["serialPort"], "");
        assert_eq!(json["settings"]["autoConnect"], false);
        assert_eq!(json["settings"]["connectionConfig"]["protocol"], 6);
        assert_eq!(json["settings"]["connectionConfig"]["baudRate"], "38400");
        assert!(!String::from_utf8_lossy(&bytes).contains("COM4"));
        let second = PreferencesStore::new(temp.0.join("second"));
        let review = second.review_file(&path).unwrap();
        assert!(second.load().unwrap().is_none());
        let imported = second.apply_review(review).unwrap();
        assert_eq!(
            imported.native_unit_preferences(),
            store
                .load_display_units()
                .unwrap()
                .apply(exported_settings().native_unit_preferences())
        );
        assert_eq!(store.load().unwrap(), Some(exported_settings()));
        assert!(!store.backup_available().unwrap());
        assert_eq!(
            save(&store, &imported, Instant::now(), || Some(path.clone())),
            Err(ReportStatus::Occupied)
        );
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn native_units_transfer_without_a_legacy_snapshot_and_fail_closed_on_corruption() {
        let temp = TestDirectory::new();
        let store = PreferencesStore::new(temp.0.join("native"));
        let ui = crate::core_boundary_tests::headless_window();
        let state = display_preferences::State::default();
        crate::render_preferences(&ui, Some(&store), true, &state);
        assert!(!ui.get_portable_available());
        let units = DisplayUnits::from_form(UnitIndices {
            speed: 2,
            temperature: 0,
            distance: 0,
            torque: 0,
            pressure: 0,
            flow_rate: 0,
        })
        .unwrap();
        store
            .save_display_units(DisplayUnits::default(), units)
            .unwrap();
        crate::render_preferences(&ui, Some(&store), true, &state);
        assert!(ui.get_portable_available());
        let profile = state.portable().unwrap();
        let path = temp.0.join("native.json");
        save(&store, &profile, Instant::now(), || Some(path.clone())).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["settings"]["connectionConfig"]["serialPort"], "");
        assert_eq!(json["settings"]["autoConnect"], false);
        assert_eq!(json["settings"]["showPartialVin"], true);
        let target = PreferencesStore::new(temp.0.join("target"));
        let imported = target
            .apply_review(target.review_file(&path).unwrap())
            .unwrap();
        assert_eq!(
            imported.native_unit_preferences(),
            units.apply(Default::default())
        );
        assert!(store.load().unwrap().is_none());
        let rejected = temp.0.join("rejected.json");
        assert_eq!(
            save(&store, &profile, Instant::now(), || {
                fs::write(temp.0.join("native/display-units.json"), b"broken").unwrap();
                Some(rejected.clone())
            }),
            Err(ReportStatus::Expired)
        );
        assert!(!rejected.exists());
        crate::render_preferences(&ui, Some(&store), true, &state);
        assert!(!ui.get_portable_available());
        assert!(state.portable().is_none());
    }

    #[test]
    fn portable_copy_refuses_stale_selection_and_config_paths() {
        let (temp, store, profile) = setup();
        let path = temp.0.join("cancelled.json");
        assert_eq!(
            save(&store, &profile, Instant::now(), || None),
            Err(ReportStatus::Cancelled)
        );
        assert_eq!(
            save(&store, &profile, Instant::now(), || Some(
                temp.0.join("settings/new.json")
            )),
            Err(ReportStatus::Invalid)
        );
        assert_eq!(
            save(&store, &profile, Instant::now(), || {
                store
                    .save_display_units(
                        store.load_display_units().unwrap(),
                        DisplayUnits::default(),
                    )
                    .unwrap();
                Some(path.clone())
            }),
            Err(ReportStatus::Expired)
        );
        assert!(!path.exists());
        assert_eq!(
            save(&store, &profile, Instant::now(), || panic!(
                "stale profile opened picker"
            )),
            Err(ReportStatus::Expired)
        );
    }
}
