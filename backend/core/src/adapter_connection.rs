//! Explicit adapter connection, separate from passive discovery.
//!
//! This synchronous service is intended for an owned background worker, not
//! a GUI callback. A configured adapter is not evidence of ECU communication.

use crate::adapter_discovery::{ConnectionTarget, SerialPortInventory};
use crate::protocol::ProtocolSelection;
use crate::{Error, OBD};

#[derive(Debug, thiserror::Error)]
pub enum AdapterConnectionError {
    #[error("An adapter is already configured; disconnect before reconnecting")]
    AlreadyConfigured,
    #[error("Synthetic replay is not a physical serial port")]
    SyntheticTarget,
    #[error("Could not refresh serial port inventory: {0}")]
    Discovery(#[source] serialport::Error),
    #[error("Selected serial port is no longer available")]
    PortUnavailable,
    #[error("Adapter initialization failed: {0}")]
    Initialization(#[source] Error),
}

/// Exclusive owner of the existing diagnostic engine. The raw engine is
/// deliberately not exposed to callers of this connection-only API.
pub struct NativeAdapter {
    obd: OBD,
}

impl Default for NativeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeAdapter {
    pub fn new() -> Self {
        Self { obd: OBD::new() }
    }

    /// Explicitly initialize the selected adapter using the existing core.
    ///
    /// This may block during OS enumeration, serial opening and initialization.
    /// No ECU communication is asserted; a subsequent probe must establish it.
    /// Port names are not stable hardware identities, and a hotplug race remains
    /// possible between enumeration and opening. Do not auto-reconnect.
    pub fn connect(&mut self, target: &ConnectionTarget) -> Result<(), AdapterConnectionError> {
        connect_selected(
            self.obd.is_connected(),
            target,
            SerialPortInventory::discover,
            |port, baud, protocol| self.obd.connect(port, baud, protocol),
        )
    }

    /// Local adapter handle state only; not a liveness or vehicle check.
    pub fn is_adapter_configured(&self) -> bool {
        self.obd.is_connected()
    }

    pub fn disconnect(&mut self) {
        self.obd.disconnect();
    }
}

fn protocol_number(selection: ProtocolSelection) -> u8 {
    match selection {
        ProtocolSelection::Automatic => 0,
        ProtocolSelection::Manual(protocol) => protocol as u8,
    }
}

fn connect_selected(
    already_configured: bool,
    target: &ConnectionTarget,
    discover: impl FnOnce() -> serialport::Result<SerialPortInventory>,
    initialize: impl FnOnce(&str, u32, u8) -> Result<(), Error>,
) -> Result<(), AdapterConnectionError> {
    if already_configured {
        return Err(AdapterConnectionError::AlreadyConfigured);
    }
    // The legacy engine interprets this exact name as synthetic replay.
    if target.port() == "DEMO MODE" {
        return Err(AdapterConnectionError::SyntheticTarget);
    }
    let inventory = discover().map_err(AdapterConnectionError::Discovery)?;
    if !inventory.names().iter().any(|name| name == target.port()) {
        return Err(AdapterConnectionError::PortUnavailable);
    }
    initialize(
        target.port(),
        target.baud_rate(),
        protocol_number(target.protocol()),
    )
    .map_err(AdapterConnectionError::Initialization)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter_discovery::discover_with;
    use std::num::NonZeroU32;

    fn inventory(names: &[&str]) -> SerialPortInventory {
        discover_with(|| {
            Ok(names
                .iter()
                .map(|name| serialport::SerialPortInfo {
                    port_name: (*name).into(),
                    port_type: serialport::SerialPortType::Unknown,
                })
                .collect())
        })
        .expect("inventory")
    }

    fn target(name: &str, protocol: u8) -> ConnectionTarget {
        inventory(&[name])
            .select(
                name,
                NonZeroU32::new(38_400).expect("nonzero"),
                ProtocolSelection::try_from(protocol).expect("protocol"),
            )
            .expect("target")
    }

    #[test]
    fn new_adapter_is_disconnected_and_disconnect_is_idempotent() {
        let mut adapter = NativeAdapter::new();
        assert!(!adapter.is_adapter_configured());
        adapter.disconnect();
        adapter.disconnect();
        assert!(!adapter.is_adapter_configured());
    }

    #[test]
    fn busy_adapter_is_not_reconfigured() {
        let result = connect_selected(
            true,
            &target("COM3", 0),
            || panic!("must not enumerate"),
            |_, _, _| panic!("must not initialize"),
        );
        assert!(matches!(result, Err(AdapterConnectionError::AlreadyConfigured)));
    }

    #[test]
    fn synthetic_target_cannot_enter_physical_connection_path() {
        let result = connect_selected(
            false,
            &target("DEMO MODE", 0),
            || panic!("must not enumerate"),
            |_, _, _| panic!("must not initialize"),
        );
        assert!(matches!(result, Err(AdapterConnectionError::SyntheticTarget)));
    }

    #[test]
    fn missing_port_and_enumeration_failure_never_initialize() {
        let target = target("COM3", 0);
        let missing = connect_selected(
            false,
            &target,
            || Ok(inventory(&["COM4"])),
            |_, _, _| panic!("must not initialize"),
        );
        assert!(matches!(missing, Err(AdapterConnectionError::PortUnavailable)));
        let failed = connect_selected(
            false,
            &target,
            || Err(serialport::Error::new(serialport::ErrorKind::Unknown, "failed")),
            |_, _, _| panic!("must not initialize"),
        );
        assert!(matches!(failed, Err(AdapterConnectionError::Discovery(_))));
    }

    #[test]
    fn exact_selection_is_forwarded_once_for_all_standard_protocols() {
        for number in 0..=9 {
            let target = target("COM3", number);
            let result = connect_selected(
                false,
                &target,
                || Ok(inventory(&["COM3", "COM4"])),
                |port, baud, protocol| {
                    assert_eq!((port, baud, protocol), ("COM3", 38_400, number));
                    Ok(())
                },
            );
            assert!(result.is_ok());
        }
    }

    #[test]
    fn initialization_error_is_not_reported_as_success() {
        let result = connect_selected(
            false,
            &target("COM3", 6),
            || Ok(inventory(&["COM3"])),
            |_, _, _| Err(Error::ConnectionFailed),
        );
        assert!(matches!(
            result,
            Err(AdapterConnectionError::Initialization(Error::ConnectionFailed))
        ));
    }
}
