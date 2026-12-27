pub mod adapter_connection;
pub mod adapter_discovery;
pub mod capability_cache;
/// Single implementation in `pid::aftertreatment` (from #149, on main); public path kept for #151.
pub use pid::aftertreatment;
mod cmd;
pub mod custom_pid;
pub mod dbc;
pub mod ddt_catalog;
pub mod ddt_field;
pub mod ddt_import;
pub mod diagnostic_session;
pub mod diagnostic_worker;
pub mod dicts;
// Pending independent format and bench validation, keep DoIP out of runtime builds.
#[cfg(test)]
pub mod doip;
pub mod dtc_reference;
pub mod dtc_transaction;
pub mod exhaust_temperature;
pub mod freeze_frame;
pub mod isotp;
pub mod iupr;
pub mod live_data;
pub mod live_history;
pub mod mid;
pub mod mode09;
pub mod obd;
pub mod obdb_import;
pub mod odx_import;
pub mod oem_offline;
pub mod oem_registry;
mod pid;
pub mod pid_collection;
pub mod pid_support;
pub mod poll_metrics;
pub mod preview_services;
pub mod protocol;
pub mod readiness;
pub mod replay;
mod response;
pub mod response_timing;
pub mod runtime_paths;
pub mod scalar;
pub mod vin;
pub mod vin_transaction;

use std::sync::atomic::AtomicUsize;

pub use cmd::*;
pub use obd::*;
pub use pid::*;
pub use poll_metrics::{PollCommandId, PollQueryBatch, PollQueryObservation, PollQueryOutcome};
pub use replay::ReplaySummary;
pub use response::*;
pub use runtime_paths::{RuntimePaths, RuntimePathsError};

const CODE_DESC_DB_PATH: &str = "./data/code-descriptions.sqlite";
const MODE22_PIDS_DB_PATH: &str = "./data/model-pids.sqlite";

/// Whether or not to pause OBD threads
/// Keeps track of how many threads want to pause obd
/// If > 0, do not do low priority actions
pub static PAUSE_OBD_COUNT: AtomicUsize = AtomicUsize::new(0);
