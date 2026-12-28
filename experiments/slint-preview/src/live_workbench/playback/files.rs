//! A single picker or file operation may own the parent window at a time.
//! Disk I/O never runs in the Slint event loop.
use super::archive::{Archive, ReadFailure};
use crate::{report_export, FileFeedback, PlaybackPanel, PreviewWindow, ReportStatus};
use slint::ComponentHandle;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(5 * 60);
pub(super) type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;
pub(super) type Picker = Box<dyn FnOnce() -> Option<PathBuf> + Send>;

pub(super) enum Task {
    Read,
    Copy(Weak<Archive>),
}

pub(super) enum Reply {
    Opened(Result<Archive, FileFeedback>),
    Copied(ReportStatus),
}

pub(super) struct Pending {
    result: Receiver<Reply>,
    // The global close handler holds the picker parent until this is dropped.
    _parent: Rc<()>,
    copying: bool,
}

pub(super) fn picker(ui: &PreviewWindow, copy: bool) -> Picker {
    let panel = ui.global::<PlaybackPanel>();
    let dialog = report_export::dialog(ui).add_filter("JSON", &["json"]);
    if copy {
        let dialog = dialog
            .set_title(panel.get_save_title().as_str())
            .set_file_name("obdium-monitor-copy.json");
        Box::new(move || dialog.save_file())
    } else {
        let dialog = dialog.set_title(panel.get_open_title().as_str());
        Box::new(move || dialog.pick_file())
    }
}

fn open(path: Option<PathBuf>, current: impl Fn() -> bool) -> Result<Archive, FileFeedback> {
    let path = path.ok_or(FileFeedback::Cancelled)?;
    if !current() {
        return Err(FileFeedback::Expired);
    }
    let file = Archive::read(&path).map_err(|error| match error {
        ReadFailure::Io => FileFeedback::Io,
        ReadFailure::Invalid => FileFeedback::Invalid,
        ReadFailure::TooLarge => FileFeedback::TooLarge,
    })?;
    current().then_some(file).ok_or(FileFeedback::Expired)
}

fn copy(
    path: Option<PathBuf>,
    file: Weak<Archive>,
    current: impl Fn() -> bool,
) -> Result<(), ReportStatus> {
    let path = path.ok_or(ReportStatus::Cancelled)?;
    if !current() {
        return Err(ReportStatus::Expired);
    }
    let bytes = file
        .upgrade()
        .ok_or(ReportStatus::Expired)?
        .sharing_copy()
        .ok_or(ReportStatus::Failed)?;
    report_export::publish(&path, &bytes, || current() && file.strong_count() > 0)
}

impl Pending {
    pub fn spawn(parent: Rc<()>, task: Task, select: Picker, clock: Clock) -> Option<Self> {
        let copying = matches!(task, Task::Copy(_));
        let begin = clock();
        let (sender, result) = sync_channel(1);
        std::thread::Builder::new()
            .name("monitor-file".into())
            .spawn(move || {
                let current = || {
                    let now = clock();
                    now >= begin && now.duration_since(begin) < LIMIT
                };
                let path = select();
                let reply = match task {
                    Task::Read => Reply::Opened(open(path, current)),
                    Task::Copy(file) => Reply::Copied(match copy(path, file, current) {
                        Ok(()) => ReportStatus::Saved,
                        Err(status) => status,
                    }),
                };
                let _ = sender.send(reply);
            })
            .ok()?;
        Some(Self {
            result,
            _parent: parent,
            copying,
        })
    }

    pub fn poll(&self) -> Option<Reply> {
        match self.result.try_recv() {
            Ok(reply) => Some(reply),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) if self.copying => {
                Some(Reply::Copied(ReportStatus::Unverified))
            }
            Err(TryRecvError::Disconnected) => Some(Reply::Opened(Err(FileFeedback::Io))),
        }
    }

    #[cfg(all(test, feature = "test-support"))]
    pub fn receive(&self) -> Reply {
        self.result.recv_timeout(Duration::from_secs(10)).unwrap()
    }
}
