//! A local observation export belongs to a single accepted worker result.
//! Prepared JSON never grants access to the adapter or to a filesystem path.
use super::{
    DiagnosticSession, DiagnosticSessionNotice, DiagnosticSessionPhase, DtcService, EcuSource,
};
use crate::readiness::{EcuReadiness, ReadinessReadStatus};
use serde::Serialize;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// Bound an unattended file selection. The observation age is recorded separately.
const SELECTION_LIMIT: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReportKind {
    Dtcs,
    Readiness,
}

pub struct DiagnosticReport {
    // The session owns the only strong reference. A new accepted read always
    // uses a different owner, even for an identical value and timestamp.
    owner: Weak<()>,
    requested: Instant,
    bytes: Vec<u8>,
}

pub(super) fn selection_current(owner: &Weak<()>, requested: Instant, now: Instant) -> bool {
    // On Windows a small backwards step can produce Some(Duration::ZERO).
    now >= requested
        && owner.strong_count() == 1
        && now
            .checked_duration_since(requested)
            .is_some_and(|age| age < SELECTION_LIMIT)
}

impl DiagnosticReport {
    pub fn json(&self) -> Option<&[u8]> {
        self.current_at(Instant::now())
            .then_some(self.bytes.as_slice())
    }

    fn current_at(&self, now: Instant) -> bool {
        selection_current(&self.owner, self.requested, now)
    }
}

#[derive(Serialize)]
struct Document<'a> {
    format: &'static str,
    version: u8,
    requested_at_unix_ms: u64,
    observation_age_ms: u64,
    observation: Observation<'a>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Observation<'a> {
    Dtcs {
        service: &'static str,
        category: &'static str,
        replies: Vec<Codes<'a>>,
        missing_sources: &'a [EcuSource],
    },
    Readiness {
        service: &'static str,
        replies: &'a [EcuReadiness],
        missing_sources: &'a [EcuSource],
        unsupported_sources: &'a [EcuSource],
    },
}

#[derive(Serialize)]
struct Codes<'a> {
    source: EcuSource,
    codes: Vec<&'a str>,
}

impl DiagnosticSession {
    pub fn report_kind(&self) -> Option<ReportKind> {
        if self.phase != DiagnosticSessionPhase::Connected
            || self.notice != DiagnosticSessionNotice::ReadComplete
            || self.closing
            || self.pending.is_some()
            || self.failure.is_some()
            || self.report_owner.is_none()
        {
            return None;
        }
        match (&self.dtc_read, &self.readiness_read) {
            (Some(read), None) if !read.replies.is_empty() => Some(ReportKind::Dtcs),
            (None, Some(read))
                if read.status == ReadinessReadStatus::Observed && !read.replies.is_empty() =>
            {
                Some(ReportKind::Readiness)
            }
            _ => None,
        }
    }

    /// Export only typed observations. No terminal input, port names, VIN,
    /// adapter banners, file paths or third-party descriptions are included.
    pub fn prepare_report(&self, kind: ReportKind) -> Option<DiagnosticReport> {
        if self.report_kind() != Some(kind) {
            return None;
        }
        let requested = Instant::now();
        let requested_at = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        let (observed_at, observation) = match kind {
            ReportKind::Dtcs => {
                let read = self.dtc_read()?;
                let category = match read.service {
                    DtcService::Confirmed => "confirmed",
                    DtcService::Pending => "pending",
                    DtcService::Permanent => "permanent",
                };
                let replies = read
                    .replies
                    .iter()
                    .map(|reply| Codes {
                        source: reply.ecu,
                        codes: reply.codes.iter().map(|code| code.code.as_str()).collect(),
                    })
                    .collect();
                (
                    self.dtc_observed_at()?,
                    Observation::Dtcs {
                        service: std::str::from_utf8(read.service.request()).ok()?,
                        category,
                        replies,
                        missing_sources: &read.missing_sources,
                    },
                )
            }
            ReportKind::Readiness => {
                let read = self.readiness_read()?;
                (
                    self.readiness_observed_at()?,
                    Observation::Readiness {
                        service: "0101",
                        replies: &read.replies,
                        missing_sources: &read.missing_sources,
                        unsupported_sources: &read.unsupported_sources,
                    },
                )
            }
        };
        if requested < observed_at {
            return None;
        }
        let age = requested.duration_since(observed_at);
        let document = Document {
            format: "obdium-diagnostic-observation",
            version: 1,
            requested_at_unix_ms: u64::try_from(requested_at.as_millis()).ok()?,
            observation_age_ms: u64::try_from(age.as_millis()).ok()?,
            observation,
        };
        Some(DiagnosticReport {
            owner: Arc::downgrade(self.report_owner.as_ref()?),
            requested,
            bytes: serde_json::to_vec(&document).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_export_expires_at_the_selection_limit_and_rejects_reversed_time() {
        let owner = Arc::new(());
        let requested = Instant::now();
        let report = DiagnosticReport {
            owner: Arc::downgrade(&owner),
            requested,
            bytes: Vec::new(),
        };
        assert!(report.current_at(requested));
        assert!(report.current_at(requested + SELECTION_LIMIT - Duration::from_nanos(1)));
        assert!(!report.current_at(requested + SELECTION_LIMIT));
        assert!(!report.current_at(requested - Duration::from_nanos(1)));
        drop(owner);
        assert!(report.json().is_none());
    }
}
