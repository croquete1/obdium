use obdium::live_data::LivePid;
use obdium::{ReplayError, ReplaySummary, Response, OBD};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};

const MAX_DISPLAY_RESPONSE_BYTES: usize = 512;

enum ReplayRequest {
    Next(LivePid),
}

pub(crate) enum ReplayEvent {
    Ready(Result<(ReplaySummary, Option<crate::recording::Entries>), ReplayError>),
    Response {
        pid: LivePid,
        result: Result<String, ReplayError>,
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
                    let result = core
                        .next_ordered_live_response(pid)
                        .and_then(format_response_for_display);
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

    pub(crate) fn poll(&mut self) -> Option<ReplayEvent> {
        let result = self.completions.as_ref()?.try_recv();
        match result {
            Ok(event) => {
                match &event {
                    ReplayEvent::Ready(Ok(_)) => self.ready = true,
                    ReplayEvent::Ready(Err(_)) => self.unavailable = true,
                    ReplayEvent::Response { .. } => self.pending = false,
                    ReplayEvent::Unavailable => self.unavailable = true,
                }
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

fn format_response_for_display(response: Response) -> Result<String, ReplayError> {
    if let Some(error) = response.replay_error() {
        return Err(error);
    }
    let response = response
        .full_response()
        .ok_or(ReplayError::InvalidResponse)?;
    let response = response.trim_ascii();
    if response.eq_ignore_ascii_case("NO DATA") || response.eq_ignore_ascii_case("NODATA") {
        return Ok("NO DATA".into());
    }

    let mut formatted = String::new();
    for token in response.split_ascii_whitespace() {
        if token.len() != 2 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ReplayError::InvalidResponse);
        }
        let additional_bytes = token.len() + usize::from(!formatted.is_empty());
        if formatted.len().saturating_add(additional_bytes) > MAX_DISPLAY_RESPONSE_BYTES {
            return Err(ReplayError::InvalidResponse);
        }
        if !formatted.is_empty() {
            formatted.push(' ');
        }
        formatted.push_str(&token.to_ascii_uppercase());
    }
    if formatted.is_empty() {
        return Err(ReplayError::InvalidResponse);
    }
    Ok(formatted)
}

#[cfg(test)]
mod tests {
    use super::format_response_for_display;
    use obdium::{ReplayError, Response};

    #[test]
    fn response_display_accepts_only_bounded_hex_or_explicit_no_data() {
        assert_eq!(
            format_response_for_display(Response::new(
                "41 0C 1A F8".into(),
                "41 0C 1A F8\r".into()
            )),
            Ok("41 0C 1A F8".into())
        );
        assert_eq!(
            format_response_for_display(Response::no_data()),
            Ok("NO DATA".into())
        );
        assert_eq!(
            format_response_for_display(Response::new("unsafe".into(), "unsafe".into())),
            Err(ReplayError::InvalidResponse)
        );
    }
}
