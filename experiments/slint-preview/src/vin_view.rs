//! Manual VIN inspection, independent of optional catalogue operations.
pub(super) mod catalogue;
use super::{OfflineVinResult, OfflineVinStatus, PreviewWindow, UiLanguage};
use obdium::vin::{Error, VIN};
use slint::ComponentHandle;
use std::io;

const VIN_LENGTH: usize = 17;
// Allow surrounding whitespace from a paste without normalising unbounded text.
const MAX_INPUT_BYTES: usize = 64;

fn status_only(status: OfflineVinStatus) -> OfflineVinResult {
    OfflineVinResult {
        status,
        ..Default::default()
    }
}

fn parse(input: &str) -> Result<VIN, OfflineVinStatus> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(OfflineVinStatus::InvalidLength);
    }
    let input = input.trim_ascii();
    if input.len() != VIN_LENGTH {
        return Err(OfflineVinStatus::InvalidLength);
    }
    VIN::new_offline(input.to_ascii_uppercase()).map_err(|_| OfflineVinStatus::InvalidCharacters)
}

fn inspect(input: &str) -> OfflineVinResult {
    let vin = match parse(input) {
        Ok(vin) => vin,
        Err(status) => return status_only(status),
    };

    let (status, expected, found) = match vin.checksum() {
        Ok(digit) => (OfflineVinStatus::Match, digit, digit),
        Err(Error::InvalidCheckDigit { expected, found }) => {
            (OfflineVinStatus::Mismatch, expected, found)
        }
        Err(_) => return status_only(OfflineVinStatus::InvalidCharacters),
    };

    let normalized = vin.get_vin();
    let (Some(vds), Some(vis)) = (normalized.get(3..9), normalized.get(9..17)) else {
        return status_only(OfflineVinStatus::InvalidCharacters);
    };
    OfflineVinResult {
        status,
        wmi: vin.get_wmi().into(),
        vds: vds.into(),
        vis: vis.into(),
        expected: expected.to_string().into(),
        found: found.to_string().into(),
    }
}

pub(super) fn configure(
    ui: &PreviewWindow,
    paths: Option<super::RuntimePaths>,
) -> catalogue::Catalogue {
    let catalogue = catalogue::configure(ui, paths);
    let on_edit = catalogue.clone();
    ui.on_inspect_offline_vin(|input| inspect(input.as_str()));
    let weak = ui.as_weak();
    ui.on_edit_offline_vin(move |input| {
        let Some(ui) = weak.upgrade() else { return };
        on_edit.edited(&ui);
        let status = if input.len() > MAX_INPUT_BYTES {
            ui.set_offline_vin_input("".into());
            OfflineVinStatus::InvalidLength
        } else if input.is_empty() || ui.get_offline_vin_result().status == OfflineVinStatus::Idle {
            OfflineVinStatus::Idle
        } else {
            OfflineVinStatus::Edited
        };
        ui.set_offline_vin_result(status_only(status));
    });
    catalogue
}

pub(super) fn verify_window(ui: &PreviewWindow) -> io::Result<()> {
    ui.set_offline_vin_input("1m8gdm9axkp042788".into());
    ui.invoke_check_entered_vin();
    for (language, message) in [
        (
            UiLanguage::PortuguesePortugal,
            "O dígito de controlo coincide (X).",
        ),
        (UiLanguage::English, "Check digit matches (X)."),
    ] {
        ui.invoke_select_language(language.index());
        if ui.get_offline_vin_segments() != "WMI 1M8 · VDS GDM9AX · VIS KP042788"
            || ui.get_offline_vin_message() != message
        {
            return Err(io::Error::other(
                "Offline VIN translation or segment mismatch",
            ));
        }
    }
    ui.set_offline_vin_input("1M8GDM9A1KP042788".into());
    ui.invoke_edit_offline_vin(ui.get_offline_vin_input());
    if !ui.get_offline_vin_segments().is_empty()
        || ui.get_offline_vin_result().status != OfflineVinStatus::Edited
    {
        return Err(io::Error::other("Edited VIN retained previous result"));
    }
    ui.invoke_check_entered_vin();
    ui.invoke_select_language(UiLanguage::PortuguesePortugal.index());
    if ui.get_offline_vin_message() != "Dígito de controlo diferente. Esperado X, introduzido 1." {
        return Err(io::Error::other("Offline VIN mismatch message failed"));
    }
    ui.set_offline_vin_input("AAéAAAAAAAAAAAAA".into());
    ui.invoke_check_entered_vin();
    if !ui.get_offline_vin_segments().is_empty()
        || ui.get_offline_vin_result().status != OfflineVinStatus::InvalidCharacters
    {
        return Err(io::Error::other("Offline VIN invalid input retained data"));
    }
    ui.invoke_clear_entered_vin();
    ui.invoke_select_language(UiLanguage::English.index());
    if !ui.get_offline_vin_input().is_empty()
        || !ui.get_offline_vin_message().is_empty()
        || !ui.get_offline_vin_segments().is_empty()
        || ui.get_vin_result_present()
    {
        return Err(io::Error::other("Offline VIN reset failed"));
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_checksum_match_and_mismatch_separately() {
        let observed = inspect(" 1m8gdm9axkp042788 ");
        assert_eq!(observed.status, OfflineVinStatus::Match);
        assert_eq!(observed.wmi, "1M8");
        assert_eq!(observed.vds, "GDM9AX");
        assert_eq!(observed.vis, "KP042788");
        assert_eq!(observed.expected, "X");
        assert_eq!(observed.found, "X");
        let mismatch = inspect("1M8GDM9A1KP042788");
        assert_eq!(mismatch.status, OfflineVinStatus::Mismatch);
        assert_eq!(mismatch.expected, "X");
        assert_eq!(mismatch.found, "1");
        assert_eq!(mismatch.wmi, "1M8");
        assert_eq!(mismatch.vds, "GDM9A1");
        assert_eq!(mismatch.vis, "KP042788");
    }

    #[test]
    fn preserves_extended_wmi_and_raw_vin_segments() {
        let observed = inspect("AB9AAAAA1A1234567");
        assert_eq!(observed.status, OfflineVinStatus::Match);
        assert_eq!(observed.wmi, "AB9234");
        assert_eq!(observed.vds, "AAAAA1");
        assert_eq!(observed.vis, "A1234567");
        assert_eq!(observed.found, "1");
    }

    #[test]
    fn rejects_invalid_input_without_displaying_a_wmi() {
        for invalid in [
            "AAéAAAAAAAAAAAAA",
            "1M8GDM9AIKP042788",
            "1M8GDM9AOKP042788",
            "1M8GDM9AQKP042788",
        ] {
            assert_eq!(
                inspect(invalid),
                status_only(OfflineVinStatus::InvalidCharacters)
            );
        }
        for invalid in [
            "short",
            &"A".repeat(4096),
            &format!("{}1M8GDM9AXKP042788", " ".repeat(128)),
        ] {
            assert_eq!(
                inspect(invalid),
                status_only(OfflineVinStatus::InvalidLength)
            );
        }
    }
}
