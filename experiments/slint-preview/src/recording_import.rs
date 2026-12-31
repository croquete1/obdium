//! Open the next request file independently of the active, ordered replay.
//! At most one replacement can be in flight, including while a closed
//! recording's file read is draining.
use crate::{
    clear_replay_selection, import_dialog, recording, recording_error_status, render_oem_report,
    render_recording_summary, render_replay_event, ImportPicker, OemStatus, PreviewWindow,
    ReplayEvent, ReplayWorker, UiStatus, UnitPreferences,
};
use slint::{ComponentHandle, ModelRc};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Choosing {
        discard: bool,
    },
    Reading {
        worker: Box<ReplayWorker>,
        discard: bool,
    },
    Stopped,
}

pub(super) struct Imports {
    active: Rc<RefCell<Option<ReplayWorker>>>,
    entries: Rc<RefCell<Option<recording::Entries>>>,
    stage: RefCell<Stage>,
    enabled: bool,
}

impl Imports {
    pub(super) fn attach(
        ui: &PreviewWindow,
        active: Rc<RefCell<Option<ReplayWorker>>>,
        entries: Rc<RefCell<Option<recording::Entries>>>,
        enabled: bool,
    ) -> Rc<Self> {
        let imports = Rc::new(Self {
            active,
            entries,
            stage: RefCell::default(),
            enabled,
        });
        let closing = Rc::clone(&imports);
        let weak = ui.as_weak();
        ui.on_close_recording(move || {
            if let Some(ui) = weak.upgrade() {
                closing.close(&ui);
            }
        });
        let opening = Rc::clone(&imports);
        let weak = ui.as_weak();
        ui.on_import_recording(move || {
            if let Some(ui) = weak.upgrade() {
                opening.choose(&ui, || import_dialog::pick(&ui, ImportPicker::Recording));
            }
        });
        imports
    }

    fn available(&self) -> bool {
        self.enabled
            && matches!(*self.stage.borrow(), Stage::Idle)
            && self
                .active
                .borrow()
                .as_ref()
                .is_none_or(ReplayWorker::can_replace)
    }

    fn clear_results(ui: &PreviewWindow) {
        import_dialog::clear_recording_notice(ui);
        render_oem_report(ui, OemStatus::None, None);
        clear_replay_selection(ui);
        ui.set_recording_replay_rows(ModelRc::default());
        ui.set_recording_response_index(0);
        ui.set_recording_replay_status_key(UiStatus::None);
        ui.set_recording_replacement_key(UiStatus::None);
    }

    fn close(&self, ui: &PreviewWindow) {
        match &mut *self.stage.borrow_mut() {
            Stage::Reading { discard, .. } | Stage::Choosing { discard } => *discard = true,
            Stage::Idle | Stage::Stopped => {}
        }
        self.active.borrow_mut().take();
        self.entries.borrow_mut().take();
        Self::clear_results(ui);
        ui.set_recording_replay_available(false);
        ui.set_recording_replay_pending(false);
        ui.set_recording_import_available(self.available());
        render_recording_summary(ui, None, UiStatus::RecordingNotImported);
    }

    pub(super) fn stop(&self) {
        *self.stage.borrow_mut() = Stage::Stopped;
        self.active.borrow_mut().take();
        self.entries.borrow_mut().take();
    }

    fn choose(&self, ui: &PreviewWindow, picker: impl FnOnce() -> Option<PathBuf>) {
        if !self.available() || !ui.get_recording_import_available() {
            return;
        }
        *self.stage.borrow_mut() = Stage::Choosing { discard: false };
        ui.set_recording_import_available(false);
        ui.set_recording_replacement_key(UiStatus::None);
        ui.set_recording_replay_pending(true);
        // A platform picker can enter a nested event loop. Closing the
        // recording or the app invalidates the eventual selection.
        let path = picker();
        let Stage::Choosing { discard } = *self.stage.borrow() else {
            return;
        };
        *self.stage.borrow_mut() = Stage::Idle;
        if discard {
            import_dialog::clear_recording_notice(ui);
            ui.set_recording_import_available(self.available());
            return;
        }
        let Some(path) = path else {
            if self.active.borrow().is_none() {
                ui.set_recording_status_key(UiStatus::RecordingNotImported);
            }
            ui.set_recording_replay_pending(false);
            ui.set_recording_import_available(self.available());
            return;
        };
        match ReplayWorker::spawn(path) {
            Ok(worker) => {
                *self.stage.borrow_mut() = Stage::Reading {
                    worker: Box::new(worker),
                    discard: false,
                };
                if self.active.borrow().is_some() {
                    ui.set_recording_replacement_key(UiStatus::RecordingLoading);
                } else {
                    render_recording_summary(ui, None, UiStatus::RecordingLoading);
                }
            }
            Err(_) => self.failed(ui, UiStatus::RecordingReadFailed),
        }
    }

    fn failed(&self, ui: &PreviewWindow, status: UiStatus) {
        if self.active.borrow().is_some() {
            ui.set_recording_replacement_key(status);
        } else {
            render_recording_summary(ui, None, status);
        }
        ui.set_recording_replay_pending(false);
        ui.set_recording_import_available(self.available());
    }

    fn poll_candidate(&self, ui: &PreviewWindow, units: UnitPreferences) {
        let mut stage = self.stage.borrow_mut();
        let Stage::Reading { worker, .. } = &mut *stage else {
            return;
        };
        let Some(event) = worker.poll() else { return };
        let Stage::Reading {
            mut worker,
            discard,
        } = std::mem::take(&mut *stage)
        else {
            return;
        };
        drop(stage);
        if discard {
            return;
        }
        match event {
            ReplayEvent::Ready(Ok(_)) => {
                Self::clear_results(ui);
                render_replay_event(ui, event, &self.entries, &mut worker.trends, units);
                *self.active.borrow_mut() = Some(*worker);
            }
            ReplayEvent::Ready(Err(error)) => self.failed(ui, recording_error_status(error)),
            _ => self.failed(ui, UiStatus::RecordingReadFailed),
        }
    }

    pub(super) fn poll(&self, ui: &PreviewWindow, units: UnitPreferences) {
        if matches!(*self.stage.borrow(), Stage::Idle) {
            if let Some(active) = self.active.borrow_mut().as_mut() {
                if let Some(event) = active.poll() {
                    render_replay_event(ui, event, &self.entries, &mut active.trends, units);
                }
            }
        } else {
            self.poll_candidate(ui, units);
        }
        ui.set_recording_import_available(self.available());
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
