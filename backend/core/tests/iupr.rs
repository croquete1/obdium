//! Temporary integration target while the shared library export is coordinated.
//! Compile the candidate against the actual ISO-TP implementation.
use obdium::isotp;

#[path = "../src/iupr.rs"]
mod iupr;
