//! Offline reference for the two-byte DTCs used by the classic CAN services.
//! A catalogue entry is not a diagnosis or evidence that a code occurred.

use crate::RuntimePaths;
use sha2::{Digest, Sha256};
use sqlite::{Connection, OpenFlags, State};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

/// Existing packaged resource. Change both fingerprints only after reviewing a new revision.
pub const RESOURCE_SHA256: &str =
    "5ca15b3b087ccfc8c6eca2cb87c129c3ec263d7eec907bf1673f6902e382253e";
const RESOURCE_BYTES: u64 = 356_352;
const ROW_COUNT: usize = 4655;
const ROWS_SHA256: &str = "e29fab1cd52961adfbe952e892fa3ab02a5e079a8a81297600f93463c7a0181b";
const DESCRIPTION_LIMIT: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DtcKey(String);

impl DtcKey {
    pub fn parse(text: &str) -> Option<Self> {
        let [system, family, a, b, c] = text.as_bytes() else {
            return None;
        };
        if !matches!(system.to_ascii_uppercase(), b'P' | b'C' | b'B' | b'U')
            || !matches!(family, b'0'..=b'3')
            || ![a, b, c].iter().all(|digit| digit.is_ascii_hexdigit())
            || text.eq_ignore_ascii_case("P0000")
        {
            return None;
        }
        Some(Self(text.to_ascii_uppercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The local file has no vehicle metadata. Keep mixed ranges (including P3) out.
    pub fn requires_context(&self) -> bool {
        !matches!(self.0.as_bytes(), [_, b'0', ..] | [b'P', b'2', ..])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    #[error("local DTC catalogue unavailable")]
    Unavailable,
    #[error("local DTC catalogue does not match the reviewed resource")]
    Unverified,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reference<'a> {
    RequiresContext,
    Missing,
    English(&'a str),
}

pub struct DtcCatalog(BTreeMap<DtcKey, String>);

impl DtcCatalog {
    /// Load on a background worker once and keep only the bounded reference index.
    pub fn load(paths: &RuntimePaths) -> Result<Self, CatalogError> {
        let path = paths.code_descriptions_database();
        verify_resource(&path)?;
        let connection = Connection::open_with_flags(&path, OpenFlags::new().with_read_only())
            .map_err(|_| CatalogError::Unavailable)?;
        connection
            .execute("PRAGMA trusted_schema = OFF; PRAGMA query_only = ON;")
            .map_err(|_| CatalogError::Unavailable)?;
        Self::read_rows(&connection)
    }

    fn read_rows(connection: &Connection) -> Result<Self, CatalogError> {
        // Check the rows actually returned as well as the file, including any SQLite overlay.
        let mut query = connection
            .prepare("SELECT id, \"desc\" FROM codes ORDER BY id COLLATE BINARY LIMIT ?")
            .map_err(|_| CatalogError::Unverified)?;
        query
            .bind((1, (ROW_COUNT + 1) as i64))
            .map_err(|_| CatalogError::Unverified)?;
        let mut index = BTreeMap::new();
        let mut digest = Sha256::new();
        let mut count = 0;
        while let State::Row = query.next().map_err(|_| CatalogError::Unverified)? {
            let code = query
                .read::<String, _>(0)
                .map_err(|_| CatalogError::Unverified)?;
            let description = query
                .read::<String, _>(1)
                .map_err(|_| CatalogError::Unverified)?;
            if description.is_empty()
                || description.len() > DESCRIPTION_LIMIT
                || !description
                    .bytes()
                    .all(|byte| byte == b' ' || byte.is_ascii_graphic())
            {
                return Err(CatalogError::Unverified);
            }
            count += 1;
            digest.update(code.as_bytes());
            digest.update([0]);
            digest.update(description.as_bytes());
            digest.update([0]);
            // The historical data contains a P0000 row. It is not a valid two-byte observation.
            if code == "P0000" {
                continue;
            }
            let key = DtcKey::parse(&code).ok_or(CatalogError::Unverified)?;
            if !key.requires_context() && index.insert(key, description).is_some() {
                return Err(CatalogError::Unverified);
            }
        }
        if count != ROW_COUNT || format!("{:x}", digest.finalize()) != ROWS_SHA256 {
            return Err(CatalogError::Unverified);
        }
        Ok(Self(index))
    }

    pub fn lookup(&self, code: &DtcKey) -> Reference<'_> {
        if code.requires_context() {
            return Reference::RequiresContext;
        }
        self.0.get(code).map_or(Reference::Missing, |description| {
            Reference::English(description)
        })
    }
}

fn verify_resource(path: &Path) -> Result<(), CatalogError> {
    let path_text = path.to_str().ok_or(CatalogError::Unverified)?;
    if path_text.contains('\0') {
        return Err(CatalogError::Unverified);
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| CatalogError::Unavailable)?;
    if !metadata.is_file() || metadata.len() != RESOURCE_BYTES {
        return Err(CatalogError::Unverified);
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        match fs::symlink_metadata(format!("{path_text}{suffix}")) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(CatalogError::Unverified),
        }
    }
    let file = File::open(path).map_err(|_| CatalogError::Unavailable)?;
    let mut digest = Sha256::new();
    let size = std::io::copy(&mut file.take(RESOURCE_BYTES + 1), &mut digest)
        .map_err(|_| CatalogError::Unavailable)?;
    if size != RESOURCE_BYTES || format!("{:x}", digest.finalize()) != RESOURCE_SHA256 {
        return Err(CatalogError::Unverified);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn resource_paths() -> RuntimePaths {
        // The same lib is compiled by backend and backend/core. Resolve from the
        // source file in both layouts, never from a guessed working directory.
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(file!());
        let backend = source.ancestors().nth(3).unwrap();
        RuntimePaths::new(
            backend.join("data"),
            backend.join("target/reference-fixture"),
        )
        .unwrap()
    }

    #[test]
    fn exact_two_byte_codes_only_and_mixed_ranges_require_context() {
        for code in [
            "",
            "P0000",
            "p0000",
            "P030",
            "P03000",
            "P0300 ",
            " P0300",
            "P0300\r",
            "P03 0",
            "P0X00",
            "P4ABC",
            "V0300",
            "Ｐ0300",
            "p0300;",
            "B00\0F",
            "P0300 U0100",
        ] {
            assert!(DtcKey::parse(code).is_none(), "{code:?}");
        }
        for code in ["P0300", "P2FFF", "U0000", "B0000", "C0000", "p042a"] {
            let key = DtcKey::parse(code).unwrap();
            assert_eq!(key.as_str(), code.to_ascii_uppercase());
            assert!(!key.requires_context());
        }
        for code in ["P1000", "P3456", "B1234", "C2000", "U3ABC"] {
            assert!(DtcKey::parse(code).unwrap().requires_context());
        }
    }

    #[test]
    fn packaged_index_distinguishes_reference_missing_and_context() {
        let paths = resource_paths();
        let catalog = DtcCatalog::load(&paths).unwrap();
        assert_eq!(catalog.0.len(), 1968);
        let key = DtcKey::parse("p0300").unwrap();
        for (code, expected_digest) in [
            (
                "P0300",
                "8cd78c5768a777eafcb86a92d5e1436f27c4497e4671362f8c21d949b5aa4c67",
            ),
            (
                "U0100",
                "46a7fa3bfb763b893d7c8eb4e20fc54f3fbd4ea84e6bde4451fa772490ea2c4d",
            ),
        ] {
            let actual = catalog.lookup(&DtcKey::parse(code).unwrap());
            let Reference::English(text) = actual else {
                panic!("expected local reference for {code}");
            };
            assert_eq!(
                format!("{:x}", Sha256::digest(text.as_bytes())),
                expected_digest
            );
        }
        assert_eq!(
            catalog.lookup(&DtcKey::parse("P0FFF").unwrap()),
            Reference::Missing
        );
        assert_eq!(
            catalog.lookup(&DtcKey::parse("P3400").unwrap()),
            Reference::RequiresContext
        );
        let decoded = crate::diagnostics::decode_can_dtc_payload(&[0x43, 1, 0x03, 0x00]).unwrap();
        assert_eq!(key.as_str(), decoded[0].code);
        assert!(crate::diagnostics::decode_can_dtc_payload(&[0x43, 1, 0, 0]).is_err());
        verify_resource(&paths.code_descriptions_database()).unwrap();
    }

    #[test]
    fn unverified_result_set_is_never_exposed() {
        let db = Connection::open(":memory:").unwrap();
        db.execute("CREATE TABLE codes(id TEXT, desc TEXT); INSERT INTO codes VALUES ('P0300','synthetic');").unwrap();
        assert!(matches!(
            DtcCatalog::read_rows(&db),
            Err(CatalogError::Unverified)
        ));
        db.execute("INSERT INTO codes VALUES ('P0300','second');")
            .unwrap();
        assert!(matches!(
            DtcCatalog::read_rows(&db),
            Err(CatalogError::Unverified)
        ));
    }

    #[test]
    fn missing_or_changed_file_is_not_created_or_repaired() {
        let base = std::env::temp_dir().join(format!(
            "obdium-dtc-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir(&base).unwrap();
        let paths = RuntimePaths::new(base.clone(), base.with_extension("unused")).unwrap();
        let path = paths.code_descriptions_database();
        assert!(matches!(
            DtcCatalog::load(&paths),
            Err(CatalogError::Unavailable)
        ));
        assert!(!path.exists());
        let mut copy = fs::read(resource_paths().code_descriptions_database()).unwrap();
        copy[0] ^= 1;
        fs::write(&path, &copy).unwrap();
        assert!(matches!(
            DtcCatalog::load(&paths),
            Err(CatalogError::Unverified)
        ));
        assert_eq!(fs::read(&path).unwrap(), copy);
        fs::remove_file(&path).unwrap();
        fs::copy(resource_paths().code_descriptions_database(), &path).unwrap();
        let wal = PathBuf::from(format!("{}-wal", path.display()));
        fs::write(&wal, b"other").unwrap();
        assert!(matches!(
            DtcCatalog::load(&paths),
            Err(CatalogError::Unverified)
        ));
        assert_eq!(fs::read(&wal).unwrap(), b"other");
        fs::remove_file(wal).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(base).unwrap();
    }
}
