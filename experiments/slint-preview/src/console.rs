//! Select existing read operations. Text from the console never reaches transport.

use super::{
    ConsoleGate, DiagnosticSession, DiagnosticSessionError, DiagnosticSessionNotice,
    DiagnosticSessionPhase, DtcService, LivePid, PreviewWindow, UiLanguage, DTC_SERVICES,
    REPLAY_LIVE_PIDS,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Query {
    Probe,
    Live(LivePid),
    Dtcs(DtcService),
    Readiness,
    Vin,
}

fn parse(code: &str) -> Option<Query> {
    match code {
        "0100" => Some(Query::Probe),
        "0101" => Some(Query::Readiness),
        "0902" => Some(Query::Vin),
        _ if code.len() == 2 => DTC_SERVICES
            .into_iter()
            .find(|service| service.matches_read_code(code))
            .map(Query::Dtcs),
        _ if code.len() == 4 => REPLAY_LIVE_PIDS
            .into_iter()
            .find(|pid| pid.matches_read_code(code) && !pid.requires_verified_ecu_scale())
            .map(Query::Live),
        _ => None,
    }
}

pub(super) fn route(session: &DiagnosticSession, code: &str) -> Result<Query, ConsoleGate> {
    if code.is_empty() {
        return Err(ConsoleGate::Idle);
    }
    let query = parse(code).ok_or(ConsoleGate::Invalid)?;
    if session.phase() == DiagnosticSessionPhase::Disconnected {
        return Err(ConsoleGate::Disconnected);
    }
    if !session.can_probe() {
        return Err(ConsoleGate::Busy);
    }
    let available = match query {
        Query::Probe => true,
        Query::Live(pid) => session.can_read_live(pid),
        Query::Dtcs(_) => session.can_read_dtcs(),
        Query::Readiness => session.can_read_readiness(),
        Query::Vin => session.can_read_vin(),
    };
    if available {
        Ok(query)
    } else if session
        .capabilities()
        .is_some_and(|snapshot| snapshot.protocol.can_parameters().is_none())
    {
        Err(ConsoleGate::Protocol)
    } else if !session.can_read_dtcs() {
        // All standard reads share the same one-use CAN capability check.
        Err(ConsoleGate::ProbeRequired)
    } else {
        Err(ConsoleGate::Unsupported)
    }
}

/// Re-evaluate the session on the button press. Editing a field never submits a request.
pub(super) fn submit(
    session: &mut DiagnosticSession,
    code: &str,
) -> Result<bool, DiagnosticSessionError> {
    let Ok(query) = route(session, code) else {
        return Ok(false);
    };
    match query {
        Query::Probe => session.probe(),
        Query::Live(pid) => session.read_live(pid),
        Query::Dtcs(service) => session.read_dtcs(service),
        Query::Readiness => session.read_readiness(),
        Query::Vin => session.read_vin(),
    }?;
    Ok(true)
}

/// Derive the label from the completed observation, never from mutable input or a previous probe.
pub(super) fn response_code(session: &DiagnosticSession) -> &'static str {
    if session.phase() != DiagnosticSessionPhase::Connected || session.is_closing() {
        return "";
    }
    match session.notice() {
        DiagnosticSessionNotice::ProbeComplete | DiagnosticSessionNotice::ProtocolUnsupported
            if session.capabilities().is_some() =>
        {
            "0100"
        }
        DiagnosticSessionNotice::ReadComplete => {
            if let Some(read) = session.live_read() {
                read.pid.read_code().unwrap_or_default()
            } else if let Some(read) = session.dtc_read() {
                match read.service {
                    DtcService::Confirmed => "03",
                    DtcService::Pending => "07",
                    DtcService::Permanent => "0A",
                }
            } else if session.readiness_read().is_some() {
                "0101"
            } else if session.vin_read().is_some() {
                "0902"
            } else {
                ""
            }
        }
        _ => "",
    }
}

fn gate(session: &DiagnosticSession, code: &str) -> ConsoleGate {
    route(session, code).err().unwrap_or(ConsoleGate::Ready)
}

pub(super) fn edit(ui: &PreviewWindow, session: &DiagnosticSession, code: slint::SharedString) {
    // Drop the whole paste rather than turning a long input into a valid command.
    ui.set_console_gate(gate(session, &code));
    ui.set_console_code(if code.len() <= 4 {
        code
    } else {
        Default::default()
    });
}

pub(super) fn refresh(ui: &PreviewWindow, session: &DiagnosticSession) {
    let code = ui.get_console_code();
    if !code.is_empty() {
        ui.set_console_gate(gate(session, &code));
    }
    ui.set_console_reply_code(response_code(session).into());
}

pub(super) fn verify_window(ui: &PreviewWindow, language: UiLanguage) -> std::io::Result<()> {
    let (invalid, disconnected, heading) = match language {
        UiLanguage::English => (
            "Use one listed code without spaces. No command was sent.",
            "Connect an adapter before reading.",
            "Last session response · 010D",
        ),
        UiLanguage::PortuguesePortugal => (
            "Use um dos códigos indicados, sem espaços. Nenhum comando foi enviado.",
            "Ligue um adaptador antes da leitura.",
            "Última resposta da sessão · 010D",
        ),
    };
    ui.invoke_prepare_visual_evidence(7, 0, true, true, false);
    ui.set_console_reply_code("010D".into());
    for (input, message, value) in [
        ("04", invalid, "04"),
        ("0100 04", invalid, ""),
        ("0a", disconnected, "0a"),
    ] {
        ui.invoke_edit_console(input.into());
        if ui.get_console_message() != message
            || ui.get_console_available()
            || ui.get_console_reply_heading() != heading
            || ui.get_console_code() != value
        {
            return Err(std::io::Error::other(
                "Read-only console input, localisation or observation mismatch",
            ));
        }
    }
    ui.set_console_reply_code(Default::default());
    ui.invoke_prepare_visual_evidence(1, 0, true, true, false);
    if !ui.get_console_code().is_empty() || ui.get_console_available() {
        return Err(std::io::Error::other("Console input survived page change"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_canonical_codes_raw_input_and_unverified_scales() {
        for input in [
            "", " ", "010c ", " 03", "01 0C", "010C\r", "010C\n04", "0Ａ", "０３", "03\0", "03;0A",
            "010B", "0110", "0800", "04", "ATZ", "22F40D", "0904", "0902>", "0x03",
        ] {
            assert_eq!(parse(input), None, "{input:?}");
        }
        assert_eq!(parse(&"A".repeat(8192)), None);
        assert_eq!(parse("010c"), Some(Query::Live(LivePid::EngineSpeed)));
        assert_eq!(parse("0a"), Some(Query::Dtcs(DtcService::Permanent)));
    }
}
