//! Single-owner native diagnostic worker candidate.
//!
//! No automatic connection, polling, retry or ECU write. The caller must
//! authorize every operation. Dropping the client closes the command channel;
//! an in-flight OS operation is not interruptible by this API. No GUI wiring
//! until bounded physical I/O and session acceptance have been validated.

use crate::adapter_connection::{AdapterConnectionError, DtcRead, NativeAdapter, NativeReadError};
use crate::adapter_discovery::ConnectionTarget;
use crate::dtc_transaction::DtcService;
use crate::live_data::{LivePid, LiveRead};
use crate::pid_support::{EcuSource, Pid00Inventory};
use crate::protocol::ObdProtocol;
use std::io;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread;
use std::time::Instant;

#[derive(Debug)]
pub enum DiagnosticRequest {
    Connect(ConnectionTarget),
    Probe,
    ReadLive(LivePid),
    ReadDtcs(DtcService),
    Disconnect,
}

/// Detached probe evidence, never a guarantee that the vehicle is still live.
#[derive(Debug)]
pub struct CapabilitySnapshot {
    pub protocol: ObdProtocol,
    pub sources: Vec<EcuSource>,
}

impl From<&Pid00Inventory> for CapabilitySnapshot {
    fn from(inventory: &Pid00Inventory) -> Self {
        Self {
            protocol: inventory.protocol(),
            sources: inventory.ecus().iter().map(|ecu| ecu.source()).collect(),
        }
    }
}

#[derive(Debug)]
pub enum DiagnosticResult {
    Connect(Result<(), AdapterConnectionError>),
    Probe(Result<CapabilitySnapshot, NativeReadError>),
    Live(Result<LiveRead, NativeReadError>),
    Dtcs(Result<DtcRead, NativeReadError>),
    Disconnected,
}

#[derive(Debug)]
pub struct DiagnosticCompletion {
    pub sequence: u64,
    /// Start time is a conservative freshness bound.
    pub started: Instant,
    pub finished: Instant,
    pub result: DiagnosticResult,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SubmitError {
    Busy,
    Unavailable,
    Exhausted,
}

pub struct DiagnosticWorker {
    commands: SyncSender<(u64, DiagnosticRequest)>,
    completions: Receiver<DiagnosticCompletion>,
    sequence: u64,
    pending: Option<u64>,
    unavailable: bool,
}

impl DiagnosticWorker {
    /// The adapter exists only on this worker thread. Dropping the last sender
    /// ends its loop once any already-running operation returns.
    pub fn spawn() -> io::Result<Self> {
        spawn_worker(|| {
            let mut adapter = NativeAdapter::new();
            move |request| match request {
                DiagnosticRequest::Connect(target) => {
                    DiagnosticResult::Connect(adapter.connect(&target))
                }
                DiagnosticRequest::Probe => {
                    DiagnosticResult::Probe(adapter.probe_capabilities().map(CapabilitySnapshot::from))
                }
                DiagnosticRequest::ReadLive(pid) => {
                    DiagnosticResult::Live(adapter.read_can_live(pid))
                }
                DiagnosticRequest::ReadDtcs(service) => {
                    DiagnosticResult::Dtcs(adapter.read_can_dtcs(service))
                }
                DiagnosticRequest::Disconnect => {
                    adapter.disconnect();
                    DiagnosticResult::Disconnected
                }
            }
        })
    }

    /// At most one outstanding request, including an unread completion.
    pub fn submit(&mut self, request: DiagnosticRequest) -> Result<u64, SubmitError> {
        if self.unavailable {
            return Err(SubmitError::Unavailable);
        }
        if self.pending.is_some() {
            return Err(SubmitError::Busy);
        }
        let sequence = self.sequence.checked_add(1).ok_or(SubmitError::Exhausted)?;
        match self.commands.try_send((sequence, request)) {
            Ok(()) => {
                self.sequence = sequence;
                self.pending = Some(sequence);
                Ok(sequence)
            }
            Err(TrySendError::Full(_)) => Err(SubmitError::Busy),
            Err(TrySendError::Disconnected(_)) => {
                self.unavailable = true;
                Err(SubmitError::Unavailable)
            }
        }
    }

    /// Nonblocking. Any channel loss or mismatched sequence fails closed.
    pub fn poll(&mut self) -> Result<Option<DiagnosticCompletion>, SubmitError> {
        if self.unavailable {
            return Err(SubmitError::Unavailable);
        }
        match self.completions.try_recv() {
            Ok(completion) if self.pending == Some(completion.sequence) => {
                self.pending = None;
                Ok(Some(completion))
            }
            Ok(_) | Err(TryRecvError::Disconnected) => {
                self.unavailable = true;
                self.pending = None;
                Err(SubmitError::Unavailable)
            }
            Err(TryRecvError::Empty) => Ok(None),
        }
    }
}

fn spawn_worker<F, H>(factory: F) -> io::Result<DiagnosticWorker>
where
    F: FnOnce() -> H + Send + 'static,
    H: FnMut(DiagnosticRequest) -> DiagnosticResult,
{
    let (commands, requests) = mpsc::sync_channel::<(u64, DiagnosticRequest)>(1);
    let (replies, completions) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("obdium-diagnostic-worker".into())
        .spawn(move || {
            let mut handle = factory();
            while let Ok((sequence, request)) = requests.recv() {
                let started = Instant::now();
                let result = handle(request);
                let completion = DiagnosticCompletion {
                    sequence,
                    started,
                    finished: Instant::now(),
                    result,
                };
                if replies.send(completion).is_err() {
                    break;
                }
            }
        })?;
    Ok(DiagnosticWorker {
        commands,
        completions,
        sequence: 0,
        pending: None,
        unavailable: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn single_flight_rejects_second_request_until_completion_consumed() {
        let mut worker = spawn_worker(|| |_| DiagnosticResult::Disconnected).unwrap();
        let first = worker.submit(DiagnosticRequest::Disconnect).unwrap();
        assert_eq!(
            worker.submit(DiagnosticRequest::Probe),
            Err(SubmitError::Busy)
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(completion) = worker.poll().unwrap() {
                assert_eq!(completion.sequence, first);
                assert!(completion.finished >= completion.started);
                assert!(matches!(completion.result, DiagnosticResult::Disconnected));
                break;
            }
            assert!(Instant::now() < deadline, "worker did not complete");
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(worker.submit(DiagnosticRequest::Disconnect), Ok(first + 1));
    }

    #[test]
    fn real_worker_constructor_and_disconnected_probe_do_not_open_a_port() {
        let mut worker = DiagnosticWorker::spawn().unwrap();
        let sequence = worker.submit(DiagnosticRequest::Probe).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(completion) = worker.poll().unwrap() {
                assert_eq!(completion.sequence, sequence);
                assert!(matches!(
                    completion.result,
                    DiagnosticResult::Probe(Err(NativeReadError::Disconnected))
                ));
                break;
            }
            assert!(Instant::now() < deadline, "worker did not complete");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn channel_loss_fails_closed_and_never_resubmits() {
        let (commands, requests) = mpsc::sync_channel(1);
        let (replies, completions) = mpsc::sync_channel(1);
        let mut worker = DiagnosticWorker {
            commands,
            completions,
            sequence: 0,
            pending: None,
            unavailable: false,
        };
        drop(requests);
        drop(replies);
        assert!(matches!(worker.poll(), Err(SubmitError::Unavailable)));
        assert_eq!(
            worker.submit(DiagnosticRequest::Disconnect),
            Err(SubmitError::Unavailable)
        );
    }

    #[test]
    fn unexpected_completion_is_not_published() {
        let (commands, _requests) = mpsc::sync_channel(1);
        let (replies, completions) = mpsc::sync_channel(1);
        let mut worker = DiagnosticWorker {
            commands,
            completions,
            sequence: 1,
            pending: Some(1),
            unavailable: false,
        };
        let now = Instant::now();
        replies
            .send(DiagnosticCompletion {
                sequence: 2,
                started: now,
                finished: now,
                result: DiagnosticResult::Disconnected,
            })
            .unwrap();
        assert!(matches!(worker.poll(), Err(SubmitError::Unavailable)));
        assert_eq!(worker.submit(DiagnosticRequest::Probe), Err(SubmitError::Unavailable));
    }
}
