//! Negative responses from several ECUs in a single historical entry.
use crate::{diagnostic_view, PreviewWindow, RecordedNrcRow, RESPONSE_PENDING_NRC};
use obdium::replay::RecordedNrc;
use slint::{ModelRc, VecModel};

pub(crate) fn rows(
    negatives: Vec<RecordedNrc>,
    reply_count: usize,
) -> Option<ModelRc<RecordedNrcRow>> {
    if negatives.is_empty() || (reply_count == 0 && negatives.len() < 2) {
        return None;
    }
    let rows: Vec<_> = negatives
        .into_iter()
        .map(|RecordedNrc { ecu, code }| {
            let source = diagnostic_view::source_text(diagnostic_view::can_source(ecu));
            RecordedNrcRow {
                identity: format!("{source} · NRC 0x{code:02X}").into(),
                pending: code == RESPONSE_PENDING_NRC,
            }
        })
        .collect();
    Some(ModelRc::new(VecModel::from(rows)))
}

pub(crate) fn verify_window(ui: &PreviewWindow) -> std::io::Result<()> {
    use crate::{apply_ui_language, recorded_dtc, recorded_readiness, UiLanguage};
    use obdium::{
        dtc_transaction::{decode_elm_dtc_transaction, DtcService},
        isotp::CanId::Standard,
        readiness::decode_can_readiness_transaction,
        replay::{RecordedCanOutcome::Mixed, RecordedDtcRead, RecordedReadinessRead},
        ReplayError,
    };
    use slint::Model;
    use std::io::Error;

    let service = DtcService::Confirmed;
    let pending = RecordedNrc {
        ecu: Standard(0x7EA),
        code: 0x78,
    };
    let refusal = RecordedNrc {
        ecu: Standard(0x7EB),
        code: 0x22,
    };
    let live = ui.get_native_readiness_row_zero();
    let replies = decode_elm_dtc_transaction("7E8 02 43 00", service).map_err(Error::other)?;
    recorded_dtc::render(
        ui,
        service,
        Ok(RecordedDtcRead {
            entry: 7,
            service,
            outcome: Mixed {
                replies,
                negatives: vec![pending, refusal],
            },
        }),
    );
    let replies =
        decode_can_readiness_transaction("7E9 06 41 01 82 01 01 00").map_err(Error::other)?;
    recorded_readiness::render(
        ui,
        Ok(RecordedReadinessRead {
            entry: 8,
            outcome: Mixed {
                replies,
                negatives: vec![refusal, pending],
            },
        }),
    );
    for (language, heading, zero, waiting, negative) in [
        (
            UiLanguage::PortuguesePortugal,
            "Respostas por ECU",
            "Zero códigos comunicados",
            "Resposta pendente. Não há resposta final desta ECU.",
            "Resposta negativa",
        ),
        (
            UiLanguage::English,
            "Responses by ECU",
            "Zero codes reported",
            "Response pending. No final reply for this ECU.",
            "Negative response",
        ),
    ] {
        apply_ui_language(ui, language).map_err(Error::other)?;
        if !ui.get_recorded_dtc_message().ends_with(heading)
            || !ui.get_recorded_readiness_message().ends_with(heading)
            || ui.get_recorded_dtc_first() != format!("CAN 7E8: {zero}")
            || !ui.get_recorded_readiness_first().starts_with("CAN 7E9:")
            || ui.get_recorded_dtc_nrcs().row_count() != 2
            || ui.get_recorded_readiness_nrcs().row_count() != 2
            || ui.get_recorded_dtc_first_nrc() != format!("CAN 7EA · NRC 0x78 · {waiting}")
            || ui.get_recorded_readiness_first_nrc() != format!("CAN 7EB · NRC 0x22 · {negative}")
        {
            return Err(Error::other(format!(
                "Mixed replay mismatch: {} / {} / {} / {}",
                ui.get_recorded_dtc_message(),
                ui.get_recorded_dtc_first(),
                ui.get_recorded_dtc_first_nrc(),
                ui.get_recorded_readiness_first_nrc()
            )));
        }
    }
    recorded_dtc::render(
        ui,
        service,
        Ok(RecordedDtcRead {
            entry: 9,
            service,
            outcome: Mixed {
                replies: Vec::new(),
                negatives: vec![refusal, pending],
            },
        }),
    );
    if ui.get_recorded_dtc_rows().row_count() != 0 || ui.get_recorded_dtc_nrcs().row_count() != 2 {
        return Err(Error::other(
            "Negative replies must not imply a zero DTC count",
        ));
    }
    recorded_dtc::render(ui, service, Err(ReplayError::InvalidResponse));
    recorded_readiness::clear(ui);
    if ui.get_recorded_dtc_nrcs().row_count() != 0
        || ui.get_recorded_readiness_nrcs().row_count() != 0
        || ui.get_recorded_readiness_rows().row_count() != 0
        || ui.get_native_readiness_row_zero() != live
    {
        return Err(Error::other("Stale mixed replay evidence"));
    }
    Ok(())
}
