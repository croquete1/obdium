//! SHA-256 helpers shared by the resource checks.
use sha2::{Digest, Sha256};
use std::io;

/// Hash everything written to it, so a file can be hashed with `io::copy`.
pub(crate) struct Sha256Writer(Sha256);

impl Sha256Writer {
    pub(crate) fn new() -> Self {
        Self(Sha256::new())
    }

    pub(crate) fn finalize(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}

impl io::Write for Sha256Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Lowercase hexadecimal text, two digits per byte.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    // FIPS 180-4 example for "abc".
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn chunked_writes_match_the_one_shot_hash_and_keep_leading_zeroes() {
        let mut writer = Sha256Writer::new();
        assert_eq!(io::copy(&mut &b"a"[..], &mut writer).unwrap(), 1);
        assert_eq!(io::copy(&mut &b"bc"[..], &mut writer).unwrap(), 2);
        assert_eq!(hex(&writer.finalize()), ABC);
        assert_eq!(sha256_hex(b"abc"), ABC);
        assert_eq!(hex(&[0x00, 0x0a, 0xff]), "000aff");
    }
}
