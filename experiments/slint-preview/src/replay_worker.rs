use obdium::dtc_transaction::DtcService;
use obdium::live_data::LivePid;
use obdium::{replay::RecordedLiveRead, ReplayError, ReplaySummary, OBD};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};

enum ReplayRequest {
    Vin,
    Readiness,
    Dtcs(DtcService),
    Monitor(crate::monitor::Query),
    Next(LivePid),
}

pub(crate) struct LoadedReplay {
    pub(crate) summary: ReplaySummary,
    pub(crate) entries: Option<crate::recording::Entries>,
    pub(crate) monitors: crate::monitor::RequestIndex,
}

impl LoadedReplay {
    pub(crate) fn new(summary: ReplaySummary, entries: Option<crate::recording::Entries>) -> Self {
        let entries = entries.filter(|_| !summary.incomplete_final_entry);
        let monitors = entries
            .as_deref()
            .map(crate::monitor::RequestIndex::from_entries)
            .unwrap_or_default();
        Self {
            summary,
            entries,
            monitors,
        }
    }
}

pub(crate) enum ReplayEvent {
    Vin(Result<obdium::replay::RecordedVinRead, ReplayError>),
    Readiness(Result<obdium::replay::RecordedReadinessRead, ReplayError>),
    Dtcs(
        DtcService,
        Result<obdium::replay::RecordedDtcRead, ReplayError>,
    ),
    Monitor(crate::monitor::Query, crate::monitor::Results),
    Ready(Result<LoadedReplay, ReplayError>),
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
    pub(super) trends: crate::recorded_trends::History,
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
                let loaded = crate::recording::start_replay(&mut core, &path)
                    .map(|summary| LoadedReplay::new(summary, core.complete_ordered_entries()));
                let ready = loaded.is_ok();
                if completion_sender.send(ReplayEvent::Ready(loaded)).is_err() || !ready {
                    return;
                }

                while let Ok(request) = command_receiver.recv() {
                    let event = match request {
                        ReplayRequest::Vin => ReplayEvent::Vin(core.next_ordered_vin_read()),
                        ReplayRequest::Readiness => {
                            ReplayEvent::Readiness(core.next_ordered_readiness_read())
                        }
                        ReplayRequest::Dtcs(service) => {
                            ReplayEvent::Dtcs(service, core.next_ordered_dtc_read(service))
                        }
                        ReplayRequest::Next(pid) => ReplayEvent::Response {
                            pid,
                            result: if pid.requires_verified_ecu_scale() {
                                core.next_ordered_configured_live_read(pid)
                            } else {
                                core.next_ordered_live_read(pid)
                            },
                        },
                        ReplayRequest::Monitor(query) => {
                            ReplayEvent::Monitor(query, query.read(&core))
                        }
                    };
                    if completion_sender.send(event).is_err() {
                        return;
                    }
                }
            })?;

        Ok(Self {
            trends: Default::default(),
            commands: Some(command_sender),
            completions: Some(completion_receiver),
            thread: Some(thread),
            ready: false,
            pending: false,
            unavailable: false,
        })
    }

    pub(crate) fn submit_vin(&mut self) -> Result<(), ReplaySubmitError> {
        self.submit(ReplayRequest::Vin)
    }

    pub(crate) fn submit_readiness(&mut self) -> Result<(), ReplaySubmitError> {
        self.submit(ReplayRequest::Readiness)
    }

    pub(crate) fn submit_dtcs(&mut self, service: DtcService) -> Result<(), ReplaySubmitError> {
        self.submit(ReplayRequest::Dtcs(service))
    }

    pub(crate) fn submit_next(&mut self, pid: LivePid) -> Result<(), ReplaySubmitError> {
        self.submit(ReplayRequest::Next(pid))
    }

    pub(crate) fn submit_monitor(
        &mut self,
        query: crate::monitor::Query,
    ) -> Result<(), ReplaySubmitError> {
        self.submit(ReplayRequest::Monitor(query))
    }

    fn submit(&mut self, request: ReplayRequest) -> Result<(), ReplaySubmitError> {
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

        match commands.try_send(request) {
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
            ReplayEvent::Vin(_)
            | ReplayEvent::Readiness(_)
            | ReplayEvent::Dtcs(..)
            | ReplayEvent::Response { .. }
            | ReplayEvent::Monitor(..) => self.pending = false,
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

    fn receive(worker: &mut ReplayWorker) -> ReplayEvent {
        let event = worker
            .completions
            .as_ref()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        worker.apply_event(&event);
        event
    }

    #[test]
    fn replay_rejects_mismatched_echo_then_projects_the_next_raw_reply() {
        let file = TemporaryRecording::new(
            br#"[
            {"request":"010B","request_type":"PIDCommand","response":"010C\r7E8 03 41 0B 64\r>"},
            {"request":"010B","request_type":"PIDCommand","response":"010B\r7E8 03 41 0B 65\r>"}
            ]"#,
        );
        let mut worker = ReplayWorker::spawn(file.0.clone()).unwrap();
        assert!(matches!(receive(&mut worker), ReplayEvent::Ready(Ok(_))));
        let pid = LivePid::ManifoldAbsolutePressure;
        worker.submit_next(pid).unwrap();
        assert!(matches!(
            receive(&mut worker),
            ReplayEvent::Response {
                result: Err(ReplayError::InvalidResponse),
                ..
            }
        ));
        worker.submit_next(pid).unwrap();
        let ReplayEvent::Response {
            result: Ok(read), ..
        } = receive(&mut worker)
        else {
            panic!("expected the second recorded reply")
        };
        let rows = replay_rows(pid, &read).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].sample.entry, "2");
        assert_eq!(rows[0].kind, ReplayKind::ScaleRequired);
        assert_eq!(rows[0].payload, "41 0B 65");
        assert_eq!(rows[0].sample.source, "CAN 7E8");
    }

    #[test]
    fn replay_keeps_raw_scale_evidence_and_negative_replies_separate() {
        let file=TemporaryRecording::new(br#"[
        {"request":"010B","request_type":"PIDCommand","response":"7E8 03 41 0B 64\r7E9 03 7F 01 22"},
        {"request":"0110","request_type":"PIDCommand","response":"7E8 04 41 10 00 64"}
        ]"#);
        let mut worker = ReplayWorker::spawn(file.0.clone()).unwrap();
        assert!(matches!(receive(&mut worker), ReplayEvent::Ready(Ok(_))));
        for (index, bytes, entry) in [(8, "41 10 00 64", "2"), (7, "41 0B 64", "1")] {
            let pid = crate::replay_live_pid(index).unwrap();
            worker.submit_next(pid).unwrap();
            let ReplayEvent::Response {
                result: Ok(read), ..
            } = receive(&mut worker)
            else {
                panic!("expected recorded response")
            };
            let rows = replay_rows(pid, &read).unwrap();
            assert_eq!(rows.len(), if index == 7 { 2 } else { 1 });
            assert_eq!(rows[0].kind, ReplayKind::ScaleRequired);
            assert_eq!(rows[0].sample.entry, entry);
            assert_eq!(rows[0].sample.source, "CAN 7E8");
            assert_eq!(rows[0].payload, bytes);
            assert!(
                rows[0].sample.value.is_empty()
                    && rows[0].sample.unit.is_empty()
                    && rows[0].sample.alternate_value.is_empty()
            );
            if index == 7 {
                assert_eq!(rows[1].kind, ReplayKind::Negative);
                assert_eq!(rows[1].sample.source, "CAN 7E9");
                assert_eq!(rows[1].nrc, "22");
            }
        }
    }

    #[test]
    fn vin_replay_keeps_pending_and_negative_responses_separate_from_other_streams() {
        use obdium::replay::{RecordedCanOutcome, RecordedVinStatus};
        let file = TemporaryRecording::new(
            br#"[
        {"request":"0101","request_type":"PIDCommand","response":"NO DATA"},
        {"request":"0902","request_type":"PIDCommand","response":"7E8 03 7F 09 78\r7E9 03 7F 09 22"}]"#,
        );
        let mut worker = ReplayWorker::spawn(file.0.clone()).unwrap();
        assert!(matches!(receive(&mut worker), ReplayEvent::Ready(Ok(_))));
        worker.submit_vin().unwrap();
        assert_eq!(worker.submit_readiness(), Err(ReplaySubmitError::Busy));
        assert!(!worker.can_replace());
        let ReplayEvent::Vin(Ok(read)) = receive(&mut worker) else {
            panic!()
        };
        assert_eq!(read.entry, 2);
        let RecordedCanOutcome::Replies(rows) = read.outcome else {
            panic!()
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].status, RecordedVinStatus::Pending);
        assert_eq!(rows[1].status, RecordedVinStatus::Negative(0x22));
        worker.submit_readiness().unwrap();
        assert_eq!(worker.submit_vin(), Err(ReplaySubmitError::Busy));
        assert!(matches!(receive(&mut worker), ReplayEvent::Readiness(Ok(read)) if read.entry==1));
        worker.submit_vin().unwrap();
        assert!(matches!(
            receive(&mut worker),
            ReplayEvent::Vin(Err(ReplayError::EndOfRequestStream))
        ));
        assert!(worker.can_replace());
    }

    #[test]
    fn mixed_replay_delivers_every_ecu_and_rejects_a_malformed_follow_up() {
        use obdium::{
            isotp::CanId::Standard,
            replay::{RecordedCanOutcome, RecordedNrc},
        };
        let file = TemporaryRecording::new(
            br#"[
        {"request":"0101","request_type":"PIDCommand","response":"7E8 03 7F 01 22\r7E9 06 41 01 00 01 01 00"},
        {"request":"03","request_type":"ServiceQuery","response":"7E9 02 43 00\r7EA 03 7F 03 78"},
        {"request":"03","request_type":"ServiceQuery","response":"7EA 03 7F 03 22\r7E9 02 4A 00"}]"#,
        );
        let mut worker = ReplayWorker::spawn(file.0.clone()).unwrap();
        assert!(matches!(receive(&mut worker), ReplayEvent::Ready(Ok(_))));
        let service = DtcService::Confirmed;
        worker.submit_dtcs(service).unwrap();
        assert_eq!(worker.submit_readiness(), Err(ReplaySubmitError::Busy));
        let ReplayEvent::Dtcs(DtcService::Confirmed, Ok(read)) = receive(&mut worker) else {
            panic!("missing DTC event")
        };
        assert_eq!(read.entry, 2);
        assert!(
            matches!(read.outcome, RecordedCanOutcome::Mixed{replies,negatives} if
            replies.len()==1 && replies[0].ecu==Standard(0x7E9) && replies[0].codes.is_empty() &&
            negatives==[RecordedNrc{ecu: Standard(0x7EA), code:0x78}])
        );
        worker.submit_readiness().unwrap();
        let ReplayEvent::Readiness(Ok(read)) = receive(&mut worker) else {
            panic!("missing readiness event")
        };
        assert_eq!(read.entry, 1);
        assert!(
            matches!(read.outcome, RecordedCanOutcome::Mixed{replies,negatives} if
            replies.len()==1 && !replies[0].mil_on && negatives==[RecordedNrc{ecu:Standard(0x7E8),code:0x22}])
        );
        worker.submit_dtcs(service).unwrap();
        assert!(matches!(
            receive(&mut worker),
            ReplayEvent::Dtcs(DtcService::Confirmed, Err(ReplayError::InvalidResponse))
        ));
        assert!(worker.can_replace());
    }

    #[test]
    fn dtc_replay_is_single_flight_and_independent_of_live_pid_reads() {
        let file = TemporaryRecording::new(
            br#"[
        {"request":"010C","response":"41 0C 1A F8\r"},
        {"request":"07","request_type":"ServiceQuery","response":"7E8 04 47 01 03 00"},
        {"request":"0101","request_type":"PIDCommand","response":"7E8 06 41 01 82 01 01 00"}]"#,
        );
        let mut worker = ReplayWorker::spawn(file.0.clone()).unwrap();
        assert!(matches!(receive(&mut worker), ReplayEvent::Ready(Ok(_))));
        worker.submit_readiness().unwrap();
        assert_eq!(
            worker.submit_dtcs(DtcService::Pending),
            Err(ReplaySubmitError::Busy)
        );
        assert!(matches!(receive(&mut worker), ReplayEvent::Readiness(Ok(read)) if read.entry==3));
        worker.submit_dtcs(DtcService::Pending).unwrap();
        assert!(!worker.can_replace());
        assert_eq!(
            worker.submit_next(LivePid::EngineSpeed),
            Err(ReplaySubmitError::Busy)
        );
        assert!(
            matches!(receive(&mut worker), ReplayEvent::Dtcs(DtcService::Pending, Ok(read)) if read.entry == 2)
        );
        assert!(worker.can_replace());
        worker.submit_next(LivePid::EngineSpeed).unwrap();
        assert!(
            matches!(receive(&mut worker), ReplayEvent::Response {result: Ok(read), ..} if read.entry == 1)
        );
        worker.submit_dtcs(DtcService::Pending).unwrap();
        assert!(matches!(
            receive(&mut worker),
            ReplayEvent::Dtcs(_, Err(ReplayError::EndOfRequestStream))
        ));
    }

    #[test]
    fn incomplete_snapshot_rejects_even_a_contiguous_monitor_prefix() {
        let file = TemporaryRecording::new(
            br#"{"request":"0600","request_type":"Arbitrary","response":"7E8 06 46 00 80 00 00 00"}
{"request":"0601","request_type":"Arbitrary","response":"NO DATA"}
{"request":"01"#,
        );
        let mut worker = ReplayWorker::spawn(file.0.clone()).unwrap();
        assert!(
            matches!(receive(&mut worker), ReplayEvent::Ready(Ok(data)) if data.summary.incomplete_final_entry && data.entries.is_none() && data.monitors.text.is_empty())
        );
        worker.submit_vin().unwrap();
        assert!(matches!(
            receive(&mut worker),
            ReplayEvent::Vin(Err(ReplayError::InvalidRecording))
        ));
        worker.submit_readiness().unwrap();
        assert!(matches!(
            receive(&mut worker),
            ReplayEvent::Readiness(Err(ReplayError::InvalidRecording))
        ));
        worker.submit_dtcs(DtcService::Confirmed).unwrap();
        assert!(matches!(
            receive(&mut worker),
            ReplayEvent::Dtcs(_, Err(ReplayError::InvalidRecording))
        ));
        worker
            .submit_monitor(crate::monitor::Query::parse("1", "01").unwrap())
            .unwrap();
        assert!(matches!(
            receive(&mut worker),
            ReplayEvent::Monitor(_, Err(obdium::mid::RecordedMonitorError::NoRecording))
        ));
    }

    #[test]
    fn monitor_uses_loaded_snapshot_and_does_not_consume_live_replay() {
        let file = TemporaryRecording::new(br#"[
        {"request":"0600","request_type":"Arbitrary","response":"7E8 06 46 00 80 00 00 00\r7E9 06 46 00 80 00 00 00"},
        {"request":"0601","request_type":"Arbitrary","response":"7E8 10 0A 46 01 A1 FE 80 01\r7E8 21 00 00 FF FF"},
        {"request":"010C","response":"41 0C 1A F8\r"}]"#);
        let mut worker = ReplayWorker::spawn(file.0.clone()).unwrap();
        assert!(
            matches!(receive(&mut worker), ReplayEvent::Ready(Ok(data)) if data.monitors.text == "#1 0600 · #2 0601")
        );
        std::fs::write(&file.0, b"[]").unwrap();
        let query = crate::monitor::Query::parse("1", "01").unwrap();
        worker.submit_monitor(query).unwrap();
        assert!(!worker.can_replace());
        assert_eq!(
            worker.submit_next(LivePid::EngineSpeed),
            Err(ReplaySubmitError::Busy)
        );
        let ReplayEvent::Monitor(actual, Ok(rows)) = receive(&mut worker) else {
            panic!("missing monitor evidence")
        };
        assert_eq!(actual, query);
        assert!(worker.can_replace());
        assert_eq!(rows.len(), 2);
        let (display, limited) = crate::monitor::display_rows(&rows);
        assert!(!limited);
        assert_eq!(display[0].source, "CAN 7E8");
        assert_eq!(display[0].words, "8001 / 0000 / FFFF");
        assert_eq!(display[0].scaling, "FE");
        assert_eq!(display[1].source, "CAN 7E9");
        assert_eq!(display[1].kind, crate::MonitorKind::Missing);
        assert!(display[1].words.is_empty());
        worker.submit_next(LivePid::EngineSpeed).unwrap();
        assert!(
            matches!(receive(&mut worker), ReplayEvent::Response { result: Ok(read), .. } if read.entry == 3)
        );
    }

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
            result.and_then(|read| replay_rows(pid, &read))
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
