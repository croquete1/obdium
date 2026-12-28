//! Offline reference for a Tauri scan. A description never changes the
//! observed code or establishes that it applies to a particular vehicle.
use obdium::dtc_reference::{CatalogError, DtcCatalog, DtcKey, Reference, RESOURCE_SHA256};
use obdium::RuntimePaths;
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(super) enum Provenance {
    English { revision_sha256: &'static str },
    Missing { revision_sha256: &'static str },
    ContextRequired,
    Unavailable,
    Unverified,
}

pub(super) struct Descriptions {
    paths: RuntimePaths,
    // Both failures and successes belong to this window's configured resource.
    // Retry only on restart, never once per code or on the presentation thread.
    catalog: OnceLock<Result<DtcCatalog, CatalogError>>,
}

impl Descriptions {
    pub(super) fn new(paths: RuntimePaths) -> Self {
        Self {
            paths,
            catalog: OnceLock::new(),
        }
    }

    pub(super) fn resolve(&self, code: &str) -> (Provenance, &str) {
        self.lookup(code, DtcCatalog::load)
    }

    fn lookup(
        &self,
        code: &str,
        load: impl FnOnce(&RuntimePaths) -> Result<DtcCatalog, CatalogError>,
    ) -> (Provenance, &str) {
        let Some(key) = DtcKey::parse(code) else {
            return (Provenance::Unverified, "");
        };
        if key.requires_context() {
            return (Provenance::ContextRequired, "");
        }
        let catalog = match self.catalog.get_or_init(|| load(&self.paths)) {
            Ok(catalog) => catalog,
            Err(CatalogError::Unavailable) => return (Provenance::Unavailable, ""),
            Err(CatalogError::Unverified) => return (Provenance::Unverified, ""),
        };
        match catalog.lookup(&key) {
            Reference::RequiresContext => (Provenance::ContextRequired, ""),
            Reference::Missing => (
                Provenance::Missing {
                    revision_sha256: RESOURCE_SHA256,
                },
                "",
            ),
            Reference::English(text) => (
                Provenance::English {
                    revision_sha256: RESOURCE_SHA256,
                },
                text,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, path::Path};

    fn paths() -> RuntimePaths {
        let backend = Path::new(env!("CARGO_MANIFEST_DIR"));
        RuntimePaths::new(
            backend.join("data"),
            backend.join("target/reference-fixture"),
        )
        .unwrap()
    }

    #[test]
    fn one_load_for_repeated_codes_and_no_lookup_for_ambiguous_ranges() {
        let descriptions = Descriptions::new(paths());
        let loads = Cell::new(0);
        let load = |resource: &RuntimePaths| {
            assert_eq!(resource, &paths());
            loads.set(loads.get() + 1);
            DtcCatalog::load(resource)
        };
        for code in ["P143C", "P3400", "B2000", "C1000", "U3210"] {
            assert_eq!(
                descriptions.lookup(code, load),
                (Provenance::ContextRequired, "")
            );
        }
        for code in ["", "P0000", "P0300 ", "P0300 P143C"] {
            assert_eq!(
                descriptions.lookup(code, load),
                (Provenance::Unverified, "")
            );
        }
        assert_eq!(loads.get(), 0);
        for _ in 0..100 {
            let (origin, text) = descriptions.lookup("P0300", load);
            assert_eq!(
                origin,
                Provenance::English {
                    revision_sha256: RESOURCE_SHA256
                }
            );
            assert!(!text.is_empty());
            assert_eq!(
                descriptions.lookup("P0FFF", load),
                (
                    Provenance::Missing {
                        revision_sha256: RESOURCE_SHA256
                    },
                    ""
                )
            );
        }
        assert_eq!(loads.get(), 1);
    }

    #[test]
    fn catalogue_failures_are_distinct_and_never_switch_to_a_different_file() {
        for (error, expected) in [
            (CatalogError::Unavailable, Provenance::Unavailable),
            (CatalogError::Unverified, Provenance::Unverified),
        ] {
            let descriptions = Descriptions::new(paths());
            assert_eq!(descriptions.lookup("P0300", |_| Err(error)), (expected, ""));
            assert_eq!(descriptions.resolve("P0300"), (expected, ""));
            assert_eq!(descriptions.resolve("U0123"), (expected, ""));
            assert_eq!(
                descriptions.resolve("P143C"),
                (Provenance::ContextRequired, "")
            );
        }
    }
}
