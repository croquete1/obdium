//! Diagnostic presentation independent of serial access and Slint widgets.
//! The preview only renders explicitly labelled synthetic fixtures.

use obdium::adapter_connection::DtcRead;
use obdium::dtc_transaction::{decode_elm_dtc_transaction, DtcService};
use obdium::isotp::CanId;
use obdium::pid_support::EcuSource;

fn source_text(source: EcuSource) -> String {
    match source {
        EcuSource::Can11(id) => format!("CAN {id:03X}"),
        EcuSource::Can29(id) => format!("CAN {id:08X}"),
        EcuSource::Legacy(id) => format!("Legacy {id:02X}"),
    }
}

fn service_text(service: DtcService) -> &'static str {
    match service {
        DtcService::Confirmed => "Confirmed",
        DtcService::Pending => "Pending",
        DtcService::Permanent => "Permanent",
    }
}

fn format_dtc_read(read: &DtcRead) -> String {
    let mut lines = vec![format!("{} DTCs — observed responses", service_text(read.service))];
    if read.replies.is_empty() {
        lines.push("No validated ECU replies".into());
    }
    for reply in &read.replies {
        let source = match reply.ecu {
            CanId::Standard(id) => EcuSource::Can11(id),
            CanId::Extended(id) => EcuSource::Can29(id),
        };
        let detail = if reply.codes.is_empty() {
            "Zero codes reported".to_owned()
        } else {
            let codes: Vec<_> = reply
                .codes
                .iter()
                .take(4)
                .map(|code| code.code.as_str())
                .collect();
            let omitted = reply.codes.len() - codes.len();
            if omitted == 0 {
                codes.join(", ")
            } else {
                format!("{} (+{omitted} more)", codes.join(", "))
            }
        };
        lines.push(format!("{}: {detail}", source_text(source)));
    }
    for &source in &read.missing_sources {
        lines.push(format!("{}: no reply", source_text(source)));
    }
    lines.join("\n")
}

pub(crate) fn synthetic_dtc_preview() -> String {
    let service = DtcService::Confirmed;
    let Ok(replies) = decode_elm_dtc_transaction("7E8 04 43 01 14 3C", service) else {
        return "Synthetic DTC fixture rejected".into();
    };
    let read = DtcRead {
        service,
        replies,
        missing_sources: vec![EcuSource::Can11(0x7E9)],
    };
    format!("SYNTHETIC EXAMPLE — not vehicle data\n{}", format_dtc_read(&read))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_preview_keeps_code_and_missing_ecu_separate() {
        let text = synthetic_dtc_preview();
        assert!(text.starts_with("SYNTHETIC EXAMPLE"));
        assert!(text.contains("CAN 7E8: P143C"));
        assert!(text.contains("CAN 7E9: no reply"));
    }

    #[test]
    fn zero_codes_does_not_imply_silent_ecu_is_clear() {
        let service = DtcService::Pending;
        let read = DtcRead {
            service,
            replies: decode_elm_dtc_transaction("7E8 02 47 00", service).unwrap(),
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };
        let text = format_dtc_read(&read);
        assert!(text.contains("Pending DTCs"));
        assert!(text.contains("CAN 7E8: Zero codes reported"));
        assert!(text.contains("CAN 7E9: no reply"));
    }

    #[test]
    fn missing_all_replies_never_displays_zero_codes() {
        let read = DtcRead {
            service: DtcService::Permanent,
            replies: Vec::new(),
            missing_sources: vec![EcuSource::Can29(0x18DAF110)],
        };
        let text = format_dtc_read(&read);
        assert!(text.contains("Permanent DTCs"));
        assert!(text.contains("No validated ECU replies"));
        assert!(text.contains("CAN 18DAF110: no reply"));
        assert!(!text.contains("Zero codes"));
    }
}
