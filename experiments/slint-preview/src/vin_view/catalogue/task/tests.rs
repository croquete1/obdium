use super::*;
use std::fs;
use std::sync::mpsc::sync_channel;

fn isolated_paths(name: &str) -> RuntimePaths {
    let dir = std::env::temp_dir().join(format!("obdium-catalogue-{name}-{}", std::process::id()));
    RuntimePaths::new(dir.join("data"), dir.join("profile")).unwrap()
}

fn missing() -> Reply {
    Reply::Lookup(Err(VpicLookupError::NotInstalled))
}

#[test]
fn edit_discards_an_already_returned_offer_and_blocks_overlap() {
    let mut task = Task::default();
    let (sent, received) = sync_channel(0);
    task.start(move |_| {
        let reply = missing();
        sent.send(()).unwrap();
        reply
    })
    .unwrap();
    received.recv().unwrap();
    assert_eq!(
        task.start(|_| missing()).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    task.cancel();
    assert!(matches!(
        task.finish(),
        Some(Reply::Lookup(Err(VpicLookupError::Cancelled)))
    ));
    assert_eq!(
        task.confirm(isolated_paths("cancelled"))
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(!task.busy());
}

#[test]
fn only_a_current_missing_lookup_can_authorise_one_attempt() {
    let paths = isolated_paths("manual");
    let root = paths.app_data_dir().parent().unwrap();
    fs::create_dir(root).unwrap();
    let mut task = Task::default();
    let vin = "0".repeat(17);
    assert!(task.confirm(paths.clone()).is_err());
    task.lookup(paths.clone(), "INVALID".to_owned()).unwrap();
    assert!(matches!(
        task.finish(),
        Some(Reply::Lookup(Err(VpicLookupError::InvalidInput)))
    ));
    assert!(task.confirm(paths.clone()).is_err());
    task.lookup(paths.clone(), vin.clone()).unwrap();
    assert!(matches!(
        task.finish(),
        Some(Reply::Lookup(Err(VpicLookupError::NotInstalled)))
    ));
    task.cancel();
    assert!(task.confirm(paths.clone()).is_err());
    assert!(!paths.app_data_dir().exists());

    task.lookup(paths.clone(), vin.clone()).unwrap();
    assert!(matches!(
        task.finish(),
        Some(Reply::Lookup(Err(VpicLookupError::NotInstalled)))
    ));
    paths.ensure_app_data_dir().unwrap();
    let db = paths.vpic_database();
    fs::write(&db, b"preserve").unwrap();
    task.confirm(paths.clone()).unwrap();
    assert!(matches!(
        task.finish(),
        Some(Reply::Install(Err(VpicInstallError::ExistingFiles)))
    ));
    assert!(task.confirm(paths.clone()).is_err());
    task.lookup(paths.clone(), vin).unwrap();
    assert!(matches!(
        task.finish(),
        Some(Reply::Lookup(Err(VpicLookupError::UnknownDatabase)))
    ));
    assert!(task.confirm(paths.clone()).is_err());
    assert_eq!(fs::read(&db).unwrap(), b"preserve");
    fs::remove_file(db).unwrap();
    fs::remove_file(paths.app_data_dir().join("vpic.sqlite.lock")).unwrap();
    fs::remove_dir(paths.app_data_dir()).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn a_late_cancel_never_reports_a_committed_install_as_cancelled() {
    let mut task = Task::default();
    task.start(|_| Reply::Install(Ok(()))).unwrap();
    task.cancel();
    assert!(matches!(task.finish(), Some(Reply::Install(Ok(())))));
}

#[test]
fn shutdown_signals_and_joins_the_running_operation() {
    let mut task = Task::default();
    let (sent, received) = sync_channel(0);
    let (done, finished) = sync_channel(1);
    task.start(move |stop| {
        sent.send(()).unwrap();
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !stop() && std::time::Instant::now() < limit {
            thread::yield_now();
        }
        done.send(stop()).unwrap();
        missing()
    })
    .unwrap();
    received.recv().unwrap();
    task.shutdown();
    assert!(finished.try_recv().unwrap());
    assert!(!task.busy());
    assert!(task.confirm(isolated_paths("shutdown")).is_err());
}
