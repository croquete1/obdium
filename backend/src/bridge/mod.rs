mod connection;
pub(crate) mod custom_pid;
mod diagnostic_read;
mod dtc_descriptions;
mod dtc_scan;
pub mod events;
mod pid_catalog;
mod ports;
mod session_mode;
mod session_request;
mod startup;
mod terminal;

use obdium::OBD;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

pub static ACTIVE_OBD: Lazy<Mutex<Option<Arc<Mutex<OBD>>>>> = Lazy::new(|| Mutex::new(None));

/// A fixed-width, ordered identifier for correlation within a single WebView.
fn parse_request_id(value: &str) -> Option<u128> {
    if value.len() != 32
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    u128::from_str_radix(value, 16).ok().filter(|id| *id != 0)
}

/// Retire only the owner of the active slot, never an equal-valued replacement.
/// The caller must hold the slot lock through any associated publication.
pub(super) fn retire_if_current<T>(slot: &mut Option<Arc<T>>, expected: &Arc<T>) -> bool {
    if slot
        .as_ref()
        .is_some_and(|current| Arc::ptr_eq(current, expected))
    {
        *slot = None;
        true
    } else {
        false
    }
}

/// Retire the captured session only. Match the watchdog's lock order; release
/// the active slot before closing the retired transport.
pub(super) fn retire_owned_session<T>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    publish: impl FnOnce(&T),
    close: impl FnOnce(&mut T),
) {
    let Ok(mut transport) = owner.lock() else {
        return;
    };
    {
        let Ok(mut active) = slot.lock() else {
            return;
        };
        if !retire_if_current(&mut active, owner) {
            return;
        }
        publish(&transport);
    }
    close(&mut transport);
}

/// A catalog belongs to the connection that produced it, not to an
/// equal-valued replacement. A weak owner never keeps its transport alive.
pub(super) struct SessionSnapshot<T, V> {
    owner: Weak<T>,
    value: V,
}

impl<T, V> SessionSnapshot<T, V> {
    pub(super) fn new(owner: &Arc<T>, value: V) -> Self {
        Self {
            owner: Arc::downgrade(owner),
            value,
        }
    }

    /// Caller holds the active-slot lock until publication completes.
    pub(super) fn for_active(&self, slot: &Option<Arc<T>>) -> Option<&V> {
        slot.as_ref()
            .filter(|active| self.owner.ptr_eq(&Arc::downgrade(active)))
            .map(|_| &self.value)
    }
}

/// Install and return evidence only while its original owner is active.
/// The caller holds the active and snapshot locks through publication.
pub(super) fn install_snapshot_if_current<'a, T, V>(
    active: &Option<Arc<T>>,
    stored: &'a mut Option<SessionSnapshot<T, V>>,
    snapshot: SessionSnapshot<T, V>,
) -> Option<&'a V> {
    snapshot.for_active(active)?;
    Some(&stored.insert(snapshot).value)
}

/// Install the new owner before notifying consumers that it is connected.
/// The caller holds the active-slot lock through notification.
pub(super) fn activate_and_publish<T>(
    slot: &mut Option<Arc<T>>,
    owner: &Arc<T>,
    publish: impl FnOnce(),
) {
    *slot = Some(Arc::clone(owner));
    publish();
}

/// Resolve the owner at request time and publish only while it is still active.
/// Never hold the active slot during transport I/O; check ownership before and after.
pub(super) fn read_active_session<T, V>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    read: impl FnOnce(&mut T) -> V,
    publish: impl FnOnce(V),
) {
    let owner = {
        let Ok(active) = slot.lock() else {
            return;
        };
        let Some(owner) = active.as_ref() else {
            return;
        };
        Arc::clone(owner)
    };
    read_owned_session(slot, &owner, read, publish);
}

/// Use the owner captured when the request was received, never resolve a
/// replacement transport after a request has waited in a queue.
pub(super) fn read_owned_session<T, V>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    read: impl FnOnce(&mut T) -> V,
    publish: impl FnOnce(V),
) {
    let value = {
        let Ok(mut transport) = owner.lock() else {
            return;
        };
        {
            let Ok(active) = slot.lock() else {
                return;
            };
            if !active
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, owner))
            {
                return;
            }
        }
        read(&mut transport)
    };
    let Ok(active) = slot.lock() else {
        return;
    };
    if active
        .as_ref()
        .is_some_and(|current| Arc::ptr_eq(current, owner))
    {
        publish(value);
    }
}

/// Lock `owner` for one step only while it is the active session and `alive`.
/// Lock order is owner, then active slot, matching the watchdog. A poisoned
/// lock, a replaced or retired owner, or a dead session all return `None`.
pub(crate) fn lock_if_current<'a, T>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &'a Arc<Mutex<T>>,
    alive: impl FnOnce(&T) -> bool,
) -> Option<MutexGuard<'a, T>> {
    let guard = owner.lock().ok()?;
    let current = slot
        .lock()
        .ok()?
        .as_ref()
        .is_some_and(|active| Arc::ptr_eq(active, owner));
    (current && alive(&guard)).then_some(guard)
}

/// Serialize a bounded publication with retirement and activation. Transport
/// I/O must already be complete. Keep the watchdog's transport -> slot order.
pub(crate) fn publish_if_current<T>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    connected: impl FnOnce(&T) -> bool,
    publish: impl FnOnce(&Option<Arc<Mutex<T>>>),
) -> bool {
    let Ok(transport) = owner.lock() else {
        return false;
    };
    let Ok(active) = slot.lock() else {
        return false;
    };
    if !connected(&transport)
        || !active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, owner))
    {
        return false;
    }
    publish(&active);
    true
}

pub(crate) static CUSTOM_PIDS_TRACKED: Lazy<Mutex<custom_pid::Registry>> =
    Lazy::new(Mutex::default);

// Structs that are used as payloads between frontend and backend.

/// Very brief vehicle information
/// No detailed information- use VehicleInfoExtended
/// with the VIN struct for that instead.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct VehicleInfo {
    session_id: String,
    vin: String,
    make: String,
    model: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct CustomPid {
    pub name: String,
    pub mode: String,
    pub pid: String,
    pub unit: String,
    pub command: String,
    pub equation: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub(crate) struct FrontendNotification {
    pub title: &'static str,
    pub description: &'static str,
}

/// All relevant information about a
/// vehicle.
///
/// Essential when the frontend
/// requests vehicle info about a VIN but
/// can't use the VIN struct and it's methods.
#[derive(Serialize, Deserialize, Clone, Default)]
struct VehicleInfoExtended {
    error_msg: String,
    vin: String,
    make: String,
    model: String,
    model_year: String,
    engine_model: String,
    cylinder_count: String,
    axel_count: String,
    traction_control: String,
    plant_country: String,
    plant_city: String,
    plant_state: String,
    semi_auto_headlamp_beam_switching: String,
    dynamic_brake_support: String,
    airbag_locations_knee: String,
    airbag_locations_side: String,
    drive_type: String,
    fuel_type: String,
    fuel_delivery_type: String,
    engine_manufacturer: String,
    anti_lock_braking_system: String,
    transmission_style: String,
    steering_location: String,
    keyless_ignition: String,
    top_speed: String,
    daytime_running_light: String,
    window_auto_reverse: String,
    airbag_locations_front: String,
    front_wheel_size: String,
    rear_wheel_size: String,
    automatic_crash_notification: String,
    trim: String,
    transmission_speeds: String,
    vehicle_base_price: String,
    number_of_rows: String,
    number_of_seats: String,
    brake_system: String,
    engine_displacement: String,
    gross_vehicle_weight_rating: String,
    airbag_locations_curtain: String,
    backup_camera: String,
    body_style: String,
    vehicle_manufacturer: String,
}

/// Tells the frontend the serial port
/// connection status.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct ConnectionStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    ticket: Option<connection::Ticket>,
    connected: bool,
    request_mode: obdium::RequestMode,
    source_generation: u32,
    session_id: Option<String>,
    message: String,
    serial_port: String,
    baud_rate: u32,
    protocol: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConnectPayload {
    ticket: connection::Ticket,
    serial_port: String,
    baud_rate: u32,
    protocol: u8,
    automatic_page: Option<String>,
}

#[cfg(test)]
mod session_ownership_tests {
    use super::{
        activate_and_publish, install_snapshot_if_current, lock_if_current, read_active_session,
        read_owned_session, retire_if_current, retire_owned_session, SessionSnapshot,
    };
    use std::sync::{Arc, Mutex};

    #[test]
    fn superseded_watcher_cannot_retire_a_replacement() {
        let old = Arc::new(Mutex::new(42));
        let replacement = Arc::new(Mutex::new(42));
        let mut slot = Some(Arc::clone(&replacement));
        assert!(!retire_if_current(&mut slot, &old));
        assert!(slot
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &replacement)));
    }

    #[test]
    fn queued_disconnect_never_retires_or_closes_a_replacement() {
        let old = Arc::new(Mutex::new(1));
        let replacement = Arc::new(Mutex::new(2));
        let slot = Mutex::new(Some(Arc::clone(&old)));
        let captured = Arc::clone(slot.lock().unwrap().as_ref().unwrap());
        *slot.lock().unwrap() = Some(Arc::clone(&replacement));

        retire_owned_session(
            &slot,
            &captured,
            |_| panic!("retired session published"),
            |_| panic!("retired session closed by stale request"),
        );
        assert!(Arc::ptr_eq(
            slot.lock().unwrap().as_ref().unwrap(),
            &replacement
        ));
        assert_eq!(*old.lock().unwrap(), 1);
        assert_eq!(*replacement.lock().unwrap(), 2);
    }

    #[test]
    fn current_disconnect_publishes_and_closes_once_without_active_lock() {
        let owner = Arc::new(Mutex::new(1));
        let slot = Mutex::new(Some(Arc::clone(&owner)));
        let mut published = 0;
        retire_owned_session(
            &slot,
            &owner,
            |value| {
                assert_eq!(*value, 1);
                assert!(slot.try_lock().is_err());
                published += 1;
            },
            |value| {
                assert!(slot.try_lock().unwrap().is_none());
                *value = 0;
            },
        );
        retire_owned_session(
            &slot,
            &owner,
            |_| panic!("duplicate publication"),
            |_| panic!("duplicate close"),
        );
        assert_eq!(published, 1);
        assert_eq!(*owner.lock().unwrap(), 0);
    }

    #[test]
    fn completed_catalog_is_available_without_another_request() {
        let owner = Arc::new(Mutex::new(1));
        let active = Some(Arc::clone(&owner));
        let mut stored = None;
        assert_eq!(
            install_snapshot_if_current(
                &active,
                &mut stored,
                SessionSnapshot::new(&owner, "ready")
            ),
            Some(&"ready")
        );
        assert_eq!(stored.as_ref().unwrap().for_active(&active), Some(&"ready"));
    }

    #[test]
    fn delayed_catalog_cannot_replace_or_publish_current_catalog() {
        let old = Arc::new(Mutex::new(1));
        let current = Arc::new(Mutex::new(2));
        let active = Some(Arc::clone(&current));
        let mut stored = Some(SessionSnapshot::new(&current, "current"));
        let late = SessionSnapshot::new(&old, "late");
        assert_eq!(
            install_snapshot_if_current(&active, &mut stored, late),
            None
        );
        assert_eq!(
            stored.as_ref().unwrap().for_active(&active),
            Some(&"current")
        );
        assert_eq!(
            install_snapshot_if_current(
                &None,
                &mut stored,
                SessionSnapshot::new(&current, "disconnected")
            ),
            None
        );
    }

    #[test]
    fn catalog_snapshot_only_belongs_to_its_active_owner() {
        let first = Arc::new(Mutex::new(42));
        let second = Arc::new(Mutex::new(42));
        let snapshot = SessionSnapshot::new(&first, "first");
        assert_eq!(
            snapshot.for_active(&Some(Arc::clone(&first))),
            Some(&"first")
        );
        assert_eq!(snapshot.for_active(&Some(second)), None);
        assert_eq!(snapshot.for_active(&None), None);
    }

    #[test]
    fn catalog_snapshot_does_not_retain_disconnected_transport() {
        let first = Arc::new(Mutex::new(42));
        let weak = Arc::downgrade(&first);
        let snapshot = SessionSnapshot::new(&first, "first");
        drop(first);
        assert!(weak.upgrade().is_none());
        assert_eq!(snapshot.for_active(&None), None);
    }

    #[test]
    fn activation_replaces_owner_before_read_requests_are_served() {
        let old = Arc::new(Mutex::new(1));
        let current = Arc::new(Mutex::new(2));
        let mut active = Some(old);
        let mut announced = false;
        activate_and_publish(&mut active, &current, || announced = true);
        assert!(announced);
        let slot = Mutex::new(active);
        let mut published = None;
        read_active_session(&slot, |value| *value, |value| published = Some(value));
        assert_eq!(published, Some(2));
    }

    #[test]
    fn read_requests_use_only_the_current_transport() {
        let old = Arc::new(Mutex::new(1));
        let current = Arc::new(Mutex::new(2));
        let slot = Mutex::new(Some(Arc::clone(&current)));
        let mut published = Vec::new();
        read_active_session(
            &slot,
            |transport| {
                *transport += 1;
                *transport
            },
            |value| published.push(value),
        );
        assert_eq!(*old.lock().unwrap(), 1);
        assert_eq!(*current.lock().unwrap(), 3);
        assert_eq!(published, vec![3]);
        *slot.lock().unwrap() = None;
        read_active_session(
            &slot,
            |_| panic!("unexpected read"),
            |_: i32| panic!("unexpected publication"),
        );
    }

    #[test]
    fn queued_owner_never_reads_a_replacement_transport() {
        let old = Arc::new(Mutex::new(1));
        let replacement = Arc::new(Mutex::new(2));
        let slot = Mutex::new(Some(Arc::clone(&replacement)));
        read_owned_session(
            &slot,
            &old,
            |_| panic!("retired transport read"),
            |_: i32| panic!("retired transport published"),
        );
        assert_eq!(*old.lock().unwrap(), 1);
        assert_eq!(*replacement.lock().unwrap(), 2);

        let mut published = None;
        read_owned_session(
            &slot,
            &replacement,
            |value| *value,
            |value| published = Some(value),
        );
        assert_eq!(published, Some(2));
    }

    #[test]
    fn replacement_during_read_suppresses_stale_publication() {
        let old = Arc::new(Mutex::new(1));
        let replacement = Arc::new(Mutex::new(1));
        let slot = Mutex::new(Some(Arc::clone(&old)));
        read_active_session(
            &slot,
            |transport| {
                *slot.lock().unwrap() = Some(Arc::clone(&replacement));
                *transport
            },
            |_| panic!("superseded read published"),
        );
        assert!(slot
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &replacement)));
    }

    #[test]
    fn polling_lock_requires_current_live_owner() {
        let owner = Arc::new(Mutex::new(true));
        let slot = Mutex::new(Some(Arc::clone(&owner)));
        assert!(lock_if_current(&slot, &owner, |alive| *alive).is_some());

        // Disconnected session.
        *owner.lock().unwrap() = false;
        assert!(lock_if_current(&slot, &owner, |alive| *alive).is_none());
        *owner.lock().unwrap() = true;

        // Replaced or retired session, even if still connected.
        let replacement = Arc::new(Mutex::new(true));
        *slot.lock().unwrap() = Some(Arc::clone(&replacement));
        assert!(lock_if_current(&slot, &owner, |alive| *alive).is_none());
        *slot.lock().unwrap() = None;
        assert!(lock_if_current(&slot, &owner, |alive| *alive).is_none());
    }

    #[test]
    fn polling_lock_does_not_panic_on_poisoned_session() {
        let owner = Arc::new(Mutex::new(true));
        let slot = Mutex::new(Some(Arc::clone(&owner)));
        let poisoned = Arc::clone(&owner);
        let _ = std::thread::spawn(move || {
            let _guard = poisoned.lock().unwrap();
            panic!("poison the session lock");
        })
        .join();
        assert!(lock_if_current(&slot, &owner, |alive| *alive).is_none());
    }

    #[test]
    fn current_owner_can_retire_exactly_once() {
        let current = Arc::new(Mutex::new(42));
        let mut slot = Some(Arc::clone(&current));
        assert!(retire_if_current(&mut slot, &current));
        assert!(slot.is_none());
        assert!(!retire_if_current(&mut slot, &current));
    }

    #[test]
    fn delayed_watcher_after_replacement_cannot_clear_active_slot() {
        let old = Arc::new(Mutex::new(1));
        let replacement = Arc::new(Mutex::new(2));
        let slot = Arc::new(Mutex::new(Some(Arc::clone(&old))));
        let (resume, wait) = std::sync::mpsc::channel();
        let worker_slot = Arc::clone(&slot);
        let watcher = std::thread::spawn(move || {
            wait.recv().unwrap();
            let mut slot = worker_slot.lock().unwrap();
            retire_if_current(&mut slot, &old)
        });
        *slot.lock().unwrap() = Some(Arc::clone(&replacement));
        resume.send(()).unwrap();
        assert!(!watcher.join().unwrap());
        assert!(slot
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &replacement)));
    }
}
