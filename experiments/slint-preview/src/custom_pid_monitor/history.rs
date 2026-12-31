//! A rolling, typed projection of completed attempts. It never schedules a request.
use crate::diagnostic_view::valid_custom_measurement;
use obdium::custom_pid::{
    CustomPidEcuStatus, CustomPidMeasurement, CustomPidRead, CustomPidReadStatus,
};
use obdium::live_history::{MAX_LIVE_HISTORY_SAMPLES_PER_SERIES, MAX_LIVE_HISTORY_SERIES};
use obdium::pid_support::EcuSource;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Reading {
    Value(CustomPidMeasurement),
    Negative(u8),
    Missing,
    AdapterNoData,
    NoEcuReply,
    Invalid,
    Failed,
    Outside,
}

impl Reading {
    pub(super) fn value(self) -> Option<CustomPidMeasurement> {
        if let Self::Value(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

pub(super) struct Frame {
    pub(super) at: Instant,
    replies: BTreeMap<EcuSource, Reading>,
}

impl Frame {
    // The core reports both responders and targets that did not respond.
    // Do not turn a missing target into zero or attribute an adapter error to it.
    fn checked(at: Instant, read: &CustomPidRead) -> Option<Self> {
        let count = read.replies.len().checked_add(read.missing_sources.len())?;
        if !(1..=MAX_LIVE_HISTORY_SERIES).contains(&count)
            || (read.status == CustomPidReadStatus::Observed) == read.replies.is_empty()
        {
            return None;
        }
        let mut replies = BTreeMap::new();
        for reply in &read.replies {
            let reading = match &reply.status {
                CustomPidEcuStatus::Value(value) if valid_custom_measurement(read, value) => {
                    Reading::Value(*value)
                }
                CustomPidEcuStatus::Value(_) => Reading::Invalid,
                CustomPidEcuStatus::NegativeResponse { code } => Reading::Negative(*code),
            };
            if replies.insert(reply.source, reading).is_some() {
                return None;
            }
        }
        let missing = match read.status {
            CustomPidReadStatus::Observed => Reading::Missing,
            CustomPidReadStatus::AdapterNoData => Reading::AdapterNoData,
            CustomPidReadStatus::NoEcuReply => Reading::NoEcuReply,
        };
        for source in &read.missing_sources {
            if replies.insert(*source, missing).is_some() {
                return None;
            }
        }
        Some(Self { at, replies })
    }

    pub(super) fn reading(&self, source: Option<EcuSource>) -> Reading {
        if self.replies.is_empty() {
            return Reading::Failed;
        }
        source
            .and_then(|id| self.replies.get(&id))
            .copied()
            .unwrap_or(Reading::Outside)
    }
}

#[derive(Default)]
pub(super) struct History {
    pub(super) origin: Option<Instant>,
    pub(super) frames: VecDeque<Frame>,
}

impl History {
    pub(super) fn sources(&self) -> Vec<EcuSource> {
        self.frames
            .iter()
            .flat_map(|frame| frame.replies.keys().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub(super) fn record(&mut self, at: Instant, read: &CustomPidRead) -> bool {
        Frame::checked(at, read).is_some_and(|frame| self.push(frame))
    }

    // Only the time of the failure is known, never an ECU observation time.
    pub(super) fn failed(&mut self, at: Instant) {
        self.push(Frame {
            at,
            replies: BTreeMap::new(),
        });
    }

    fn push(&mut self, frame: Frame) -> bool {
        if self.frames.back().is_some_and(|last| last.at >= frame.at) {
            return false;
        }
        if self.frames.len() == MAX_LIVE_HISTORY_SAMPLES_PER_SERIES {
            self.frames.pop_front();
        }
        self.origin.get_or_insert(frame.at);
        self.frames.push_back(frame);
        true
    }
}
