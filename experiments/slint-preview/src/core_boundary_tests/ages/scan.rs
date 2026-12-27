use super::*;
use obdium::dtc_transaction::decode_elm_dtc_transaction;

fn identified_vehicle(
    now: Instant,
) -> (
    VehicleScan,
    DiagnosticSession,
    Rc<RefCell<FailureSessionWorkerState>>,
) {
    let (mut session, state, target) = new_failure_session();
    session.connect(target).unwrap();
    complete_at(&mut session, &state, now, DiagnosticResult::Connect(Ok(())));
    let mut scan = VehicleScan::default();
    scan.start(&mut session, now).unwrap();
    let probe = || {
        DiagnosticResult::Probe(Ok(CapabilitySnapshot::from_offline_automatic_probe(
            "A6",
            "7E8 06 41 00 00 08 00 00\r7E9 06 41 00 00 08 00 00",
        )
        .unwrap()))
    };
    let vin = obdium::vin_transaction::decode_elm_vin_transaction(
        "7E8 10 14 49 02 01 54 53 54\r7E8 21 5A 5A 5A 41 42 31 43\r7E8 22 44 30 30 30 30 30 31",
        &[EcuSource::Can11(0x7E8), EcuSource::Can11(0x7E9)],
    )
    .unwrap();
    let mut read = diagnostic_view::synthetic_diagnostic_preview();
    read.readings[0].value.value = 100.0;
    read.readings[0].payload[2] = 100;
    for result in [
        probe(),
        DiagnosticResult::Vin(Ok(vin)),
        probe(),
        DiagnosticResult::Live(Ok(read)),
        probe(),
    ] {
        complete_at(&mut session, &state, now, result);
        assert!(scan.advance(&mut session, now));
    }
    let dtcs = decode_elm_dtc_transaction("7E8 02 43 00", DtcService::Confirmed).unwrap();
    complete_at(
        &mut session,
        &state,
        now,
        DiagnosticResult::Dtcs(Ok(DtcRead::from_can(
            DtcService::Confirmed,
            dtcs,
            vec![EcuSource::Can11(0x7E9)],
        ))),
    );
    assert!(scan.advance(&mut session, now));
    assert_eq!(scan.state(), ScanState::Complete);
    assert!(scan.report().is_partial());
    assert!(scan.report().trouble_codes.as_ref().unwrap()[0]
        .1
        .is_empty());
    (scan, session, state)
}

fn measurement(ui: &PreviewWindow) -> OemRow {
    ui.get_vehicle_scan_rows()
        .iter()
        .find(|row| row.kind == OemRowKind::Value)
        .unwrap()
}

#[test]
fn scan_age_ticks_preserve_the_report_until_its_inputs_change() {
    let ui = headless_window();
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    let start = Instant::now();
    let (mut scan, mut session, state) = identified_vehicle(start);
    let clock = native_ages::ScanRefresh::default();
    let cache = [oem_profiles::row(OemRowKind::CacheNew, "CAN 7E8", "")];
    let package = OemPackage::new(BUILT_IN_REGISTRY, Vec::new()).unwrap();
    let show = |at, advanced, units, profiles: Option<&OemPackage>, rows: &[OemRow]| {
        clock.tick(&ui, scan.report().updated_at, at, advanced, || {
            render_vehicle_scan_rows(&ui, &scan, profiles, rows, units);
        });
    };
    let mut units = UnitPreferences::default();
    show(start, true, units, None, &cache);
    let original = ui.get_vehicle_scan_rows();
    assert!(original.iter().any(|row| row.kind == OemRowKind::CacheNew));
    assert!(original
        .iter()
        .any(|row| row.kind == OemRowKind::RegistryUnavailable));
    assert_eq!(ui.get_vehicle_scan_status_key(), VehicleScanStatus::Partial);
    let speed = measurement(&ui);
    assert!(speed.label.starts_with("Velocidade do veículo | "));
    assert_eq!(speed.unit, "km/h");
    assert_eq!(speed.value, "100");
    show(
        start + Duration::from_millis(999),
        false,
        units,
        None,
        &cache,
    );
    assert_eq!(ui.get_vehicle_scan_age_value(), "0");
    let second = start + Duration::from_secs(1);
    show(second, false, units, None, &cache);
    assert_eq!(ui.get_scan_age_description(), "Observado há 1 segundo");
    assert!(
        ui.get_vehicle_scan_rows() == original,
        "unchanged scan rows were replaced"
    );
    show(second + Duration::from_secs(1), false, units, None, &cache);
    assert_eq!(ui.get_scan_age_description(), "Observado há 2 segundos");
    assert!(ui.get_vehicle_scan_rows() == original);

    let now = second + Duration::from_millis(1010);
    apply_ui_language(&ui, UiLanguage::English).unwrap();
    clock.invalidate();
    show(now, false, units, None, &cache);
    assert!(measurement(&ui).label.starts_with("Vehicle speed | "));
    assert_eq!(ui.get_scan_age_description(), "Observed 2 seconds ago");
    units.set_speed(Unit::MilesPerHour);
    clock.invalidate();
    show(now, false, units, None, &cache);
    assert_eq!(measurement(&ui).unit, "mph");
    assert_eq!(measurement(&ui).payload, speed.payload);
    clock.invalidate();
    show(now, false, units, Some(&package), &cache);
    assert!(!ui
        .get_vehicle_scan_rows()
        .iter()
        .any(|row| row.kind == OemRowKind::RegistryUnavailable));
    clock.invalidate();
    show(now, false, units, Some(&package), &[]);
    let current = ui.get_vehicle_scan_rows();
    assert!(!current.iter().any(|row| row.kind == OemRowKind::CacheNew));
    assert!(current.iter().any(|row| row.kind == OemRowKind::NoReply));
    show(now, false, units, Some(&package), &[]);
    assert!(ui.get_vehicle_scan_rows() == current);
    assert_eq!(state.borrow().submitted_requests, 7);

    show(
        start + Duration::from_secs(3),
        false,
        units,
        Some(&package),
        &[],
    );
    assert_eq!(ui.get_scan_age_description(), "Observed 3 seconds ago");
    assert!(ui.get_vehicle_scan_rows() == current);

    let now = start + Duration::from_secs(4);
    scan.start(&mut session, now).unwrap();
    clear_scan_display(&ui, VehicleScanStatus::Running);
    clock.invalidate();
    let mut rebuilt = false;
    clock.tick(&ui, scan.report().updated_at, now, false, || rebuilt = true);
    assert!(!rebuilt);
    assert!(!ui.get_vehicle_scan_age_present());
    assert_eq!(ui.get_vehicle_scan_rows().row_count(), 0);
    session.cancel().unwrap();
    assert!(scan.advance(&mut session, now));
    clock.tick(&ui, scan.report().updated_at, now, true, || {
        render_vehicle_scan_rows(&ui, &scan, None, &[], units);
    });
    assert_eq!(
        ui.get_vehicle_scan_status_key(),
        VehicleScanStatus::Interrupted
    );
    assert!(!ui.get_vehicle_scan_age_present());
    assert!(ui.get_scan_age_description().is_empty());
    assert_eq!(ui.get_vehicle_scan_rows().row_count(), 0);
    assert_eq!(state.borrow().submitted_requests, 8);
}
