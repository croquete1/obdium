//! Recording exclusivity across processes. Kept in its own test binary: a
//! spawned child inherits open descriptors between fork and exec, which would
//! briefly keep locks of unrelated parallel tests alive.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use obdium::OBD;

const CHILD_ENV: &str = "OBDIUM_RECORDING_LOCK_CHILD_PATH";
static SERIAL: Mutex<()> = Mutex::new(());

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "obdium-recording-lock-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).unwrap();
    dir
}

/// Runs only as a child: records to the given path until stdin closes.
#[test]
fn recording_holder_child() {
    let Some(path) = std::env::var_os(CHILD_ENV) else {
        return;
    };
    let mut obd = OBD::new();
    obd.record_requests(true, path.to_string_lossy().into_owned());
    println!(
        "{}",
        if obd.is_recording() {
            "RECORDING"
        } else {
            "REFUSED"
        }
    );
    std::io::stdout().flush().unwrap();
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}

fn spawn_recorder(path: &Path) -> (Child, BufReader<ChildStdout>, String) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "recording_holder_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let state = (&mut reader)
        .lines()
        .map_while(Result::ok)
        .find(|line| line == "RECORDING" || line == "REFUSED")
        .expect("child reported no recording state");
    (child, reader, state)
}

#[test]
fn another_process_recording_the_same_destination_blocks_this_one() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = scratch("cross");
    let path = dir.join("requests.json");
    let (mut child, mut output, state) = spawn_recorder(&path);
    assert_eq!(state, "RECORDING");

    let mut obd = OBD::new();
    obd.record_requests(true, path.to_string_lossy().into_owned());
    assert!(!obd.is_recording());

    drop(child.stdin.take());
    let _ = output.read_to_end(&mut Vec::new());
    assert!(child.wait().unwrap().success());
    obd.record_requests(true, path.to_string_lossy().into_owned());
    assert!(obd.is_recording());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_killed_recorder_releases_the_destination() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = scratch("killed");
    let path = dir.join("requests.json");
    let (mut child, _output, state) = spawn_recorder(&path);
    assert_eq!(state, "RECORDING");
    child.kill().unwrap();
    child.wait().unwrap();

    let mut obd = OBD::new();
    obd.record_requests(true, path.to_string_lossy().into_owned());
    assert!(obd.is_recording());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn this_process_recording_blocks_a_child_process() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let dir = scratch("parent");
    let path = dir.join("requests.json");
    let mut obd = OBD::new();
    obd.record_requests(true, path.to_string_lossy().into_owned());
    assert!(obd.is_recording());
    let (mut child, mut output, state) = spawn_recorder(&path);
    assert_eq!(state, "REFUSED");
    drop(child.stdin.take());
    let _ = output.read_to_end(&mut Vec::new());
    child.wait().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
