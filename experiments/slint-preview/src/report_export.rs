//! Explicit one-shot JSON export. The native picker and filesystem run off the UI thread.
use crate::{staged_file::TemporaryFile, PreviewWindow, ReportStatus};
use obdium::diagnostic_session::{
    report::{DiagnosticReport, ReportKind},
    DiagnosticSession,
};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};

fn select_destination(kind: ReportKind) -> Option<PathBuf> {
    let name = match kind {
        ReportKind::Dtcs => "obdium-dtc.json",
        ReportKind::Readiness => "obdium-0101.json",
    };
    rfd::FileDialog::new()
        .add_filter("JSON", &["json"])
        .set_file_name(name)
        .save_file()
}

#[cfg(windows)]
fn drive_path(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

fn destination(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute()
        || !path.extension()?.eq_ignore_ascii_case("json")
        || path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return None;
    }
    let file = path.file_name()?.to_str()?;
    if file.contains(':') || file.chars().any(char::is_control) {
        return None;
    }
    #[cfg(windows)]
    if !drive_path(path) {
        return None;
    }
    let directory = path.parent()?.canonicalize().ok()?;
    #[cfg(windows)]
    if !drive_path(&directory) {
        return None;
    }
    Some(directory.join(file))
}

fn publish(
    path: &Path,
    bytes: &[u8],
    mut current: impl FnMut() -> bool,
) -> Result<(), ReportStatus> {
    let target = destination(path).ok_or(ReportStatus::Invalid)?;
    let parent = target.parent().ok_or(ReportStatus::Invalid)?;
    let stage = TemporaryFile::write_for_link(parent, bytes).map_err(|_| ReportStatus::Failed)?;
    if !current() {
        return Err(ReportStatus::Expired);
    }
    if !stage.verifies(stage.path(), bytes) {
        return Err(ReportStatus::Failed);
    }
    // Reading the staged bytes can block across a disconnect, a new
    // observation or the selection deadline. Check again at publication.
    if !current() {
        return Err(ReportStatus::Expired);
    }
    // Commit the fully synced file without replacing anything, even a dangling
    // link or a file created while the user was choosing a destination.
    fs::hard_link(stage.path(), &target).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            ReportStatus::Occupied
        } else {
            ReportStatus::Failed
        }
    })?;
    if !stage.verifies(&target, bytes) {
        return Err(ReportStatus::Unverified);
    }
    drop(stage);
    #[cfg(unix)]
    if fs::File::open(parent)
        .and_then(|dir| dir.sync_all())
        .is_err()
    {
        return Err(ReportStatus::Unverified);
    }
    let file = fs::symlink_metadata(&target).map_err(|_| ReportStatus::Unverified)?;
    if !file.is_file() || file.len() != bytes.len() as u64 {
        return Err(ReportStatus::Unverified);
    }
    Ok(())
}

fn save(report: DiagnosticReport, path: Option<PathBuf>) -> ReportStatus {
    let Some(path) = path else {
        return ReportStatus::Cancelled;
    };
    let Some(bytes) = report.json() else {
        return ReportStatus::Expired;
    };
    match publish(&path, bytes, || report.json().is_some()) {
        Ok(()) => ReportStatus::Saved,
        Err(status) => status,
    }
}

#[derive(Default)]
pub(super) struct Export {
    pending: Option<Receiver<ReportStatus>>,
}

impl Export {
    pub(super) fn start(
        &mut self,
        session: &DiagnosticSession,
        kind: ReportKind,
        picker: impl FnOnce(ReportKind) -> Option<PathBuf> + Send + 'static,
    ) -> ReportStatus {
        if self.pending.is_some() {
            return ReportStatus::Choosing;
        }
        let Some(report) = session.prepare_report(kind) else {
            return ReportStatus::Expired;
        };
        let (sender, receiver) = sync_channel(1);
        let spawn = std::thread::Builder::new()
            .name("diagnostic-export".into())
            .spawn(move || {
                let _ = sender.send(save(report, picker(kind)));
            });
        if spawn.is_err() {
            return ReportStatus::Failed;
        }
        self.pending = Some(receiver);
        ReportStatus::Choosing
    }

    #[cfg(all(test, feature = "test-support"))]
    pub(super) fn finish_for_test(&mut self) -> ReportStatus {
        self.pending
            .take()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap()
    }

    pub(super) fn poll(&mut self) -> Option<ReportStatus> {
        let status = match self.pending.as_ref()?.try_recv() {
            Ok(status) => status,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => ReportStatus::Unverified,
        };
        self.pending = None;
        Some(status)
    }
}

pub(super) fn attach(
    ui: &PreviewWindow,
    session: Rc<RefCell<DiagnosticSession>>,
) -> Rc<RefCell<Export>> {
    let export = Rc::new(RefCell::new(Export::default()));
    let callback = Rc::clone(&export);
    let weak = ui.as_weak();
    ui.on_export_report(move |readiness| {
        let Some(ui) = weak.upgrade() else { return };
        if callback.borrow().pending.is_some() {
            return;
        }
        ui.set_reporting_readiness(readiness);
        let kind = if readiness {
            ReportKind::Readiness
        } else {
            ReportKind::Dtcs
        };
        let status = callback
            .borrow_mut()
            .start(&session.borrow(), kind, select_destination);
        ui.set_report_status(status);
    });
    export
}

pub(super) fn update(ui: &PreviewWindow, session: &DiagnosticSession) {
    let kind = session.report_kind();
    ui.set_dtc_export_available(kind == Some(ReportKind::Dtcs));
    ui.set_readiness_export_available(kind == Some(ReportKind::Readiness));
    if kind.is_none() && ui.get_report_status() == ReportStatus::Saved {
        ui.set_report_status(ReportStatus::Idle);
    }
}

pub(super) fn verify_window(
    ui: &PreviewWindow,
    session: &DiagnosticSession,
) -> std::io::Result<()> {
    use crate::{apply_ui_language, UiLanguage};
    use std::io::Error;
    for (language, saved, expired, missing) in [
        (
            UiLanguage::English,
            "JSON file saved.",
            "The reading is unavailable or the five-minute limit expired. No file was saved.",
            "No file selected. If the dialog did not open, check your system’s file chooser.",
        ),
        (
            UiLanguage::PortuguesePortugal,
            "Ficheiro JSON guardado.",
            "A leitura não está disponível ou passaram cinco minutos. Não foi guardado nenhum ficheiro.",
            "Nenhum ficheiro selecionado. Se a janela não abriu, verifique o seletor de ficheiros do sistema.",
        ),
    ] {
        apply_ui_language(ui, language).map_err(Error::other)?;
        ui.set_report_status(ReportStatus::Cancelled);
        if ui.get_report_message().as_str() != missing {
            return Err(Error::other("Missing file selection notice"));
        }
        ui.set_report_status(ReportStatus::Idle);
        if ui.get_dtc_export_available() || ui.get_readiness_export_available() {
            return Err(Error::other("Export available while disconnected"));
        }
        for readiness in [false, true] {
            ui.invoke_export_report(readiness);
            update(ui, session);
            if ui.get_report_message() != expired {
                return Err(Error::other("Disconnected export was not rejected"));
            }
            ui.set_report_status(ReportStatus::Saved);
            let dtc_message = ui.get_dtc_export_feedback();
            let readiness_message = ui.get_readiness_export_feedback();
            if dtc_message != (if readiness { "" } else { saved })
                || readiness_message != (if readiness { saved } else { "" })
            {
                return Err(Error::other(
                    "Confirmation must stay beside the selected action",
                ));
            }
            update(ui, session);
            if ui.get_report_status() != ReportStatus::Idle {
                return Err(Error::other("Stale export confirmation"));
            }
            ui.set_report_status(ReportStatus::Unverified);
            update(ui, session);
            if ui.get_report_status() != ReportStatus::Unverified {
                return Err(Error::other("Refresh hid an uncertain export outcome"));
            }
        }
    }
    ui.set_report_status(ReportStatus::Idle);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    fn directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "obdium-report-test-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    #[cfg(windows)]
    #[test]
    fn report_destination_rejects_unc_and_device_paths_before_resolution() {
        for value in [
            r"\\example.invalid\test\a.json",
            r"\\?\UNC\example.invalid\test\a.json",
            r"\\.\pipe\report.json",
        ] {
            assert!(!drive_path(Path::new(value)));
        }
        assert!(drive_path(Path::new(r"C:\reports\a.json")));
    }

    #[test]
    fn report_publication_is_exclusive_even_if_the_file_appears_during_staging() {
        let root = directory();
        let file = root.join("resultado com espaços.JSON");
        let mut first_check = true;
        assert_eq!(
            publish(&file, b"new", || {
                if std::mem::take(&mut first_check) {
                    assert!(!file.exists());
                    fs::write(&file, b"original").unwrap();
                }
                true
            }),
            Err(ReportStatus::Occupied)
        );
        assert_eq!(fs::read(&file).unwrap(), b"original");
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn report_publication_cannot_confirm_a_replaced_temporary_file() {
        let root = directory();
        let file = root.join("result.json");
        let mut replacement = None;
        let result = publish(&file, b"typed", || {
            let path = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
            if fs::remove_file(&path).is_ok() {
                fs::write(&path, b"other").unwrap();
                replacement = Some(path);
            }
            true
        });
        let saved = fs::read(&file).ok();
        if saved.is_some() {
            fs::remove_file(&file).unwrap();
        }
        let retained = replacement.as_ref().and_then(|path| fs::read(path).ok());
        if let Some(path) = replacement.as_ref().filter(|path| path.exists()) {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(&root).unwrap();
        if replacement.is_some() {
            assert_eq!(result, Err(ReportStatus::Failed));
            assert_eq!(saved, None);
            assert_eq!(retained.as_deref(), Some(b"other".as_slice()));
        } else {
            assert_eq!(result, Ok(()));
            assert_eq!(saved.as_deref(), Some(b"typed".as_slice()));
        }
    }

    #[test]
    fn report_expiring_during_readback_is_never_linked_to_the_destination() {
        let root = directory();
        let file = root.join("revoked.json");
        let mut valid = true;
        let result = publish(&file, b"revoked", || std::mem::take(&mut valid));
        let linked = file.exists();
        if linked {
            fs::remove_file(&file).unwrap();
        }
        fs::remove_dir(&root).unwrap();
        assert_eq!(result, Err(ReportStatus::Expired));
        assert!(!linked);
    }

    #[test]
    fn report_publication_rechecks_authorization_before_commit_and_cleans_up() {
        let root = directory();
        let file = root.join("resultado.json");
        assert_eq!(
            publish(&file, b"cancelled", || false),
            Err(ReportStatus::Expired)
        );
        assert!(!file.exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        for bad in [
            PathBuf::from("relative.json"),
            root.join("invalid.exe"),
            root.join("a:b.json"),
            root.join("missing").join("export.json"),
        ] {
            assert_eq!(
                publish(&bad, b"invalid", || true),
                Err(ReportStatus::Invalid)
            );
        }
        let not_dir = root.join("not-a-directory");
        fs::write(&not_dir, b"data").unwrap();
        assert_eq!(
            publish(&not_dir.join("result.json"), b"test", || true),
            Err(ReportStatus::Failed)
        );
        fs::remove_file(not_dir).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn two_concurrent_exports_leave_one_complete_document_and_no_temporary_files() {
        let root = directory();
        let file = root.join("result.json");
        let barrier = std::sync::Barrier::new(2);
        let write = |bytes: &[u8]| {
            publish(&file, bytes, || {
                barrier.wait();
                true
            })
        };
        let results = std::thread::scope(|scope| {
            let a = scope.spawn(|| write(b"first"));
            let b = scope.spawn(|| write(b"second"));
            [a.join().unwrap(), b.join().unwrap()]
        });
        let saved = fs::read(&file).unwrap();
        assert!(
            matches!(results,[Ok(()),Err(ReportStatus::Occupied)] if saved==b"first")
                || matches!(results,[Err(ReportStatus::Occupied),Ok(())] if saved==b"second")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
        }
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn report_publication_rejects_an_in_place_change_of_equal_length() {
        let root = directory();
        let file = root.join("result.json");
        let result = publish(&file, b"typed", || {
            let path = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
            fs::write(path, b"other").unwrap();
            true
        });
        assert_eq!(result, Err(ReportStatus::Failed));
        assert!(!file.exists());
        fs::remove_dir(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn report_never_follows_a_dangling_destination_link() {
        let root = directory();
        let file = root.join("result.json");
        let other = root.join("other");
        std::os::unix::fs::symlink(&other, &file).unwrap();
        assert_eq!(publish(&file, b"new", || true), Err(ReportStatus::Occupied));
        assert!(!other.exists());
        assert!(file.is_symlink());
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
