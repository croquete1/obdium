//! Recorded DTC evidence is independent of demo and connected-session results.
use crate::{diagnostic_view, replay_error_status, slint_dtc_rows, PreviewWindow, UiStatus};
use obdium::{
    adapter_connection::DtcRead,
    dtc_transaction::DtcService,
    replay::{RecordedDtcOutcome, RecordedDtcRead},
    ReplayError,
};
use slint::{ModelRc, VecModel};

pub(crate) fn clear(ui: &PreviewWindow) {
    ui.set_recorded_dtc_rows(ModelRc::default());
    ui.set_recorded_dtc_entry(Default::default());
    ui.set_recorded_dtc_negative(Default::default());
    ui.set_recorded_dtc_nrcs(ModelRc::default());
    ui.set_recorded_dtc_service(-1);
    ui.set_recorded_dtc_status(UiStatus::None);
}

fn show_replies(
    ui: &PreviewWindow,
    service: DtcService,
    replies: Vec<obdium::dtc_transaction::EcuDtcReply>,
) {
    // The file has no authoritative inventory of expected responders.
    let read = DtcRead {
        service,
        replies,
        missing_sources: Vec::new(),
    };
    ui.set_recorded_dtc_rows(ModelRc::new(VecModel::from(slint_dtc_rows(&read))));
}

pub(crate) fn render(
    ui: &PreviewWindow,
    service: DtcService,
    result: Result<RecordedDtcRead, ReplayError>,
) {
    clear(ui);
    ui.set_recorded_dtc_service(diagnostic_view::dtc_service_index(service));
    let status = match result {
        Err(ReplayError::CommandTypeMismatch) => UiStatus::RecordedDtcType,
        Err(ReplayError::RequestNotRecorded) => UiStatus::RecordedDtcMissing,
        Err(ReplayError::EndOfRequestStream) => UiStatus::RecordedDtcEnd,
        Err(error) => replay_error_status(error),
        Ok(read) if read.entry == 0 || read.service != service => {
            UiStatus::RecordingReplayResponseInvalid
        }
        Ok(read) => {
            ui.set_recorded_dtc_entry(read.entry.to_string().into());
            match read.outcome {
                RecordedDtcOutcome::Empty => UiStatus::RecordedDtcEmpty,
                RecordedDtcOutcome::NoData => UiStatus::RecordedDtcNoData,
                RecordedDtcOutcome::Negative { ecu, code } => {
                    let source = diagnostic_view::source_text(diagnostic_view::can_source(ecu));
                    ui.set_recorded_dtc_negative(format!("{source} · NRC 0x{code:02X}").into());
                    if code == crate::RESPONSE_PENDING_NRC {
                        UiStatus::RecordedResponsePending
                    } else {
                        UiStatus::RecordedDtcNegative
                    }
                }
                RecordedDtcOutcome::Replies(replies) if replies.is_empty() => {
                    UiStatus::RecordingReplayResponseInvalid
                }
                RecordedDtcOutcome::Mixed { replies, negatives } => {
                    let Some(rows) = crate::recorded_nrc::rows(negatives, replies.len()) else {
                        return ui
                            .set_recorded_dtc_status(UiStatus::RecordingReplayResponseInvalid);
                    };
                    ui.set_recorded_dtc_nrcs(rows);
                    if !replies.is_empty() {
                        show_replies(ui, service, replies);
                    }
                    UiStatus::RecordedMixed
                }
                RecordedDtcOutcome::Replies(replies) => {
                    show_replies(ui, service, replies);
                    UiStatus::RecordingReplayResponse
                }
            }
        }
    };
    ui.set_recorded_dtc_status(status);
}

pub(crate) fn verify_window(ui: &PreviewWindow) -> std::io::Result<()> {
    use crate::{apply_ui_language, UiLanguage};
    use obdium::{dtc_transaction::decode_elm_dtc_transaction, isotp::CanId};
    use slint::Model;
    use std::io::Error;

    let service = DtcService::Pending;
    let replies = decode_elm_dtc_transaction("7E8 04 47 01 03 00\r7E9 02 47 00", service)
        .map_err(Error::other)?;
    render(
        ui,
        service,
        Ok(RecordedDtcRead {
            entry: 5,
            service,
            outcome: RecordedDtcOutcome::Replies(replies),
        }),
    );
    for (lang, heading, zero) in [
        (
            UiLanguage::PortuguesePortugal,
            "Registo 5 · Códigos de avaria pendentes — respostas observadas",
            "CAN 7E9: Zero códigos comunicados",
        ),
        (
            UiLanguage::English,
            "Entry 5 · Pending DTCs — observed responses",
            "CAN 7E9: Zero codes reported",
        ),
    ] {
        apply_ui_language(ui, lang).map_err(Error::other)?;
        if ui.get_recorded_dtc_message() != heading
            || ui.get_recorded_dtc_first() != "CAN 7E8: P0300"
            || ui.get_recorded_dtc_second() != zero
        {
            return Err(Error::other("Recorded DTC service or ECU mismatch"));
        }
    }
    render(
        ui,
        service,
        Ok(RecordedDtcRead {
            entry: 6,
            service,
            outcome: RecordedDtcOutcome::Negative {
                ecu: CanId::Standard(0x7EA),
                code: 0x22,
            },
        }),
    );
    if ui.get_recorded_dtc_rows().row_count() != 0
        || !ui
            .get_recorded_dtc_message()
            .ends_with("CAN 7EA · NRC 0x22")
    {
        return Err(Error::other("Stale codes after negative recorded response"));
    }
    Ok(())
}
