//! An OS port listing carries no adapter or baud-rate evidence. Revalidate
//! the literal target at connect time, including a stored automatic choice.
use super::{connection::Failure, custom_pid::Registry, ConnectPayload};
use obdium::{
    adapter_discovery::{ConnectionTarget, SerialPortInventory, SERIAL_BAUD_RATES},
    protocol::ProtocolSelection,
};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
use std::sync::Mutex;

const DEMO: &str = "DEMO MODE";
const MAX_PORTS: usize = 256;
const MAX_NAME_BYTES: usize = 512;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Query {
    page_id: String,
    request_id: u32,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Reply {
    #[serde(flatten)]
    query: Query,
    #[serde(flatten)]
    result: Inventory,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum Inventory {
    Available { ports: Vec<String> },
    Unavailable,
    LimitExceeded,
}

fn within_limits(inventory: &SerialPortInventory) -> bool {
    inventory.names().len() <= MAX_PORTS
        && inventory
            .names()
            .iter()
            .all(|name| name.len() <= MAX_NAME_BYTES)
}

fn valid_name(name: &str) -> bool {
    name != DEMO
        && !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name.trim() == name
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

impl Query {
    pub(super) fn capture(payload: &str, registry: &Mutex<Registry>) -> Option<Self> {
        if payload.len() > 128 {
            return None;
        }
        let query = serde_json::from_str::<Self>(payload).ok()?;
        if query.request_id == 0 || !query.current(registry) {
            return None;
        }
        Some(query)
    }

    fn current(&self, registry: &Mutex<Registry>) -> bool {
        registry
            .try_lock()
            .is_ok_and(|state| state.page.matches_announcement(&self.page_id))
    }

    pub(super) fn list(
        self,
        registry: &Mutex<Registry>,
        discover: impl FnOnce() -> serialport::Result<SerialPortInventory>,
        send: impl FnOnce(Reply),
    ) {
        if !self.current(registry) {
            return;
        }
        let result = match discover() {
            Err(_) => Inventory::Unavailable,
            Ok(inventory) if !within_limits(&inventory) => Inventory::LimitExceeded,
            Ok(inventory) => Inventory::Available {
                ports: inventory
                    .names()
                    .iter()
                    .filter(|name| valid_name(name))
                    .cloned()
                    .collect(),
            },
        };
        if self.current(registry) {
            send(Reply {
                query: self,
                result,
            });
        }
    }
}

#[derive(Debug)]
pub(super) enum Target {
    Demo,
    Serial(ConnectionTarget),
}

impl Target {
    pub(super) fn port(&self) -> &str {
        match self {
            Self::Demo => DEMO,
            Self::Serial(target) => target.port(),
        }
    }

    pub(super) fn baud(&self) -> u32 {
        match self {
            Self::Demo => 0,
            Self::Serial(target) => target.baud_rate(),
        }
    }
}

impl ConnectPayload {
    pub(super) fn target(
        &self,
        discover: impl FnOnce() -> serialport::Result<SerialPortInventory>,
    ) -> Result<Target, Failure> {
        let protocol = ProtocolSelection::try_from(self.protocol).map_err(|_| Failure::Invalid)?;
        if self.serial_port == DEMO && self.baud_rate == 0 && self.protocol == 0 {
            return Ok(Target::Demo);
        }
        if !valid_name(&self.serial_port) || !SERIAL_BAUD_RATES.contains(&self.baud_rate) {
            return Err(Failure::Invalid);
        }
        let rate = NonZeroU32::new(self.baud_rate).ok_or(Failure::Invalid)?;
        let inventory = discover().map_err(|_| Failure::Unavailable)?;
        if !within_limits(&inventory) {
            return Err(Failure::Unavailable);
        }
        inventory
            .select(&self.serial_port, rate, protocol)
            .map(Target::Serial)
            .ok_or(Failure::Missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::custom_pid::tests::registry;
    use obdium::adapter_discovery::discover_with;
    use serde_json::json;
    use serialport::{Error, ErrorKind, SerialPortInfo, SerialPortType};
    use std::time::Instant;

    fn inventory(names: &[&str]) -> serialport::Result<SerialPortInventory> {
        discover_with(|| {
            Ok(names
                .iter()
                .map(|name| SerialPortInfo {
                    port_name: name.to_string(),
                    port_type: SerialPortType::Unknown,
                })
                .collect())
        })
    }

    fn failure() -> serialport::Result<SerialPortInventory> {
        Err(Error::new(ErrorKind::Unknown, "private OS detail"))
    }

    fn payload() -> String {
        json!({"pageId":format!("{:032x}",1),"requestId":1}).to_string()
    }

    #[test]
    fn passive_listing_keeps_empty_error_and_limit_distinct_without_baud_or_private_details() {
        let registry = registry();
        for (result, expected) in [
            (
                inventory(&[
                    "COM3",
                    "COM3",
                    "DEMO MODE",
                    "/dev/ports/Device Name",
                    "bad\nname",
                    "bad\u{202e}name",
                ]),
                json!({"status":"available","ports":["/dev/ports/Device Name","COM3"]}),
            ),
            (inventory(&[]), json!({"status":"available","ports":[]})),
            (failure(), json!({"status":"unavailable"})),
            (
                inventory(&[&"a".repeat(MAX_NAME_BYTES + 1)]),
                json!({"status":"limitExceeded"}),
            ),
        ] {
            let mut observed = vec![];
            let query = Query::capture(&payload(), &registry).unwrap();
            query.list(
                &registry,
                || result,
                |reply| observed.push(serde_json::to_value(reply).unwrap()),
            );
            let mut event = json!({"pageId":format!("{:032x}",1),"requestId":1});
            event
                .as_object_mut()
                .unwrap()
                .extend(expected.as_object().unwrap().clone());
            assert_eq!(observed, [event]);
        }
        let names: Vec<_> = (0..=MAX_PORTS).map(|id| format!("port {id}")).collect();
        let mut observed = None;
        Query::capture(&payload(), &registry).unwrap().list(
            &registry,
            || inventory(&names.iter().map(String::as_str).collect::<Vec<_>>()),
            |reply| observed = Some(reply.result),
        );
        assert!(matches!(observed, Some(Inventory::LimitExceeded)));
    }

    #[test]
    fn only_the_current_manual_page_can_list_ports_without_storage() {
        let registry = Mutex::new(Registry::default());
        let hello = |page: &str| {
            registry
                .lock()
                .unwrap()
                .page_loaded(&json!(page).to_string(), Instant::now())
        };
        let first = "manual-00000000000000010000000000000001";
        let next = "manual-00000000000000020000000000000001";
        let query = |page: &str| {
            Query::capture(
                &json!({"pageId":page, "requestId":1}).to_string(),
                &registry,
            )
        };
        assert!(query(first).is_none());
        assert!(Query::capture(r#"{"requestId":1}"#, &registry).is_none());
        assert!(hello(first).is_some());
        let pending = query(first).unwrap();
        assert!(query(next).is_none());
        assert!(query(&first[7..]).is_none());
        assert!(hello(next).is_some());
        assert!(hello(first).is_none());
        assert!(!pending.current(&registry));
        assert!(query(next).is_some());
        assert!(hello(&first[7..]).is_some());
        assert!(query(&first[7..]).is_some());
        assert!(hello(next).is_none());
        assert!(query(next).is_none());
    }

    #[test]
    fn a_replaced_page_cannot_start_or_receive_the_pending_inventory() {
        for during in [false, true] {
            let registry = registry();
            for bad in [
                "null",
                "{}",
                r#"{"pageId":"0","requestId":1}"#,
                r#"{"pageId":null,"requestId":1}"#,
                r#"{"requestId":0}"#,
                r#"{"requestId":4294967296}"#,
            ] {
                assert!(Query::capture(bad, &registry).is_none());
            }
            let query = Query::capture(&payload(), &registry).unwrap();
            let replace = || {
                registry
                    .lock()
                    .unwrap()
                    .page_loaded(&json!(format!("{:032x}", 2)).to_string(), Instant::now())
                    .unwrap();
            };
            if !during {
                replace();
            }
            let mut scans = 0;
            let mut replies = 0;
            query.list(
                &registry,
                || {
                    scans += 1;
                    replace();
                    inventory(&["COM3"])
                },
                |_| replies += 1,
            );
            assert_eq!(scans, usize::from(during));
            assert_eq!(replies, 0);
        }
    }

    fn request(port: &str, baud_rate: u32, protocol: u8) -> ConnectPayload {
        ConnectPayload {
            ticket: serde_json::from_value(json!({"pageGeneration":1,"requestId":1})).unwrap(),
            serial_port: port.into(),
            baud_rate,
            protocol,
            automatic_page: None,
        }
    }

    #[test]
    fn revalidation_never_selects_from_a_snapshot_the_picker_would_refuse() {
        let connect = request("COM3", 38_400, 0);
        let mut names: Vec<_> = (1..=MAX_PORTS).map(|id| format!("COM{id}")).collect();
        let select = |names: &[String]| {
            connect.target(|| inventory(&names.iter().map(String::as_str).collect::<Vec<_>>()))
        };
        assert_eq!(select(&names).unwrap().port(), "COM3");
        names.push("extra".into());
        assert_eq!(select(&names).unwrap_err(), Failure::Unavailable);
        names.truncate(3);
        names.push("a".repeat(MAX_NAME_BYTES));
        assert_eq!(select(&names).unwrap().port(), "COM3");
        names.push("a".repeat(MAX_NAME_BYTES + 1));
        assert_eq!(select(&names).unwrap_err(), Failure::Unavailable);
    }

    #[test]
    fn selection_is_explicit_and_revalidated_even_for_saved_connections() {
        for automatic_page in [None, Some(format!("{:032x}", 1))] {
            for rate in SERIAL_BAUD_RATES {
                let mut connect = request("/dev/ports/Device Name", rate, 6);
                connect.automatic_page = automatic_page.clone();
                let target = connect
                    .target(|| inventory(&["COM3", "/dev/ports/Device Name"]))
                    .unwrap();
                assert_eq!(target.port(), "/dev/ports/Device Name");
                assert_eq!(target.baud(), rate);
                assert_eq!(
                    connect
                        .target(|| inventory(&["/dev/ports/device name"]))
                        .unwrap_err(),
                    Failure::Missing
                );
                assert_eq!(connect.target(failure).unwrap_err(), Failure::Unavailable);
            }
        }
        for connect in [
            request("COM3", 0, 6),
            request("COM3", 1, 6),
            request("COM3", 38_400, 10),
            request("DEMO MODE", 38_400, 0),
            request("DEMO MODE", 0, 6),
            request("COM3\n", 38_400, 0),
        ] {
            assert_eq!(
                connect
                    .target(|| panic!("invalid selection must not enumerate"))
                    .unwrap_err(),
                Failure::Invalid
            );
        }
        let demo = request("DEMO MODE", 0, 0)
            .target(|| panic!("demo must not enumerate"))
            .unwrap();
        assert_eq!((demo.port(), demo.baud()), ("DEMO MODE", 0));
    }
}
