//! Parse only the two monitor schemas. A file can describe a source and a
//! number. It cannot confer adapter access, ECU support or scale evidence.
#[cfg(test)]
mod tests;

use super::super::{
    record::{Document, Object, Sample, Series, SharedDocument, MAX_BYTES, SCHEMA, SHARED_SCHEMA},
    Period, PERIODS,
};
use crate::{diagnostic_view, oem_profiles, report_export, REPLAY_LIVE_PIDS};
use obdium::{live_data::LivePid, live_history::MAX_LIVE_HISTORY_SERIES, pid_support::EcuSource};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Source {
    Address(EcuSource),
    Alias(u16),
}

fn address(text: &str) -> Option<Source> {
    let source = if let Some(id) = text.strip_prefix("CAN ") {
        let value = u32::from_str_radix(id, 16).ok()?;
        match id.len() {
            3 if value <= 0x7ff => EcuSource::Can11(value as u16),
            8 if value <= 0x1fff_ffff => EcuSource::Can29(value),
            _ => return None,
        }
    } else {
        let id = text.strip_prefix(diagnostic_view::LEGACY_PREFIX)?;
        EcuSource::Legacy(u8::from_str_radix(id, 16).ok()?)
    };
    (diagnostic_view::source_text(source) == text).then_some(Source::Address(source))
}

fn alias(text: &str) -> Option<Source> {
    let index = text.strip_prefix("ECU ")?.parse::<u16>().ok()?;
    (index > 0 && usize::from(index) <= MAX_LIVE_HISTORY_SERIES && text == format!("ECU {index}"))
        .then_some(Source::Alias(index))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    Demo,
    DeclaredDemo,
    DeclaredSession,
}

impl Origin {
    fn label(self) -> &'static str {
        match self {
            Self::Demo | Self::DeclaredDemo => "simulated",
            Self::DeclaredSession => "diagnostic_session",
        }
    }
}

pub(super) struct Track {
    pub pid: LivePid,
    pub source: Source,
    pub period: Period,
    pub samples: Vec<Sample>,
    pub last_read: Option<u64>,
    pub latency: Option<u64>,
}

pub(super) struct Archive {
    pub origin: Origin,
    pub shared: bool,
    pub tracks: Vec<Track>,
    pub sources: Vec<Source>,
    /// Elapsed nanoseconds since the oldest event. Simultaneous ECU
    /// observations occupy the same position in the transport controls.
    pub instants: Vec<u64>,
    // One PID transaction can deliver a reading for one ECU and a gap for
    // another. Index known transaction times before filtering the chart.
    requests: BTreeSet<(u8, u64)>,
    pub oldest: u64,
    chart: bool,
}

impl Track {
    fn parse(series: Series, shared: bool) -> Option<Self> {
        let pid = REPLAY_LIVE_PIDS
            .into_iter()
            .find(|pid| pid.read_code() == Some(series.pid.as_str()))?;
        if series.unit != pid.canonical_unit().as_str() {
            return None;
        }
        let source = if shared {
            alias(&series.ecu)?
        } else {
            address(&series.ecu)?
        };
        let period = PERIODS
            .into_iter()
            .find(|p| p.duration().as_secs() == series.target_period_s)?;
        let range = pid.recorded_value_range()?;
        let samples = series.samples;
        if samples.iter().any(|s| !range.contains(&s.value))
            || samples.windows(2).any(|s| s[0].age_ns <= s[1].age_ns)
        {
            return None;
        }
        let last_read = series.last_read_age_ns;
        let latency = series.last_read_latency_ns;
        if latency.is_some() && (shared || last_read.is_none()) {
            return None;
        }
        let expected = match (last_read, samples.last()) {
            (None, None) => "waiting",
            (Some(at), Some(s)) if at == s.age_ns => "observed",
            (Some(at), Some(s)) if at < s.age_ns && s.gap_after => "missing",
            (Some(_), None) => "missing",
            _ => return None,
        };
        if series.latest_status != expected {
            return None;
        }
        Some(Self {
            pid,
            source,
            period,
            samples,
            last_read,
            latency,
        })
    }
}

impl Archive {
    pub fn read(path: &Path) -> Result<Self, ReadFailure> {
        let file_path = report_export::destination(path, "json").ok_or(ReadFailure::Invalid)?;
        let file = oem_profiles::open_regular_file(&file_path).map_err(|_| ReadFailure::Io)?;
        let len = file.metadata().map_err(|_| ReadFailure::Io)?.len();
        if len > MAX_BYTES as u64 {
            return Err(ReadFailure::TooLarge);
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ReadFailure::Io)?;
        if bytes.len() > MAX_BYTES {
            return Err(ReadFailure::TooLarge);
        }
        if bytes.len() as u64 != len {
            return Err(ReadFailure::Io);
        }
        Self::parse(&bytes).ok_or(ReadFailure::Invalid)
    }

    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() || bytes.len() > MAX_BYTES {
            return None;
        }
        if let Ok(Object(doc)) = serde_json::from_slice::<Object<Document<'_>>>(bytes) {
            if doc.schema != SCHEMA
                || !doc.selected_utc.ends_with('Z')
                || OffsetDateTime::parse(doc.selected_utc, &Rfc3339).is_err()
            {
                return None;
            }
            return Self::validate(
                doc.origin,
                doc.scope,
                doc.series,
                Some(doc.completed_reads_in_run),
            );
        }
        let Object(doc) = serde_json::from_slice::<Object<SharedDocument<'_>>>(bytes).ok()?;
        if doc.schema != SHARED_SCHEMA {
            return None;
        }
        Self::validate(doc.origin, doc.scope, doc.series, None)
    }

    fn validate(
        origin: &str,
        scope: &str,
        series: Vec<Series>,
        completed: Option<u64>,
    ) -> Option<Self> {
        let origin = match origin {
            "simulated" => Origin::DeclaredDemo,
            "diagnostic_session" => Origin::DeclaredSession,
            _ => return None,
        };
        let chart = match scope {
            "chart" if series.len() <= 6 => true,
            "retained" => false,
            _ => return None,
        };
        let shared = completed.is_none();
        let mut tracks = Vec::with_capacity(series.len());
        let mut sources = Vec::new();
        let mut seen = BTreeSet::new();
        let mut channels = BTreeMap::new();
        let mut readings = BTreeSet::new();
        for row in series {
            let item = Track::parse(row, shared)?;
            let id = item.pid.number();
            // The monitor schedules one transaction per PID, including
            // responders that were absent from the last successful read.
            let channel = (item.period, item.last_read, item.latency);
            if !seen.insert((id, item.source))
                || channels
                    .insert(id, channel)
                    .is_some_and(|prev| prev != channel)
            {
                return None;
            }
            if !sources.contains(&item.source) {
                if shared && item.source != Source::Alias((sources.len() + 1) as u16) {
                    return None;
                }
                sources.push(item.source);
            }
            for sample in &item.samples {
                readings.insert((id, sample.age_ns));
            }
            tracks.push(item);
        }
        if readings.is_empty() {
            return None;
        }
        readings.extend(
            tracks
                .iter()
                .filter_map(|s| Some((s.pid.number(), s.last_read?))),
        );
        if completed.is_some_and(|n| n < readings.len() as u64) {
            return None;
        }
        // An intervening reply on the same channel cannot simply be
        // omitted from the middle of an unbroken trace.
        for track in &tracks {
            let id = track.pid.number();
            if track.samples.windows(2).any(|pair| {
                !pair[0].gap_after
                    && readings
                        .range((id, pair[1].age_ns + 1)..(id, pair[0].age_ns))
                        .next()
                        .is_some()
            }) {
                return None;
            }
        }
        let ages = readings
            .iter()
            .map(|&(_, age)| age)
            .collect::<BTreeSet<_>>();
        if shared && ages.first() != Some(&0) {
            return None;
        }
        let oldest = *ages.last()?;
        let instants = ages.into_iter().rev().map(|age| oldest - age).collect();
        Some(Self {
            origin,
            shared,
            tracks,
            sources,
            instants,
            requests: readings,
            oldest,
            chart,
        })
    }

    pub fn latest(&self, track: &Track, cutoff: u64) -> Option<u64> {
        if let Some(age) = track.last_read.filter(|&age| age >= cutoff) {
            return Some(age);
        }
        let last = track.samples.iter().rev().find(|s| s.age_ns >= cutoff)?;
        if last.gap_after {
            let pid = track.pid.number();
            if let Some(&(_, age)) = self
                .requests
                .range((pid, cutoff)..(pid, last.age_ns))
                .next()
            {
                return Some(age);
            }
        }
        Some(last.age_ns)
    }

    pub fn end(&self) -> u64 {
        self.instants.last().copied().unwrap_or_default()
    }

    pub fn sharing_copy(&self) -> Option<Vec<u8>> {
        let youngest = self.oldest.checked_sub(self.end())?;
        let mut series = Vec::with_capacity(self.tracks.len());
        for track in &self.tracks {
            let n = self.sources.iter().position(|v| *v == track.source)? + 1;
            let mut samples = track.samples.clone();
            for s in &mut samples {
                s.age_ns = s.age_ns.checked_sub(youngest)?;
            }
            let last_read_age_ns = match track.last_read {
                Some(t) => Some(t.checked_sub(youngest)?),
                None => None,
            };
            let status = match (last_read_age_ns, samples.last()) {
                (None, _) => "waiting",
                (Some(t), Some(sample)) if sample.age_ns == t => "observed",
                _ => "missing",
            };
            series.push(Series {
                pid: track.pid.read_code()?.to_owned(),
                ecu: format!("ECU {n}"),
                unit: track.pid.canonical_unit().as_str().to_owned(),
                target_period_s: track.period.duration().as_secs(),
                last_read_age_ns,
                last_read_latency_ns: None,
                latest_status: status.to_owned(),
                samples,
            });
        }
        let doc = SharedDocument {
            schema: SHARED_SCHEMA,
            origin: self.origin.label(),
            scope: if self.chart { "chart" } else { "retained" },
            series,
        };
        let bytes = serde_json::to_vec_pretty(&doc).ok()?;
        let checked = Self::parse(&bytes)?;
        (checked.shared && checked.instants == self.instants).then_some(bytes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReadFailure {
    Io,
    Invalid,
    TooLarge,
}
