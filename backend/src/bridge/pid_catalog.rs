//! The index is static metadata. Evidence of support belongs to a single
//! discovery on a single connection and must never be inferred from that index.
use super::{install_snapshot_if_current, lock_if_current, publish_if_current, SessionSnapshot};
use obdium::{
    dicts::PID_INFOS,
    pid_collection::CollectionError,
    pid_support::{CapabilityReport, PidInventory},
    Error,
};
use serde::Serialize;
use std::sync::{Arc, Mutex};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PidCatalog {
    session_id: String,
    pids: Vec<CatalogItem>,
    #[serde(flatten)]
    outcome: CatalogOutcome,
}

#[derive(Serialize)]
#[serde(untagged)]
enum CatalogOutcome {
    Observed { report: CapabilityReport },
    Unavailable { failure: CatalogFailure },
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum CatalogFailure {
    NoData,
    Timeout,
    ProtocolChanged,
    ProtocolUnavailable,
    InvalidRange,
    Unavailable,
}

impl From<CollectionError> for CatalogFailure {
    fn from(error: CollectionError) -> Self {
        match error {
            CollectionError::ProtocolChanged => Self::ProtocolChanged,
            CollectionError::InvalidRange { .. } => Self::InvalidRange,
            CollectionError::Initial(source)
            | CollectionError::Protocol(source)
            | CollectionError::Transport { error: source, .. } => match source {
                Error::NoData => Self::NoData,
                Error::CommandWriteTimeout
                | Error::ReplyIdleTimeout
                | Error::ReplyDeadlineExceeded => Self::Timeout,
                Error::VehicleProtocolUnavailable | Error::InvalidProtocol(_) => {
                    Self::ProtocolUnavailable
                }
                // The initial probe may be unavailable in replay. Do not
                // attribute that to an ECU or forward a transport error string.
                _ => Self::Unavailable,
            },
        }
    }
}

// Deliberately omit the dictionary's default 'supported: false'. An unknown
// range or an unavailable inventory is not evidence of a negative response.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogItem {
    mode: &'static str,
    pid: &'static str,
    pid_name: &'static str,
    unit: &'static str,
    formula: &'static str,
}

impl PidCatalog {
    fn new(session_id: u64, inventory: Result<PidInventory, CollectionError>) -> Self {
        let pids = PID_INFOS
            .iter()
            .map(|item| CatalogItem {
                mode: item.mode,
                pid: item.pid,
                pid_name: item.pid_name,
                unit: item.unit,
                formula: item.formula,
            })
            .collect();
        let outcome = match inventory {
            Ok(inventory) => {
                let positions: Vec<_> = PID_INFOS
                    .iter()
                    .filter_map(|item| u8::from_str_radix(item.pid, 16).ok())
                    .collect();
                CatalogOutcome::Observed {
                    report: inventory.capability_report(&positions),
                }
            }
            Err(error) => CatalogOutcome::Unavailable {
                failure: error.into(),
            },
        };
        Self {
            session_id: session_id.to_string(),
            pids,
            outcome,
        }
    }
}

pub(super) type CatalogCache<T> = Mutex<Option<SessionSnapshot<Mutex<T>, PidCatalog>>>;

/// Capture the owner before waiting for I/O and check again after projection.
/// Requests racing acquisition are covered by the completion notification.
pub(super) fn collect_catalog<T>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    session_id: u64,
    cache: &CatalogCache<T>,
    connected: impl Fn(&T) -> bool,
    read: impl FnOnce(&mut T) -> Result<PidInventory, CollectionError>,
    emit: impl FnOnce(&PidCatalog),
) {
    let inventory = {
        let Some(mut transport) = lock_if_current(slot, owner, &connected) else {
            return;
        };
        read(&mut transport)
    };
    let snapshot = SessionSnapshot::new(owner, PidCatalog::new(session_id, inventory));
    publish_if_current(slot, owner, connected, |active| {
        let Ok(mut stored) = cache.lock() else { return };
        if let Some(catalog) = install_snapshot_if_current(active, &mut stored, snapshot) {
            emit(catalog);
        }
    });
}

/// A refresh is cache-only. Never reassign a prior snapshot to a new session.
pub(super) fn send_cached_catalog<T>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    session_id: u64,
    cache: &CatalogCache<T>,
    connected: impl FnOnce(&T) -> bool,
    emit: impl FnOnce(&PidCatalog),
) {
    publish_if_current(slot, owner, connected, |active| {
        let Ok(stored) = cache.lock() else { return };
        if let Some(catalog) = stored
            .as_ref()
            .and_then(|snapshot| snapshot.for_active(active))
        {
            if catalog.session_id == session_id.to_string() {
                emit(catalog);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_discovery_keeps_metadata_and_original_id_without_claiming_support() {
        let owner = Arc::new(Mutex::new(true));
        let active = Mutex::new(Some(Arc::clone(&owner)));
        let cache = Mutex::new(None);
        let mut events = Vec::new();
        let mut publish = |catalog: &PidCatalog| {
            assert!(active.try_lock().is_err());
            assert!(owner.try_lock().is_err());
            events.push(serde_json::to_value(catalog).unwrap());
        };
        let refresh = |id, emit: &mut dyn FnMut(&PidCatalog)| {
            send_cached_catalog(&active, &owner, id, &cache, |v| *v, emit);
        };
        refresh(u64::MAX, &mut publish);
        collect_catalog(
            &active,
            &owner,
            u64::MAX,
            &cache,
            |v| *v,
            |_| {
                assert!(active.try_lock().is_ok());
                Err(CollectionError::Initial(Error::NoData))
            },
            &mut publish,
        );
        refresh(1, &mut publish);
        refresh(u64::MAX, &mut publish);
        *owner.lock().unwrap() = false;
        refresh(u64::MAX, &mut publish);
        *owner.lock().unwrap() = true;
        let replacement = Arc::new(Mutex::new(true));
        *active.lock().unwrap() = Some(Arc::clone(&replacement));
        refresh(u64::MAX, &mut publish);
        send_cached_catalog(
            &active,
            &replacement,
            u64::MAX,
            &cache,
            |v| *v,
            &mut publish,
        );
        assert_eq!(events.len(), 2);
        assert_eq!(events[0], events[1]);
        assert_eq!(events[0]["sessionId"], u64::MAX.to_string());
        assert!(events[0].get("report").is_none());
        assert_eq!(events[0]["failure"], "no_data");
        let rows = events[0]["pids"].as_array().unwrap();
        assert_eq!(rows.len(), PID_INFOS.len());
        assert!(!rows.is_empty() && rows.len() <= 256);
        assert!(rows.iter().all(|row| row.get("supported").is_none()));
        assert!(rows.iter().all(|row| {
            let pid = row["pid"].as_str().unwrap();
            row["mode"] == "01"
                && pid.len() == 2
                && u8::from_str_radix(pid, 16).is_ok_and(|value| !value.is_multiple_of(32))
        }));
    }

    #[test]
    fn failed_inventory_exposes_only_the_bounded_reason() {
        for (error, reason) in [
            (
                CollectionError::Transport {
                    base: 0x20,
                    error: Error::ReplyDeadlineExceeded,
                },
                "timeout",
            ),
            (CollectionError::ProtocolChanged, "protocol_changed"),
            (
                CollectionError::Protocol(Error::VehicleProtocolUnavailable),
                "protocol_unavailable",
            ),
            (
                CollectionError::InvalidRange {
                    base: 0x20,
                    error: obdium::pid_support::PidRangeError::MissingSource,
                },
                "invalid_range",
            ),
            (
                CollectionError::Initial(Error::InitFailedSendingCommand("private payload".into())),
                "unavailable",
            ),
        ] {
            let event = serde_json::to_value(PidCatalog::new(1, Err(error))).unwrap();
            assert_eq!(event["failure"], reason);
            assert!(event.get("report").is_none());
            assert!(!event.to_string().contains("private payload"));
        }
    }

    #[test]
    fn replacement_or_disconnect_during_discovery_cannot_publish_or_cache() {
        for replace in [true, false] {
            let owner = Arc::new(Mutex::new(true));
            let active = Mutex::new(Some(Arc::clone(&owner)));
            let cache = Mutex::new(None);
            let mut reads = 0;
            for _ in 0..2 {
                collect_catalog(
                    &active,
                    &owner,
                    7,
                    &cache,
                    |v| *v,
                    |connected| {
                        reads += 1;
                        if replace {
                            *active.lock().unwrap() = Some(Arc::new(Mutex::new(true)));
                        } else {
                            *connected = false;
                        }
                        Err(CollectionError::Initial(Error::NoData))
                    },
                    |_| panic!("retired catalog published"),
                );
            }
            assert_eq!(reads, 1);
            assert!(cache.lock().unwrap().is_none());
        }
    }
}
