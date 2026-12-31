//! A manual lookup has its own lifetime, independent of ECU sessions and filters.
mod document;

use crate::{
    report_export::{self, Export},
    PreviewWindow, ProfileCommand, ProfileReview, ReportStatus,
};
use obdium::vin::VehicleProfile;
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Weak},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const SELECTION_LIMIT: Duration = Duration::from_secs(5 * 60);

struct Current {
    vin: String,
    matched: i32,
    profile: Arc<VehicleProfile>,
    // Only the active lookup owns this marker. Re-entering identical text
    // must not revive an open dialog belonging to an earlier lookup.
    marker: Arc<()>,
}

struct Selection {
    marker: Weak<()>,
    profile: Arc<VehicleProfile>,
    legacy_vin: Option<String>,
    started: Instant,
}

impl Selection {
    fn current(&self, now: Instant) -> bool {
        self.marker.strong_count() != 0
            && now
                .checked_duration_since(self.started)
                .is_some_and(|age| age < SELECTION_LIMIT)
    }

    fn save(self, path: Option<PathBuf>) -> Result<(), ReportStatus> {
        let path = path.ok_or(ReportStatus::Cancelled)?;
        if !self.current(Instant::now()) {
            return Err(ReportStatus::Expired);
        }
        let bytes = match self.legacy_vin {
            Some(ref vin) => document::legacy(&self.profile, vin),
            None => document::catalogue(&self.profile),
        }
        .ok_or(ReportStatus::Failed)?;
        report_export::publish(&path, &bytes, || self.current(Instant::now()))
    }
}

struct Pending {
    _parent: Rc<()>,
    marker: Weak<()>,
    worker: JoinHandle<Result<(), ReportStatus>>,
}

impl Pending {
    fn finish(self) -> ReportStatus {
        match self.worker.join() {
            Ok(Ok(())) => ReportStatus::Saved,
            Ok(Err(status)) => status,
            Err(_) => ReportStatus::Unverified,
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    current: Option<Current>,
    pending: Option<Pending>,
    review: ProfileReview,
    status: ReportStatus,
}

pub(super) fn matched_fields(profile: &VehicleProfile) -> i32 {
    // Always count all 41 fields, independently of the current UI filter.
    profile
        .readings
        .iter()
        .filter(|(_, value)| value.is_ok())
        .count() as i32
}

impl State {
    pub(super) fn invalidate(&mut self) {
        self.current = None;
        self.review = ProfileReview::Closed;
        if self.pending.is_none() {
            self.status = ReportStatus::Idle;
        }
    }

    pub(super) fn observe(&mut self, vin: String, profile: VehicleProfile) {
        self.invalidate();
        let matched = matched_fields(&profile);
        if matched > 0 {
            self.current = Some(Current {
                vin,
                matched,
                profile: Arc::new(profile),
                marker: Arc::new(()),
            });
        }
    }

    fn command(
        &mut self,
        command: ProfileCommand,
        input: &str,
        exports: &mut Export,
        picker: impl FnOnce(bool) -> Option<PathBuf> + Send + 'static,
    ) {
        if self.pending.is_some() {
            return;
        }
        let Some(current) = &self.current else { return };
        if !super::matches_input(input, &current.vin) {
            self.invalidate();
            self.status = ReportStatus::Expired;
            return;
        }
        use ProfileCommand::*;
        use ProfileReview::{Closed, Identified, WithoutVin};
        match (self.review, command) {
            (Closed, Review) | (Identified, Back) => {
                self.status = ReportStatus::Idle;
                self.review = WithoutVin;
            }
            (WithoutVin, IncludeVin) => self.review = Identified,
            (_, Cancel) => self.review = Closed,
            (WithoutVin, Save) | (Identified, SaveWithVin) => {
                let Some(parent) = exports.reserve_picker() else {
                    return;
                };
                let identified = self.review == Identified;
                let selection = Selection {
                    profile: Arc::clone(&current.profile),
                    legacy_vin: identified.then(|| current.vin.clone()),
                    marker: Arc::downgrade(&current.marker),
                    started: Instant::now(),
                };
                self.review = Closed;
                self.status = match thread::Builder::new()
                    .name("catalogue-export".into())
                    .spawn(move || selection.save(picker(identified)))
                {
                    Ok(worker) => {
                        self.pending = Some(Pending {
                            marker: Arc::downgrade(&current.marker),
                            _parent: parent,
                            worker,
                        });
                        ReportStatus::Choosing
                    }
                    Err(_) => ReportStatus::Failed,
                };
            }
            _ => {}
        }
    }

    fn finish(&mut self) {
        if let Some(pending) = self.pending.take() {
            let replaced = pending.marker.strong_count() == 0;
            self.status = match pending.finish() {
                // A completion queued just before an edit is not evidence that
                // the new lookup was exported.
                ReportStatus::Saved if replaced => ReportStatus::Idle,
                other => other,
            };
        }
    }

    pub(super) fn shutdown(&mut self) {
        self.invalidate();
        self.finish();
    }

    pub(super) fn poll(&mut self, ui: &PreviewWindow) {
        if self
            .pending
            .as_ref()
            .is_some_and(|job| job.worker.is_finished())
        {
            self.finish();
            self.render(ui);
        }
    }

    pub(super) fn render(&self, ui: &PreviewWindow) {
        ui.set_catalogue_match_count(self.current.as_ref().map_or(0, |current| current.matched));
        ui.set_profile_review(self.review);
        ui.set_profile_save_status(self.status);
    }
}

pub(super) fn attach(ui: &PreviewWindow, state: Rc<RefCell<State>>, exports: Rc<RefCell<Export>>) {
    let weak = ui.as_weak();
    ui.on_profile_command(move |command| {
        let Some(ui) = weak.upgrade() else { return };
        let mut state = state.borrow_mut();
        let dialog = report_export::dialog(&ui);
        let ui_title = ui.get_profile_save_title().to_string();
        state.command(
            command,
            ui.get_offline_vin_input().as_str(),
            &mut exports.borrow_mut(),
            move |identified| {
                let name = if identified {
                    "vin_details.json"
                } else {
                    "obdium-vehicle.json"
                };
                dialog
                    .set_title(ui_title.as_str())
                    .set_file_name(name)
                    .add_filter("JSON", &["json"])
                    .save_file()
            },
        );
        state.render(&ui);
        ui.set_profile_export_busy(exports.borrow().busy());
    });
}

#[cfg(test)]
mod tests;
