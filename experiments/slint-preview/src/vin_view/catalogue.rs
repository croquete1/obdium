//! Manual VIN lookup, independent of the connected session and recording.
mod export;
mod review;
pub(crate) use review::review;
mod rows;
pub(crate) mod synthetic;
mod task;

use super::super::{CatalogueRow, CatalogueStatus, PreviewWindow, RuntimePaths};
use obdium::vin::{VpicInstallError, VpicLookupError, VPIC_DATABASE_BYTES, VPIC_DATABASE_SHA256};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{cell::RefCell, rc::Rc};
use task::{Reply, Task};

fn lookup_error(error: VpicLookupError) -> CatalogueStatus {
    use VpicLookupError::*;
    match error {
        InvalidInput => CatalogueStatus::Invalid,
        NotInstalled => CatalogueStatus::Missing,
        Busy => CatalogueStatus::Busy,
        UnsafeFiles => CatalogueStatus::UnsafeFiles,
        UnknownDatabase => CatalogueStatus::UnknownDatabase,
        Unavailable => CatalogueStatus::LookupFailed,
        Cancelled => CatalogueStatus::Cancelled,
    }
}

fn install_error(error: VpicInstallError) -> CatalogueStatus {
    use VpicInstallError::*;
    match error {
        ExistingFiles => CatalogueStatus::ExistingFiles,
        Busy => CatalogueStatus::Busy,
        InsufficientSpace => CatalogueStatus::NoSpace,
        SpaceUnavailable => CatalogueStatus::SpaceUnavailable,
        InvalidArchive => CatalogueStatus::InvalidArchive,
        Cancelled => CatalogueStatus::Cancelled,
        Unavailable => CatalogueStatus::InstallFailed,
    }
}

fn render(ui: &PreviewWindow, status: CatalogueStatus, rows: Vec<CatalogueRow>) {
    ui.set_catalogue_rows(if rows.is_empty() {
        ModelRc::default()
    } else {
        ModelRc::new(VecModel::from(rows))
    });
    ui.set_catalogue_section(0);
    ui.set_catalogue_original(false);
    ui.set_catalogue_status(status);
}

#[derive(Default, Clone)]
pub(crate) struct Catalogue {
    task: Rc<RefCell<Task>>,
    report: Rc<RefCell<export::State>>,
}

fn matches_input(input: &str, expected: &str) -> bool {
    super::parse(input).is_ok_and(|parsed| parsed.get_vin() == expected)
}

impl Catalogue {
    pub(crate) fn attach_export(
        &self,
        ui: &PreviewWindow,
        exports: Rc<RefCell<crate::report_export::Export>>,
    ) {
        export::attach(ui, Rc::clone(&self.report), exports);
    }

    pub(crate) fn refresh(&self, ui: &PreviewWindow) {
        self.report.borrow_mut().poll(ui);
        let Some(reply) = self.task.borrow_mut().poll() else {
            return;
        };
        let status = match reply {
            Reply::Lookup(Ok((vin, profile))) => {
                if !matches_input(ui.get_offline_vin_input().as_str(), &vin) {
                    return self.edited(ui);
                }
                let (status, rows) = rows::project(&profile);
                self.report.borrow_mut().observe(vin, *profile);
                self.report.borrow().render(ui);
                return render(ui, status, rows);
            }
            Reply::Lookup(Err(error)) => lookup_error(error),
            Reply::Install(Ok(())) => CatalogueStatus::Installed,
            Reply::Install(Err(error)) => install_error(error),
            Reply::Interrupted => CatalogueStatus::Interrupted,
        };
        render(ui, status, Vec::new());
    }

    pub(crate) fn cancel(&self) {
        self.report.borrow_mut().invalidate();
        self.task.borrow_mut().cancel();
    }

    pub(crate) fn shutdown(&self) {
        self.report.borrow_mut().shutdown();
        self.task.borrow_mut().shutdown();
    }

    fn stop(&self, ui: &PreviewWindow, idle: CatalogueStatus) {
        self.cancel();
        self.report.borrow().render(ui);
        let status = if self.task.borrow().busy() {
            CatalogueStatus::Stopping
        } else {
            idle
        };
        render(ui, status, Vec::new());
    }

    pub(super) fn edited(&self, ui: &PreviewWindow) {
        self.stop(ui, CatalogueStatus::Idle);
    }
}

pub(crate) fn identify(ui: &PreviewWindow) {
    let [a, b, c, d, e, f, ..] = VPIC_DATABASE_SHA256;
    let code = format!("{a:02x}{b:02x}{c:02x}{d:02x}{e:02x}{f:02x}");
    ui.set_catalogue_identity(code.into());
    ui.set_catalogue_bytes(crate::diagnostic_view::grouped_count(VPIC_DATABASE_BYTES).into());
}

pub(super) fn configure(ui: &PreviewWindow, paths: Option<RuntimePaths>) -> Catalogue {
    let catalogue = Catalogue::default();
    identify(ui);
    let session = catalogue.clone();
    let weak = ui.as_weak();
    let query_paths = paths.clone();
    ui.on_lookup_catalogue(move || {
        let Some(ui) = weak.upgrade() else { return };
        if session.task.borrow().busy() {
            return;
        }
        session.cancel();
        session.report.borrow().render(&ui);
        ui.invoke_check_entered_vin();
        let status = match (
            super::parse(ui.get_offline_vin_input().as_str()),
            query_paths.as_ref(),
        ) {
            (Err(_), _) => CatalogueStatus::Invalid,
            (Ok(vin), Some(paths)) => {
                if session
                    .task
                    .borrow_mut()
                    .lookup(paths.clone(), vin.get_vin().to_owned())
                    .is_ok()
                {
                    CatalogueStatus::Searching
                } else {
                    CatalogueStatus::LookupFailed
                }
            }
            (Ok(_), None) => CatalogueStatus::LookupFailed,
        };
        render(&ui, status, Vec::new());
    });

    let session = catalogue.clone();
    let weak = ui.as_weak();
    ui.on_install_catalogue(move || {
        let (Some(ui), Some(paths)) = (weak.upgrade(), paths.as_ref()) else {
            return;
        };
        if !session.task.borrow().offered() {
            return;
        }
        let status = match session.task.borrow_mut().confirm(paths.clone()) {
            Ok(()) => CatalogueStatus::Installing,
            Err(_) => CatalogueStatus::InstallFailed,
        };
        render(&ui, status, Vec::new());
    });
    let session = catalogue.clone();
    let weak = ui.as_weak();
    ui.on_cancel_catalogue(move || {
        if let Some(ui) = weak.upgrade() {
            session.stop(&ui, CatalogueStatus::Cancelled);
        }
    });
    catalogue
}
