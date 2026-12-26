//! The UI receives only entry-local group numbers and ECU response states.
use crate::{
    diagnostic_view, replay_error_status, PreviewWindow, RecordedVinKind, RecordedVinRow, UiStatus,
};
use obdium::{
    replay::{RecordedCanOutcome, RecordedVinRead, RecordedVinReply, RecordedVinStatus},
    ReplayError,
};
use slint::{ModelRc, VecModel};

pub(crate) fn clear(ui: &PreviewWindow) {
    ui.set_recorded_vin_rows(ModelRc::default());
    ui.set_recorded_vin_entry(Default::default());
    ui.set_recorded_vin_status(UiStatus::None);
}

fn row(reply: RecordedVinReply) -> RecordedVinRow {
    let source = diagnostic_view::source_text(diagnostic_view::can_source(reply.ecu));
    let (kind, detail) = match reply.status {
        RecordedVinStatus::Group(group) => (RecordedVinKind::Group, group.to_string().into()),
        RecordedVinStatus::Negative(code) => {
            (RecordedVinKind::Negative, format!("{code:02X}").into())
        }
        RecordedVinStatus::Pending => (RecordedVinKind::Pending, Default::default()),
    };
    RecordedVinRow {
        source: source.into(),
        kind,
        detail,
    }
}

fn comparison(replies: &[RecordedVinReply]) -> UiStatus {
    let mut groups = replies.iter().filter_map(|reply| match reply.status {
        RecordedVinStatus::Group(group) => Some(group),
        _ => None,
    });
    let Some(first) = groups.next() else {
        return UiStatus::RecordedVinNoValue;
    };
    let Some(second) = groups.next() else {
        return UiStatus::RecordedVinSingle;
    };
    if first != second || groups.any(|group| group != first) {
        UiStatus::RecordedVinDifferent
    } else {
        UiStatus::RecordedVinMatched
    }
}

fn render_read(ui: &PreviewWindow, read: RecordedVinRead) -> UiStatus {
    if read.entry == 0 {
        return UiStatus::RecordingReplayResponseInvalid;
    }
    ui.set_recorded_vin_entry(read.entry.to_string().into());
    let replies = match read.outcome {
        RecordedCanOutcome::Replies(rows) if rows.is_empty() => {
            return UiStatus::RecordingReplayResponseInvalid
        }
        RecordedCanOutcome::Replies(rows) => rows,
        RecordedCanOutcome::Negative { ecu, code } => vec![RecordedVinReply {
            ecu,
            status: RecordedVinStatus::from_nrc(code),
        }],
        // VIN evidence encodes each NRC as a private comparison row.
        RecordedCanOutcome::Mixed { .. } => return UiStatus::RecordingReplayResponseInvalid,
        RecordedCanOutcome::Empty => return UiStatus::RecordedVinEmpty,
        RecordedCanOutcome::NoData => return UiStatus::RecordedVinNoData,
    };
    let status = comparison(&replies);
    let rows = replies.into_iter().map(row).collect::<Vec<_>>();
    ui.set_recorded_vin_rows(ModelRc::new(VecModel::from(rows)));
    status
}

pub(crate) fn render(ui: &PreviewWindow, result: Result<RecordedVinRead, ReplayError>) {
    clear(ui);
    let status = match result {
        Err(ReplayError::CommandTypeMismatch) => UiStatus::RecordedVinType,
        Err(error) => replay_error_status(error),
        Ok(read) => render_read(ui, read),
    };
    ui.set_recorded_vin_status(status);
}

pub(crate) fn verify_window(ui: &PreviewWindow) -> std::io::Result<()> {
    use crate::{apply_ui_language, UiLanguage};
    use obdium::isotp::CanId;
    use slint::Model;
    use std::io::Error;

    let live = (
        ui.get_vin_result_present(),
        ui.get_vin_replies().row_count(),
        ui.get_vin_age_value(),
    );
    let reply = |id, status| RecordedVinReply {
        ecu: CanId::Standard(id),
        status,
    };
    let sample = || RecordedVinRead {
        entry: 7,
        outcome: RecordedCanOutcome::Replies(vec![
            reply(0x7E8, RecordedVinStatus::Group(1)),
            reply(0x7E9, RecordedVinStatus::Group(2)),
            reply(0x7EA, RecordedVinStatus::Pending),
            reply(0x7EB, RecordedVinStatus::Negative(0x22)),
        ]),
    };
    render(ui, Ok(sample()));
    for (language, message, group, pending, negative) in [
        (
            UiLanguage::PortuguesePortugal,
            "Registo 7 · Os VIN são diferentes",
            "CAN 7E8 · Grupo de VIN 1",
            "CAN 7EA · Resposta pendente (NRC 0x78)",
            "CAN 7EB · Resposta negativa NRC 0x22",
        ),
        (
            UiLanguage::English,
            "Entry 7 · VIN values differ",
            "CAN 7E8 · VIN group 1",
            "CAN 7EA · Response pending (NRC 0x78)",
            "CAN 7EB · Negative response NRC 0x22",
        ),
    ] {
        apply_ui_language(ui, language).map_err(Error::other)?;
        let rows = ui.get_recorded_vin_rows();
        let text = |index| {
            rows.row_data(index)
                .map(|row| ui.invoke_recorded_vin_row_text(row))
        };
        if ui.get_recorded_vin_message() != message
            || rows.row_count() != 4
            || text(0).as_deref() != Some(group)
            || text(2).as_deref() != Some(pending)
            || text(3).as_deref() != Some(negative)
        {
            return Err(Error::other("Recorded VIN translation or source mismatch"));
        }
    }
    for (result, status) in [
        (
            Ok(RecordedVinRead {
                entry: 8,
                outcome: RecordedCanOutcome::Empty,
            }),
            UiStatus::RecordedVinEmpty,
        ),
        (
            Ok(RecordedVinRead {
                entry: 9,
                outcome: RecordedCanOutcome::NoData,
            }),
            UiStatus::RecordedVinNoData,
        ),
        (
            Err(ReplayError::CommandTypeMismatch),
            UiStatus::RecordedVinType,
        ),
        (
            Err(ReplayError::InvalidResponse),
            UiStatus::RecordingReplayResponseInvalid,
        ),
        (
            Err(ReplayError::EndOfRequestStream),
            UiStatus::RecordingReplayStreamEnded,
        ),
    ] {
        render(ui, result);
        if ui.get_recorded_vin_status() != status
            || ui.get_recorded_vin_rows().row_count() != 0
            || ui.get_recorded_vin_message().is_empty()
        {
            return Err(Error::other("Recorded VIN status retained stale replies"));
        }
    }
    render(ui, Ok(sample()));
    if live
        != (
            ui.get_vin_result_present(),
            ui.get_vin_replies().row_count(),
            ui.get_vin_age_value(),
        )
    {
        return Err(Error::other("Recorded VIN affected a live observation"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use obdium::isotp::CanId;
    use RecordedVinStatus::*;

    #[test]
    fn only_observed_values_participate_in_the_comparison() {
        let group = |statuses: &[RecordedVinStatus]| {
            comparison(
                &statuses
                    .iter()
                    .copied()
                    .zip(0x7E8..=0x7EF)
                    .map(|(status, id)| RecordedVinReply {
                        ecu: CanId::Standard(id),
                        status,
                    })
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            group(&[Negative(0x22), Pending]),
            UiStatus::RecordedVinNoValue
        );
        assert_eq!(
            group(&[Negative(0x22), Group(1), Pending]),
            UiStatus::RecordedVinSingle
        );
        assert_eq!(
            group(&[Group(1), Pending, Group(1)]),
            UiStatus::RecordedVinMatched
        );
        assert_eq!(
            group(&[Group(1), Group(1), Negative(0x11), Group(2)]),
            UiStatus::RecordedVinDifferent
        );
    }
}
