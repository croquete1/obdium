use obdium::live_data::LivePid;
use obdium::{replay::RecordedLiveRead, ReplayError, ReplaySummary, OBD};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};

enum ReplayRequest {
    Next(LivePid),
}

pub(crate) enum ReplayEvent {
    Ready(Result<(ReplaySummary, Option<crate::recording::Entries>), ReplayError>),
    Response {
        pid: LivePid,
        result: Result<RecordedLiveRead, ReplayError>,
    },
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplaySubmitError {
    Busy,
    Unavailable,
}

pub(crate) struct ReplayWorker {
    commands: Option<SyncSender<ReplayRequest>>,
    completions: Option<Receiver<ReplayEvent>>,
    thread: Option<JoinHandle<()>>,
    ready: bool,
    pending: bool,
    unavailable: bool,
}

impl ReplayWorker {
    pub(crate) fn spawn(path: PathBuf) -> io::Result<Self> {
        let (command_sender, command_receiver) = mpsc::sync_channel(1);
        let (completion_sender, completion_receiver) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("obdium-offline-replay".into())
            .spawn(move || {
                let mut core = OBD::new();
                let loaded = core
                    .start_ordered_replay_from(&path)
                    .map(|summary| (summary, core.complete_ordered_entries()));
                let ready = loaded.is_ok();
                if completion_sender.send(ReplayEvent::Ready(loaded)).is_err() || !ready {
                    return;
                }

                while let Ok(ReplayRequest::Next(pid)) = command_receiver.recv() {
                    let result = core.next_ordered_live_read(pid);
                    if completion_sender
                        .send(ReplayEvent::Response { pid, result })
                        .is_err()
                    {
                        return;
                    }
                }
            })?;

        Ok(Self {
            commands: Some(command_sender),
            completions: Some(completion_receiver),
            thread: Some(thread),
            ready: false,
            pending: false,
            unavailable: false,
        })
    }

    pub(crate) fn submit_next(&mut self, pid: LivePid) -> Result<(), ReplaySubmitError> {
        if self.unavailable || !self.ready {
            return Err(ReplaySubmitError::Unavailable);
        }
        if self.pending {
            return Err(ReplaySubmitError::Busy);
        }
        let Some(commands) = self.commands.as_ref() else {
            self.unavailable = true;
            return Err(ReplaySubmitError::Unavailable);
        };

        match commands.try_send(ReplayRequest::Next(pid)) {
            Ok(()) => {
                self.pending = true;
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err(ReplaySubmitError::Busy),
            Err(TrySendError::Disconnected(_)) => {
                self.unavailable = true;
                Err(ReplaySubmitError::Unavailable)
            }
        }
    }

    pub(crate) fn can_replace(&self) -> bool {
        self.unavailable || (self.ready && !self.pending)
    }

    fn apply_event(&mut self, event: &ReplayEvent) {
        match event {
            ReplayEvent::Ready(Ok(_)) => self.ready = true,
            ReplayEvent::Ready(Err(_)) => self.unavailable = true,
            ReplayEvent::Response { .. } => self.pending = false,
            ReplayEvent::Unavailable => self.unavailable = true,
        }
    }

    pub(crate) fn poll(&mut self) -> Option<ReplayEvent> {
        let result = self.completions.as_ref()?.try_recv();
        match result {
            Ok(event) => {
                self.apply_event(&event);
                Some(event)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                if self.unavailable {
                    return None;
                }
                self.pending = false;
                self.unavailable = true;
                Some(ReplayEvent::Unavailable)
            }
        }
    }
}

impl Drop for ReplayWorker {
    fn drop(&mut self) {
        self.commands.take();
        self.completions.take();
        if self.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::{replay_rows, tests::TemporaryRecording};
    use crate::ReplayKind;

    #[test]
    fn response_display_accepts_only_bounded_hex_or_explicit_no_data() {
        let file = TemporaryRecording::new(
            br#"[
        {"request":"010C","response":"41 0C 1A F8\r"},
        {"request":"010C","response":"NO DATA"},
        {"request":"010C","response":"unsafe"},
        {"request":"010C","response":"41 0C 1A F8 00"},
        {"request":"010C","response":"7E8 04 41 0C 00 00\r7E9 03 7F 01 22"},
        {"request":"010C","response":""}]"#,
        );
        let mut worker = ReplayWorker::spawn(file.0.clone()).unwrap();
        let receive = |worker: &mut ReplayWorker| {
            let event = worker
                .completions
                .as_ref()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            worker.apply_event(&event);
            event
        };
        assert!(matches!(receive(&mut worker), ReplayEvent::Ready(Ok(_))));
        assert!(worker.can_replace());
        let mut next = || {
            worker.submit_next(LivePid::EngineSpeed).unwrap();
            assert!(!worker.can_replace());
            assert_eq!(
                worker.submit_next(LivePid::EngineSpeed),
                Err(ReplaySubmitError::Busy)
            );
            let ReplayEvent::Response { pid, result } = receive(&mut worker) else {
                panic!("missing reply")
            };
            assert!(worker.can_replace());
            result.and_then(|read| replay_rows(pid, read))
        };
        let row = next().unwrap().remove(0);
        assert_eq!(row.payload, "41 0C 1A F8");
        assert!(row.sample.source.is_empty());
        assert_eq!(row.sample.value, "1726");
        assert_eq!(next().unwrap()[0].kind, ReplayKind::NoData);
        for _ in 0..2 {
            assert!(matches!(next(), Err(ReplayError::InvalidResponse)));
        }
        let mixed = next().unwrap();
        assert_eq!(mixed.len(), 2);
        assert_eq!(mixed[0].sample.entry, "5");
        assert_eq!(mixed[0].sample.source, "CAN 7E8");
        assert_eq!(mixed[0].sample.value, "0");
        assert_eq!(mixed[1].sample.source, "CAN 7E9");
        assert_eq!(mixed[1].nrc, "22");
        assert_eq!(mixed[1].payload, "7F 01 22");
        assert_eq!(next().unwrap()[0].kind, ReplayKind::Empty);
        assert!(matches!(next(), Err(ReplayError::EndOfRequestStream)));
    }
}
