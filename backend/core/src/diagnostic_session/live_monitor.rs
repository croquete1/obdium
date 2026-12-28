//! Explicit, temporary monitoring over the existing one-shot read path.
//! No worker, timer, raw command or queue of missed intervals lives here.
//! The caller polls the session first, then advances the monitor on its UI tick.
use super::{DiagnosticSession, DiagnosticSessionError, DiagnosticSessionPhase};
use crate::diagnostic_worker::CapabilitySnapshot;
use crate::live_data::{LivePid, LiveRead, LIVE_PIDS};
use crate::live_history::{LiveHistory, MAX_LIVE_HISTORY_SERIES};
use crate::pid_support::{EcuSource, PidSupport};
use crate::protocol::ObdProtocol;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Includes refresh probes. An individual worker transaction may itself
/// require several protocol frames, e.g. a configured MAP/MAF measurement.
const MIN_TRANSACTION_SPACING: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    Two,
    #[default]
    Five,
    Ten,
    Thirty,
}

impl Period {
    pub fn duration(self) -> Duration {
        Duration::from_secs(match self {
            Self::Two => 2,
            Self::Five => 5,
            Self::Ten => 10,
            Self::Thirty => 30,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitorState {
    Running,
    Paused,
    Stopped,
    /// Another explicit task has taken the worker.
    Interrupted,
    SourcesChanged,
    Disconnected,
    Failed,
}

#[derive(Debug)]
pub struct Channel {
    pid: LivePid,
    period: Period,
    sources: Vec<EcuSource>,
    next_due: Instant,
    observed_at: Option<Instant>,
    latency: Option<Duration>,
}

impl Channel {
    pub fn pid(&self) -> LivePid {
        self.pid
    }

    pub fn period(&self) -> Period {
        self.period
    }

    pub fn sources(&self) -> &[EcuSource] {
        &self.sources
    }

    pub fn observed_at(&self) -> Option<Instant> {
        self.observed_at
    }

    /// From dispatch of this read to completion on the worker, excluding
    /// any preceding capability probe and time waiting for the UI tick.
    pub fn latency(&self) -> Option<Duration> {
        self.latency
    }

    fn matches(&self, read: &LiveRead) -> bool {
        read.pid == self.pid
            && !read.readings.is_empty()
            && read.readings.iter().all(|reading| {
                reading.value.value.is_finite() && reading.value.unit == self.pid.canonical_unit()
            })
            && read.readings.len() + read.missing_sources.len() == self.sources.len()
            && self.sources.iter().all(|source| {
                read.readings
                    .iter()
                    .filter(|row| row.source == *source)
                    .count()
                    + read
                        .missing_sources
                        .iter()
                        .filter(|id| *id == source)
                        .count()
                    == 1
            })
    }
}

fn sources(snapshot: &CapabilitySnapshot, pid: Option<LivePid>) -> Vec<EcuSource> {
    let mut ids = snapshot
        .sources()
        .filter(|&source| {
            pid.is_none_or(|pid| {
                snapshot.reported_support(source, pid) == PidSupport::ReportedSupported
            })
        })
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Probe,
    Read(usize),
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    step: Step,
    sent: Instant,
    discard: bool,
}

/// Short-lived access to a frozen monitor selection. A file picker can outlive
/// its session. Workers receive only weak references and cannot extend access.
pub struct MonitorSelection {
    owner: Weak<()>,
    run: Option<Weak<()>>,
    requested: Instant,
}

impl MonitorSelection {
    pub(crate) fn issue(owner: &mut Option<Arc<()>>) -> Self {
        let handle = owner.insert(Arc::new(()));
        Self {
            owner: Arc::downgrade(handle),
            run: None,
            requested: Instant::now(),
        }
    }

    pub fn current(&self) -> bool {
        self.current_at(Instant::now())
    }

    pub(crate) fn current_at(&self, now: Instant) -> bool {
        super::report::selection_current(&self.owner, self.requested, now)
            && self.run.as_ref().is_none_or(|run| run.strong_count() == 1)
    }
}

#[derive(Debug)]
pub struct LiveMonitor {
    selection: Option<Arc<()>>,
    owner: Weak<()>,
    generation: u64,
    sequence: Option<u64>,
    protocol: ObdProtocol,
    ecus: Vec<EcuSource>,
    channels: Vec<Channel>,
    pending: Option<Pending>,
    state: MonitorState,
    earliest: Instant,
    last_tick: Instant,
    // Keep only accepted results of this run. A later manual read, a value
    // preceding Start or a completion during Pause never enters this history.
    history: LiveHistory,
    completed: u64,
}

impl LiveMonitor {
    /// A snapshot is useful for selecting the signals, but can never arm
    /// dispatch. Start needs a fresh, unused checkpoint for this session.
    pub fn start(
        session: &DiagnosticSession,
        selection: &[(LivePid, Period)],
        now: Instant,
    ) -> Result<Self, DiagnosticSessionError> {
        if selection.is_empty() || selection.len() > LIVE_PIDS.len() {
            return Err(DiagnosticSessionError::UnsupportedMeasurement);
        }
        let snapshot = session
            .capabilities()
            .filter(|_| session.has_current_probe())
            .ok_or(DiagnosticSessionError::CapabilityProbeRequired)?;
        let mut channels = Vec::with_capacity(selection.len());
        let mut count = 0;
        for (index, &(pid, period)) in selection.iter().enumerate() {
            let ids = sources(snapshot, Some(pid));
            count += ids.len();
            if !session.can_read_live(pid)
                || ids.is_empty()
                || count > MAX_LIVE_HISTORY_SERIES
                || selection[..index]
                    .iter()
                    .any(|&(previous, _)| previous == pid)
            {
                return Err(DiagnosticSessionError::UnsupportedMeasurement);
            }
            channels.push(Channel {
                pid,
                period,
                sources: ids,
                next_due: now,
                observed_at: None,
                latency: None,
            });
        }
        Ok(Self {
            selection: None,
            owner: Arc::downgrade(&session.identity),
            generation: session.generation,
            sequence: session.last_sequence,
            protocol: snapshot.protocol,
            ecus: sources(snapshot, None),
            channels,
            pending: None,
            state: MonitorState::Running,
            earliest: now,
            last_tick: now,
            history: LiveHistory::default(),
            completed: 0,
        })
    }

    /// Check the worker directly, including the interval before the next UI tick.
    pub fn can_export(&self, session: &DiagnosticSession) -> bool {
        matches!(self.state, MonitorState::Paused | MonitorState::Stopped)
            && self.completed != 0
            && self.pending.is_none()
            && self.owner.ptr_eq(&Arc::downgrade(&session.identity))
            && self.generation == session.generation
            && session.last_sequence == self.sequence
            && session.can_probe()
            && session.failure().is_none()
            && self.matches_current_network(session)
    }

    fn matches_current_network(&self, session: &DiagnosticSession) -> bool {
        session
            .live_history()
            .same_network(self.protocol, &self.ecus)
            && session.capabilities().is_none_or(|s| self.same_network(s))
    }

    pub fn select_history(&mut self, session: &mut DiagnosticSession) -> Option<MonitorSelection> {
        if !self.can_export(session) {
            return None;
        }
        let mut selection = MonitorSelection::issue(&mut session.monitor_export_owner);
        selection.run = Some(Arc::downgrade(self.selection.insert(Arc::new(()))));
        Some(selection)
    }

    pub fn state(&self) -> MonitorState {
        self.state
    }
    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }
    pub fn history(&self) -> &LiveHistory {
        &self.history
    }
    pub fn completed(&self) -> u64 {
        self.completed
    }
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn active(&self) -> bool {
        matches!(self.state, MonitorState::Running | MonitorState::Paused)
    }

    pub fn pause(&mut self) {
        if self.state != MonitorState::Running {
            return;
        }
        self.state = MonitorState::Paused;
        if let Some(pending) = &mut self.pending {
            pending.discard = true;
        }
    }

    pub fn resume(&mut self) {
        if self.state != MonitorState::Paused {
            return;
        }
        self.selection = None;
        self.history.break_trends();
        self.state = MonitorState::Running;
    }

    /// Do not recall a command already sent. No new step is dispatched and
    /// no remaining completion is collected by this monitor.
    pub fn stop(&mut self) {
        if self.active() {
            self.selection = None;
            // A late probe can invalidate the displayed network. Keep its
            // identity just for that check. Never collect a stopped read.
            self.pending = self.pending.filter(|p| matches!(p.step, Step::Probe));
            self.state = MonitorState::Stopped;
        }
    }

    fn invalidate(&mut self, reason: MonitorState) -> bool {
        let changed = self.state != reason;
        self.selection = None;
        self.state = reason;
        self.pending = None;
        self.channels.clear();
        self.ecus.clear();
        self.history.clear();
        self.completed = 0;
        changed
    }

    fn same_network(&self, snapshot: &CapabilitySnapshot) -> bool {
        snapshot.protocol == self.protocol
            && sources(snapshot, None) == self.ecus
            && self
                .channels
                .iter()
                .all(|channel| sources(snapshot, Some(channel.pid)) == channel.sources)
    }

    fn accept_read(
        &mut self,
        session: &DiagnosticSession,
        index: usize,
        sent: Instant,
        now: Instant,
    ) -> bool {
        let (Some(channel), Some(read), Some(at)) = (
            self.channels.get_mut(index),
            session.live_read(),
            session.live_observed_at(),
        ) else {
            return false;
        };
        if !channel.matches(read)
            || at < sent
            || at > now
            || channel.observed_at.is_some_and(|last| at <= last)
        {
            return false;
        }
        if let Some(configured) = session.configured_live_read() {
            self.history.record_configured(configured, at);
        } else {
            self.history.record(read, at);
        }
        channel.observed_at = Some(at);
        channel.latency = at.checked_duration_since(sent);
        self.completed = self.completed.saturating_add(1);
        true
    }

    /// One advance can complete a step or submit a step, never both.
    /// No polling occurs while waiting for the worker. A foreground action
    /// supersedes this run, even if it reads the very same PID.
    pub fn advance(&mut self, session: &mut DiagnosticSession, now: Instant) -> bool {
        if !self.owner.ptr_eq(&Arc::downgrade(&session.identity))
            || self.generation != session.generation
            || session.is_closing()
        {
            return self.invalidate(MonitorState::Disconnected);
        }
        if session.failure().is_some() {
            return self.invalidate(MonitorState::Failed);
        }
        if matches!(
            session.phase(),
            DiagnosticSessionPhase::Disconnecting
                | DiagnosticSessionPhase::Disconnected
                | DiagnosticSessionPhase::Stopping
        ) {
            return self.invalidate(MonitorState::Disconnected);
        }
        // A foreground probe belongs to the operator. A probe that we
        // submitted before Stop is still ours, even after the timer stops.
        let stopped_probe = self.state == MonitorState::Stopped && self.pending.is_some();
        let foreground = self.sequence != session.last_sequence;
        if (stopped_probe || foreground) && session.can_probe() && !self.channels.is_empty() {
            if stopped_probe {
                self.pending = None;
            }
            if !self.matches_current_network(session)
                || (stopped_probe && !foreground && !session.has_current_probe())
            {
                if !foreground {
                    session.capability_checkpoint_available = false;
                }
                return self.invalidate(MonitorState::SourcesChanged);
            }
            if !self.active() {
                self.sequence = session.last_sequence;
            }
        }
        if !self.active() {
            return false;
        }
        if now < self.last_tick {
            return self.invalidate(MonitorState::Failed);
        }
        self.last_tick = now;
        if session.last_sequence != self.sequence {
            self.pending = None;
            self.state = MonitorState::Interrupted;
            return true;
        }
        if let Some(pending) = self.pending {
            if session.pending.is_some() {
                return false;
            }
            self.pending = None;
            if !session.can_probe() {
                return self.invalidate(MonitorState::Failed);
            }
            match pending.step {
                Step::Probe => {
                    if !session.has_current_probe()
                        || !session.capabilities().is_some_and(|s| self.same_network(s))
                    {
                        session.capability_checkpoint_available = false;
                        return self.invalidate(MonitorState::SourcesChanged);
                    }
                }
                Step::Read(index) => {
                    if !pending.discard && !self.accept_read(session, index, pending.sent, now) {
                        return self.invalidate(MonitorState::Failed);
                    }
                }
            }
            return true;
        }
        if self.state != MonitorState::Running || now < self.earliest || !session.can_probe() {
            return false;
        }
        let Some(next) = now.checked_add(MIN_TRANSACTION_SPACING) else {
            return self.invalidate(MonitorState::Failed);
        };
        // Refresh one transaction slot ahead of the target. Refreshing only
        // when the read is due would add a second to every unloaded interval.
        let armed = session.has_current_probe();
        let horizon = if armed { now } else { next };
        let Some((index, channel)) = self
            .channels
            .iter()
            .enumerate()
            .filter(|(_, c)| c.next_due <= horizon)
            .min_by_key(|(_, c)| c.next_due)
        else {
            return false;
        };
        let step = if armed {
            let Some(due) = now.checked_add(channel.period.duration()) else {
                return self.invalidate(MonitorState::Failed);
            };
            if session.read_live(channel.pid).is_err() {
                return self.invalidate(MonitorState::Failed);
            }
            self.channels[index].next_due = due;
            Step::Read(index)
        } else {
            if session.probe().is_err() {
                return self.invalidate(MonitorState::Failed);
            }
            Step::Probe
        };
        self.earliest = next;
        self.sequence = session.last_sequence;
        self.pending = Some(Pending {
            step,
            sent: now,
            discard: false,
        });
        true
    }
}
