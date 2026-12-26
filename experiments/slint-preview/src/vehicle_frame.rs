//! Read-only Mode 02 presentation. The core owns the request sequence and all decoding.
use super::{
    diagnostic_view::{payload_text, source_text},
    localized_live_pid_name, recording, DiagnosticSession, LivePid, NativeFrameKind,
    NativeFrameRow, PreviewWindow, RecordedFrame, UiStatus, REPLAY_LIVE_PIDS,
};
use obdium::{
    diagnostics::recorded_measurement_pid,
    freeze_frame::{FrameRead, Observation, FRAME_NUMBER},
    pid_support::EcuSource,
};
use slint::{ModelRc, VecModel};

fn parameters() -> impl Iterator<Item = LivePid> {
    REPLAY_LIVE_PIDS
        .into_iter()
        .filter(|pid| recorded_measurement_pid(pid.number()) == Some(*pid))
}

pub(super) fn refresh_choices(ui: &PreviewWindow) {
    let labels = std::iter::once(ui.get_frame_code_only_label())
        .chain(parameters().map(|pid| {
            let name = localized_live_pid_name(ui, pid);
            format!("{name} · PID 0x{:02X}", pid.number()).into()
        }))
        .collect::<Vec<_>>();
    ui.set_native_frame_names(ModelRc::new(VecModel::from(labels)));
}

pub(super) fn request(ui: &PreviewWindow, session: &mut DiagnosticSession) -> Result<(), UiStatus> {
    if !ui.get_native_frame_panel_active() {
        return Err(UiStatus::NativeInvalidState);
    }
    let pid = match ui.get_native_frame_index() {
        0 => None,
        index => {
            let selected = usize::try_from(index)
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| parameters().nth(i))
                .ok_or(UiStatus::NativeFrameInvalidSelection)?;
            Some(selected)
        }
    };
    session.read_frame(pid).map_err(super::session_error_status)
}

pub(super) fn status(read: &FrameRead) -> UiStatus {
    let complete = read.sources().values().all(|row| {
        matches!(row.availability, Observation::Value(_))
            && matches!(row.identity, Observation::Value(_))
            && (read.requested().is_none() || matches!(row.measurement, Observation::Value(_)))
    });
    if complete {
        UiStatus::NativeFrameObserved
    } else {
        UiStatus::NativeFrameIncomplete
    }
}

fn row<T>(
    source: EcuSource,
    number: u8,
    observation: &Observation<T>,
    positive: impl FnOnce(&T, RecordedFrame) -> (NativeFrameKind, RecordedFrame),
) -> NativeFrameRow {
    let mut sample = RecordedFrame {
        source: source_text(source).into(),
        requested_pid: format!("{number:02X}").into(),
        frame: format!("{FRAME_NUMBER:02X}").into(),
        ..Default::default()
    };
    let kind = match observation {
        Observation::NotRequested => NativeFrameKind::NotRequested,
        Observation::Unsupported => NativeFrameKind::Unsupported,
        Observation::Missing => NativeFrameKind::Missing,
        Observation::NoData => NativeFrameKind::NoData,
        Observation::Negative(bytes) => {
            sample = recording::negative_frame(*bytes, sample);
            NativeFrameKind::Negative
        }
        Observation::Value(value) => {
            let (kind, sample) = positive(value, sample);
            return NativeFrameRow { kind, sample };
        }
    };
    NativeFrameRow { kind, sample }
}

pub(super) fn show(ui: &PreviewWindow, read: Option<&FrameRead>) {
    let mut rows = Vec::new();
    if let Some(read) = read {
        for (&source, ecu) in read.sources() {
            rows.push(row(source, 0x00, &ecu.availability, |map, mut sample| {
                sample.payload = payload_text(map.payload()).into();
                (NativeFrameKind::Support, sample)
            }));
            rows.push(row(source, 0x02, &ecu.identity, |identity, mut sample| {
                sample.payload = payload_text(&identity.payload).into();
                sample.code = identity.code.as_deref().unwrap_or_default().into();
                (NativeFrameKind::Identity, sample)
            }));
            if let Some(pid) = read.requested() {
                rows.push(row(
                    source,
                    pid.number(),
                    &ecu.measurement,
                    |value, mut sample| {
                        sample.payload = payload_text(&value.payload).into();
                        (
                            NativeFrameKind::Measurement,
                            recording::recorded_measurement(&value.value, pid, &sample),
                        )
                    },
                ));
            }
        }
    }
    ui.set_native_frame_rows(ModelRc::new(VecModel::from(rows)));
}
