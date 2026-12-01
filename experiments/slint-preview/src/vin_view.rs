//! Local VIN presentation, with no database or transport access.
use obdium::vin::{Error, VIN};

pub(super) const EDITED: &str = "Input changed; inspect again.";
pub(super) const INVALID_CHARACTERS: &str = "VIN contains invalid characters.";

pub(super) fn inspect(input: &str) -> String {
    let input = input.trim();
    if input.len() != 17 {
        return "VIN must contain 17 characters.".into();
    }

    let vin = match VIN::new_offline(input.to_ascii_uppercase()) {
        Ok(vin) => vin,
        Err(_) => return INVALID_CHARACTERS.into(),
    };

    let check = match vin.checksum() {
        Ok(digit) => format!("Check digit matches ({digit})."),
        Err(Error::InvalidCheckDigit { expected, found }) => {
            format!("Check digit mismatch (expected {expected}, found {found}).")
        }
        Err(_) => return INVALID_CHARACTERS.into(),
    };

    // The shared constructor verifies 17 ASCII bytes. Only display segments
    // after checksum transliteration has also validated the character set.
    let normalized = vin.get_vin();
    let (Some(vds), Some(vis)) = (normalized.get(3..9), normalized.get(9..17)) else {
        return INVALID_CHARACTERS.into();
    };
    format!(
        "WMI: {} | VDS: {vds} | VIS: {vis} | {check}",
        vin.get_wmi()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_checksum_match_and_mismatch_separately() {
        assert_eq!(
            inspect(" 1m8gdm9axkp042788 "),
            "WMI: 1M8 | VDS: GDM9AX | VIS: KP042788 | Check digit matches (X)."
        );
        assert_eq!(
            inspect("1M8GDM9A1KP042788"),
            "WMI: 1M8 | VDS: GDM9A1 | VIS: KP042788 | Check digit mismatch (expected X, found 1)."
        );
    }

    #[test]
    fn preserves_extended_wmi_and_raw_vin_segments() {
        assert_eq!(
            inspect("AB9AAAAA1A1234567"),
            "WMI: AB9234 | VDS: AAAAA1 | VIS: A1234567 | Check digit matches (1)."
        );
    }

    #[test]
    fn rejects_invalid_input_without_displaying_a_wmi() {
        assert_eq!(inspect("AAéAAAAAAAAAAAAA"), INVALID_CHARACTERS);
        assert_eq!(inspect("1M8GDM9AIKP042788"), INVALID_CHARACTERS);
        assert_eq!(inspect("short"), "VIN must contain 17 characters.");
        assert_eq!(
            inspect(&"A".repeat(4096)),
            "VIN must contain 17 characters."
        );
    }
}
