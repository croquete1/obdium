//! Historical PID 01 observations never change live session freshness or inventory.
use crate::{diagnostic_view, replay_error_status, slint_readiness_rows, PreviewWindow, UiStatus};
use obdium::{
    readiness::{ReadinessRead, ReadinessReadStatus},
    replay::{RecordedCanOutcome, RecordedReadinessRead},
    ReplayError,
};
use slint::{ModelRc, VecModel};

pub(crate) fn clear(ui: &PreviewWindow) {
    ui.set_recorded_readiness_rows(ModelRc::default());
    ui.set_recorded_readiness_entry(Default::default());
    ui.set_recorded_readiness_negative(Default::default());
    ui.set_recorded_readiness_nrcs(ModelRc::default());
    ui.set_recorded_readiness_status(UiStatus::None);
}

fn show_replies(ui: &PreviewWindow, replies: Vec<obdium::readiness::EcuReadiness>) {
    let display = diagnostic_view::readiness_display(&ReadinessRead {
        status: ReadinessReadStatus::Observed,
        replies,
        missing_sources: vec![],
        unsupported_sources: vec![],
    });
    ui.set_recorded_readiness_rows(ModelRc::new(VecModel::from(slint_readiness_rows(
        display.rows,
    ))));
}

pub(crate) fn render(ui: &PreviewWindow, result: Result<RecordedReadinessRead, ReplayError>) {
    clear(ui);
    let status = match result {
        Err(ReplayError::CommandTypeMismatch) => UiStatus::RecordedReadinessType,
        Err(error) => replay_error_status(error),
        Ok(read) if read.entry == 0 => UiStatus::RecordingReplayResponseInvalid,
        Ok(read) => {
            ui.set_recorded_readiness_entry(read.entry.to_string().into());
            match read.outcome {
                RecordedCanOutcome::Empty => UiStatus::RecordedReadinessEmpty,
                RecordedCanOutcome::NoData => UiStatus::RecordedReadinessNoData,
                RecordedCanOutcome::Negative { ecu, code } => {
                    let source = diagnostic_view::source_text(diagnostic_view::can_source(ecu));
                    ui.set_recorded_readiness_negative(
                        format!("{source} · NRC 0x{code:02X}").into(),
                    );
                    if code == crate::RESPONSE_PENDING_NRC {
                        UiStatus::RecordedResponsePending
                    } else {
                        UiStatus::RecordedReadinessNegative
                    }
                }
                RecordedCanOutcome::Replies(replies) if replies.is_empty() => {
                    UiStatus::RecordingReplayResponseInvalid
                }
                RecordedCanOutcome::Mixed { replies, negatives } => {
                    let Some(rows) = crate::recorded_nrc::rows(negatives, replies.len()) else {
                        return ui.set_recorded_readiness_status(
                            UiStatus::RecordingReplayResponseInvalid,
                        );
                    };
                    ui.set_recorded_readiness_nrcs(rows);
                    if !replies.is_empty() {
                        show_replies(ui, replies);
                    }
                    UiStatus::RecordedMixed
                }
                RecordedCanOutcome::Replies(replies) => {
                    show_replies(ui, replies);
                    UiStatus::RecordingReplayResponse
                }
            }
        }
    };
    ui.set_recorded_readiness_status(status);
}

pub(crate) fn verify_window(ui: &PreviewWindow) -> std::io::Result<()> {
    use crate::{apply_ui_language, UiLanguage};
    use obdium::{isotp::CanId, readiness::decode_can_readiness_transaction};
    use slint::Model;
    use std::io::Error;

    let live = ui.get_native_readiness_row_zero();
    let replies =
        decode_can_readiness_transaction("7E8 06 41 01 82 01 01 00\r7E9 06 41 01 00 11 00 00")
            .map_err(Error::other)?;
    render(
        ui,
        Ok(RecordedReadinessRead {
            entry: 4,
            outcome: RecordedCanOutcome::Replies(replies),
        }),
    );
    for (language, prefix) in [
        (UiLanguage::PortuguesePortugal, "Registo 4 · Modo 01"),
        (UiLanguage::English, "Entry 4 · OBSERVED MODE 01"),
    ] {
        apply_ui_language(ui, language).map_err(Error::other)?;
        if !ui.get_recorded_readiness_message().starts_with(prefix)
            || ui.get_recorded_readiness_rows().row_count() != 24
            || !ui.get_recorded_readiness_first().starts_with("CAN 7E8:")
            || !ui
                .get_recorded_readiness_first()
                .ends_with("41 01 82 01 01 00")
        {
            return Err(Error::other(format!(
                "Recorded readiness mismatch: {} / {}",
                ui.get_recorded_readiness_message(),
                ui.get_recorded_readiness_first()
            )));
        }
    }
    render(
        ui,
        Ok(RecordedReadinessRead {
            entry: 5,
            outcome: RecordedCanOutcome::Negative {
                ecu: CanId::Standard(0x7E9),
                code: 0x22,
            },
        }),
    );
    if ui.get_recorded_readiness_rows().row_count() != 0
        || !ui
            .get_recorded_readiness_message()
            .ends_with("CAN 7E9 · NRC 0x22")
        || live != ui.get_native_readiness_row_zero()
    {
        return Err(Error::other("Recorded readiness evidence was not isolated"));
    }
    Ok(())
}
