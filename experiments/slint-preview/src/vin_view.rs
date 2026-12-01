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

    match vin.checksum() {
        Ok(digit) => format!("WMI: {} | Check digit matches ({digit}).", vin.get_wmi()),
        Err(Error::InvalidCheckDigit { expected, found }) => format!(
            "WMI: {} | Check digit mismatch (expected {expected}, found {found}).",
            vin.get_wmi()
        ),
        Err(_) => INVALID_CHARACTERS.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_checksum_match_and_mismatch_separately() {
        assert_eq!(
            inspect(" 1m8gdm9axkp042788 "),
            "WMI: 1M8 | Check digit matches (X)."
        );
        assert_eq!(
            inspect("1M8GDM9A1KP042788"),
            "WMI: 1M8 | Check digit mismatch (expected X, found 1)."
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
