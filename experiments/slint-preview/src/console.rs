//! Select existing read operations. Text from the console never reaches transport.

use super::{
    ConsoleGate, DiagnosticSession, DiagnosticSessionError, DiagnosticSessionNotice,
    DiagnosticSessionPhase, DtcService, LivePid, PreviewWindow, UiLanguage, DTC_SERVICES,
    REPLAY_LIVE_PIDS,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Query {
    AdapterIdentity,
    Probe,
    Live(LivePid),
    Dtcs(DtcService),
    Readiness,
    Vin,
}

fn parse(code: &str) -> Option<Query> {
    match code {
        _ if code.eq_ignore_ascii_case("ATI") => Some(Query::AdapterIdentity),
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
        Query::AdapterIdentity | Query::Probe => true,
        Query::Live(pid) => session.can_read_live(pid),
        Query::Dtcs(service) => session.can_read_dtc_service(service),
        Query::Readiness => session.can_read_readiness(),
        Query::Vin => session.can_read_vin(),
    };
    if available {
        Ok(query)
    } else if !session.has_current_probe() {
        Err(ConsoleGate::ProbeRequired)
    } else if matches!(query, Query::Dtcs(DtcService::Permanent))
        && session
            .capabilities()
            .is_some_and(|snapshot| snapshot.protocol.can_parameters().is_none())
    {
        Err(ConsoleGate::Protocol)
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
        Query::AdapterIdentity => session.read_adapter_identity(),
        Query::Probe => session.probe(),
        Query::Live(pid) => session.read_live(pid),
        Query::Dtcs(service) => session.read_dtcs(service),
        Query::Readiness => session.read_readiness(),
        Query::Vin => session.read_vin(),
    }?;
    Ok(true)
}

pub(super) fn vin_code(request: obdium::vin_transaction::VinRequest) -> &'static str {
    // All three variants contain four fixed ASCII digits.
    std::str::from_utf8(request.command()).unwrap_or_default()
}

/// Derive the label from the completed observation, never from mutable input or a previous probe.
pub(super) fn response_code(session: &DiagnosticSession) -> &'static str {
    if session.phase() != DiagnosticSessionPhase::Connected || session.is_closing() {
        return "";
    }
    match session.notice() {
        DiagnosticSessionNotice::AdapterIdentified if session.adapter_identity().is_some() => "ATI",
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
            } else if let Some(read) = session.vin_read() {
                vin_code(read.last_request())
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

pub(super) fn refresh(ui: &PreviewWindow, session: &DiagnosticSession, now: std::time::Instant) {
    let code = ui.get_console_code();
    if !code.is_empty() {
        ui.set_console_gate(gate(session, &code));
    }
    let response = response_code(session);
    ui.set_console_reply_code(response.into());
    if let Some((identity, at)) = session.adapter_identity().filter(|_| response == "ATI") {
        ui.set_console_adapter_name(identity.as_str().into());
        ui.set_console_adapter_age(
            now.saturating_duration_since(at)
                .as_secs()
                .to_string()
                .into(),
        );
    } else {
        ui.set_console_adapter_name(Default::default());
        ui.set_console_adapter_age(Default::default());
    }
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
        ("ati", disconnected, "ati"),
        ("ATZ", invalid, "ATZ"),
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
    ui.set_console_reply_code("ATI".into());
    ui.set_console_adapter_name("ELM327 v1.5".into());
    ui.set_console_adapter_age("1".into());
    let expected = match language {
        UiLanguage::English => "Adapter reported ELM327 v1.5 · Observed 1 second ago",
        UiLanguage::PortuguesePortugal => {
            "O adaptador indicou ELM327 v1.5 · Observado há 1 segundo"
        }
    };
    if ui.get_console_adapter_result() != expected {
        return Err(std::io::Error::other(
            "Adapter identity or observation age mismatch",
        ));
    }
    refresh(ui, &DiagnosticSession::new(), std::time::Instant::now());
    if !ui.get_console_adapter_result().is_empty()
        || !ui.get_console_adapter_name().is_empty()
        || !ui.get_console_adapter_age().is_empty()
    {
        return Err(std::io::Error::other(
            "Disconnected console retained an adapter identity",
        ));
    }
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
