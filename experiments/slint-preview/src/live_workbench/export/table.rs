//! Only typed measurements enter these encoders. Ages are measured backwards
//! from the selection with the monotonic clock. A discontinuity has no
//! fabricated wall timestamp. One marker can cover several missed requests.
use super::{Lane, Snapshot};
use crate::diagnostic_view;
use obdium::live_history::{LiveHistorySample, MAX_LIVE_HISTORY_SAMPLES_PER_SERIES};
use serde::Serialize;
use std::fmt::Write;
use std::time::{Duration, Instant};

#[derive(Serialize)]
pub(super) struct Document<'a> {
    schema: &'static str,
    origin: &'static str,
    selected_utc: &'a str,
    scope: &'static str,
    completed_reads_in_run: u64,
    series: Vec<Series>,
}

#[derive(Serialize)]
struct Series {
    pid: String,
    ecu: String,
    unit: &'static str,
    target_period_s: u64,
    last_read_age_ns: Option<u64>,
    last_read_latency_ns: Option<u64>,
    latest_status: &'static str,
    samples: Vec<Sample>,
}

#[derive(Serialize)]
struct Sample {
    age_ns: u64,
    value: f32,
    gap_after: bool,
}

fn nanos(duration: Duration) -> Option<u64> {
    duration.as_nanos().try_into().ok()
}

fn age(now: Instant, observed: Instant) -> Option<u64> {
    nanos(now.checked_duration_since(observed)?)
}

fn series(input: &Snapshot, lane: &Lane) -> Option<Series> {
    let unit = lane.pid.canonical_unit();
    let mut samples = Vec::<Sample>::new();
    if let Some(history) = input
        .history
        .series_for(lane.pid)
        .find(|s| s.source == lane.source)
    {
        let skip = history.samples().count().saturating_sub(input.limit());
        let mut positions = history.positions();
        for _ in 0..skip {
            positions.find(Option::is_some)?;
        }
        for item in positions {
            let Some(&LiveHistorySample {
                observed_at,
                value,
                unit: actual,
            }) = item
            else {
                if let Some(last) = samples.last_mut() {
                    last.gap_after = true;
                }
                continue;
            };
            let age_ns = age(input.now, observed_at)?;
            if actual != unit
                || !value.is_finite()
                || samples.len() >= MAX_LIVE_HISTORY_SAMPLES_PER_SERIES
                || samples.last().is_some_and(|last| last.age_ns <= age_ns)
            {
                return None;
            }
            samples.push(Sample {
                age_ns,
                value,
                gap_after: false,
            });
        }
    }
    let last_read_age_ns = match lane.at {
        Some(at) => Some(age(input.now, at)?),
        None => None,
    };
    let latest_status = match (last_read_age_ns, samples.last()) {
        (None, None) => "waiting",
        (Some(t), Some(sample)) if t == sample.age_ns => "observed",
        (Some(t), Some(sample)) if t < sample.age_ns && sample.gap_after => "missing",
        (Some(_), None) => "missing",
        _ => return None,
    };
    Some(Series {
        pid: format!("01{:02X}", lane.pid.number()),
        ecu: diagnostic_view::source_text(lane.source),
        unit: unit.as_str(),
        target_period_s: lane.period.duration().as_secs(),
        last_read_age_ns,
        last_read_latency_ns: match lane.latency {
            Some(latency) => Some(nanos(latency)?),
            None => None,
        },
        latest_status,
        samples,
    })
}

struct Row<'a> {
    series: &'a Series,
    age_ns: Option<u64>,
    sample: Option<&'a Sample>,
}

impl Row<'_> {
    fn status(&self) -> &'static str {
        if self.sample.is_some() {
            "observed"
        } else {
            self.series.latest_status
        }
    }
}

// Free-form text is excluded by construction. Keep this boundary defensive
// if additional labels are ever admitted. Negative numbers stay typed.
pub(super) fn quoted(value: &str) -> Option<String> {
    let first = value.chars().next()?;
    if first.is_whitespace()
        || matches!(
            first,
            '=' | '+' | '-' | '@' | '\u{feff}' | '＝' | '＋' | '－' | '＠'
        )
        || value.len() > 96
        || value.chars().any(char::is_control)
    {
        return None;
    }
    Some(format!("\"{}\"", value.replace('"', "\"\"")))
}

impl<'a> Document<'a> {
    pub(super) fn from_snapshot(input: &'a Snapshot) -> Option<Self> {
        let series = input
            .lanes
            .iter()
            .map(|lane| series(input, lane))
            .collect::<Option<Vec<_>>>()?;
        series
            .iter()
            .any(|s| !s.samples.is_empty())
            .then_some(Self {
                schema: "obdium.monitor.v1",
                origin: input.origin(),
                selected_utc: &input.selected_utc,
                scope: if input.visible_only {
                    "chart"
                } else {
                    "retained"
                },
                completed_reads_in_run: input.completed,
                series,
            })
    }

    fn rows(&self) -> Vec<Row<'_>> {
        let mut rows = Vec::new();
        for series in &self.series {
            for sample in &series.samples {
                rows.push(Row {
                    series,
                    age_ns: Some(sample.age_ns),
                    sample: Some(sample),
                });
            }
            if series.latest_status != "observed" {
                rows.push(Row {
                    series,
                    age_ns: series.last_read_age_ns,
                    sample: None,
                });
            }
        }
        // Oldest first, stable ECU/PID order for simultaneous observations.
        // Signals still awaiting a first request follow all timed rows.
        rows.sort_by_key(|row| std::cmp::Reverse(row.age_ns));
        rows
    }

    pub(super) fn csv(&self) -> Option<Vec<u8>> {
        let mut output = String::from("schema,origin,selected_utc,scope,completed_reads_in_run,pid,ecu,unit,target_period_s,age_ns,status,value,gap_after\r\n");
        let prefix = format!(
            "{},{},{},{},{}",
            quoted(self.schema)?,
            quoted(self.origin)?,
            quoted(self.selected_utc)?,
            quoted(self.scope)?,
            self.completed_reads_in_run
        );
        for row in self.rows() {
            let s = row.series;
            // Keep the leading zero when imported by a spreadsheet.
            write!(
                output,
                "{prefix},{},{},{},{},{},{},",
                quoted(&format!("PID {}", s.pid))?,
                quoted(&s.ecu)?,
                quoted(s.unit)?,
                s.target_period_s,
                row.age_ns.map(|n| n.to_string()).unwrap_or_default(),
                quoted(row.status())?
            )
            .ok()?;
            if let Some(sample) = row.sample {
                write!(output, "{},{}", sample.value, sample.gap_after).ok()?;
            } else {
                output.push(',');
            }
            output.push_str("\r\n");
        }
        Some(output.into_bytes())
    }

    pub(super) fn text(&self) -> Option<Vec<u8>> {
        let mut output = format!(
            "{} · {} · {}\nselected_utc={} completed_reads_in_run={}\n\
            age_ns counts backwards from selection. A gap marks a missing reply or a pause.\n",
            self.schema, self.origin, self.scope, self.selected_utc, self.completed_reads_in_run
        );
        for row in self.rows() {
            let s = row.series;
            write!(
                output,
                "age_ns={} | {} | PID {} | target={}s | {}",
                row.age_ns
                    .map(|n| n.to_string())
                    .as_deref()
                    .unwrap_or("unknown"),
                s.ecu,
                s.pid,
                s.target_period_s,
                row.status()
            )
            .ok()?;
            if let Some(sample) = row.sample {
                write!(output, " {} {}", sample.value, s.unit).ok()?;
                if sample.gap_after {
                    output.push_str(" | gap_after");
                }
            } else {
                write!(output, " | unit={}", s.unit).ok()?;
            }
            output.push('\n');
        }
        Some(output.into_bytes())
    }
}
