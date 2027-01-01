use super::headless_window;
use crate::PreviewWindow;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, SharedString};

fn open(page: i32) -> PreviewWindow {
    let ui = headless_window();
    ui.invoke_prepare_visual_evidence(page, 1, false, false, false);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui
}

fn press(ui: &PreviewWindow, text: SharedString) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    slint::platform::update_timers_and_animations();
}

fn section_underline(ui: &PreviewWindow) -> usize {
    // Locate the active underline below the buttons, independently of
    // the height of the connection banner or the current scroll position.
    let snapshot = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap()
    };
    let before = snapshot();
    let ink = [0x16, 0x66, 0x75, 0xff];
    let width = before.width() as usize;
    let y = before
        .as_bytes()
        .chunks_exact(width * 4)
        .enumerate()
        .find_map(|(y, row)| {
            // A one-pixel hover border is not the selected underline.
            let next = before
                .as_bytes()
                .get((y + 1) * width * 4..(y + 2) * width * 4)?;
            row.as_chunks::<4>()
                .0
                .split(|p| *p != ink)
                .any(|run| run.len() >= 80)
                .then_some(y)
                .filter(|_| {
                    next.as_chunks::<4>()
                        .0
                        .split(|p| *p != ink)
                        .any(|run| run.len() >= 80)
                })
        })
        .expect("visible section underline");
    assert!(y > 20);
    y
}

fn assert_section(ui: &PreviewWindow, x: usize, y: usize) {
    slint::platform::update_timers_and_animations();
    let frame = ui.window().take_snapshot().unwrap();
    let width = frame.width() as usize;
    let ink = [0x16, 0x66, 0x75, 0xff];
    assert_eq!(
        frame.as_bytes().as_chunks::<4>().0[y * width + x],
        ink,
        "wrong destination at {x},{y}"
    );
}

fn jump(ui: &PreviewWindow, x: usize) {
    let y = section_underline(ui);
    let position = slint::LogicalPosition::new(x as f32, (y - 18) as f32);
    click(ui, position);
    assert_section(ui, x, y);
}

fn click(ui: &PreviewWindow, position: slint::LogicalPosition) {
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
    }
}

#[test]
fn recording_import_distinguishes_partial_invalid_and_recovered_files() {
    use crate::UiStatus;
    let ui = open(5);
    let pixels = |status| {
        ui.set_recording_status_key(status);
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        let count = |ink: [u8; 4]| {
            image
                .as_bytes()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|&&px| px == ink)
                .count()
        };
        (
            count([0xa4, 0x38, 0x38, 255]),
            count([0x87, 0x55, 0x1d, 255]),
        )
    };
    let normal = pixels(UiStatus::RecordingNotImported);
    for failure in [
        UiStatus::RecordingInvalid,
        UiStatus::RecordingReadFailed,
        UiStatus::RecordingFileTooLarge,
    ] {
        assert!(pixels(failure).0 > normal.0 + 50);
    }
    let partial = pixels(UiStatus::RecordingPartial);
    assert_eq!(partial.0, normal.0);
    assert!(partial.1 > normal.1 + 50);
    assert_eq!(pixels(UiStatus::RecordingImported), normal);
    ui.hide().unwrap();
}

#[test]
fn export_failures_are_distinct_from_cancellation_and_success() {
    use crate::ReportStatus;
    let ui = open(2);
    jump(&ui, 270);
    let count = |status| {
        ui.set_report_status(status);
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        image
            .as_bytes()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&px| px == [0xa4, 0x38, 0x38, 255])
            .count()
    };
    let base = count(ReportStatus::Idle);
    for status in [ReportStatus::Failed, ReportStatus::Unverified] {
        assert!(count(status) > base + 50);
        assert!(ui.get_readiness_export_feedback().is_empty());
    }
    for status in [ReportStatus::Cancelled, ReportStatus::Saved] {
        assert_eq!(count(status), base);
    }
    ui.hide().unwrap();
}

#[test]
fn catalogue_status_distinguishes_failure_context_and_recovery() {
    use crate::DtcLookupStatus;
    let ui = open(2);
    ui.set_dtc_reference_code("P0300".into());
    let count = |status, ink: [u8; 4]| {
        ui.set_dtc_lookup_status(status);
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        image
            .as_bytes()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&px| px == ink)
            .count()
    };
    let error = [0xa4, 0x38, 0x38, 255];
    let warning = [0x87, 0x55, 0x1d, 255];
    let base = count(DtcLookupStatus::Idle, error);
    let muted = count(DtcLookupStatus::Idle, warning);
    assert!(count(DtcLookupStatus::Unverified, error) > base + 50);
    assert!(count(DtcLookupStatus::Context, warning) > muted + 50);
    assert_eq!(count(DtcLookupStatus::Loading, error), base);
    ui.set_dtc_reference_description("Synthetic local entry".into());
    assert_eq!(count(DtcLookupStatus::Found, warning), muted);
    assert_eq!(count(DtcLookupStatus::Idle, error), base);
    ui.hide().unwrap();
}

#[test]
fn section_keys_preview_without_activating_or_losing_the_existing_draft() {
    let ui = open(2);
    ui.on_read_custom_pid(|_, _, _, _, _, _, _| panic!("navigation submitted a PID"));
    ui.on_read_readiness(|| panic!("navigation requested readiness"));
    jump(&ui, 91);
    press(&ui, "P".into());
    jump(&ui, 466);
    let y = section_underline(&ui);
    let frame = ui.window().take_snapshot().unwrap();
    let width = frame.width() as usize;
    let buttons = &frame.as_bytes().as_chunks::<4>().0[(y - 14) * width..(y - 13) * width];
    let active = &buttons[410..530];
    assert!(
        active
            .iter()
            .filter(|&&px| px == [0x25, 0x32, 0x3a, 255])
            .count()
            > 60
    );
    assert!(!buttons[35..150]
        .windows(30)
        .any(|run| run.iter().all(|&px| px == [0x25, 0x32, 0x3a, 255])));
    for key in [Key::Home, Key::RightArrow, Key::LeftArrow, Key::End] {
        press(&ui, key.into());
        assert_section(&ui, 466, y);
    }
    press(&ui, Key::Return.into());
    assert_section(&ui, 854, y);
    press(&ui, "R".into());
    assert_eq!(ui.get_custom_pid_name(), "R");
    assert_eq!(ui.get_dtc_search_input(), "P");
    jump(&ui, 466);
    press(&ui, Key::Home.into());
    press(&ui, Key::RightArrow.into());
    press(&ui, Key::LeftArrow.into());
    press(&ui, " ".into());
    assert_section(&ui, 91, y);
    ui.hide().unwrap();
}

#[test]
fn diagnostic_links_move_typing_between_the_lookup_and_the_custom_pid() {
    let ui = open(2);
    ui.on_read_custom_pid(|_, _, _, _, _, _, _| panic!("navigation must not submit a PID"));
    ui.on_read_readiness(|| panic!("navigation must not issue a readiness request"));
    jump(&ui, 91);
    press(&ui, "P".into());
    assert_eq!(ui.get_dtc_search_input(), "P");
    jump(&ui, 854);
    press(&ui, "R".into());
    assert_eq!(ui.get_custom_pid_name(), "R");
    assert_eq!(ui.get_dtc_search_input(), "P");
    jump(&ui, 466);
    press(&ui, "X".into());
    assert_eq!(ui.get_custom_pid_name(), "R");
    jump(&ui, 91);
    assert_eq!(ui.get_dtc_search_input(), "P");
    let edits = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let recorded = edits.clone();
    ui.on_edit_dtc_search(move |value| recorded.borrow_mut().push(value.to_string()));
    ui.invoke_clear_dtc_query();
    ui.invoke_clear_dtc_query();
    assert!(ui.get_dtc_search_input().is_empty());
    assert_eq!(&*edits.borrow(), &[""]);
    press(&ui, "U".into());
    assert_eq!(ui.get_dtc_search_input(), "U");
    assert_eq!(&*edits.borrow(), &["", "U"]);
    ui.hide().unwrap();
}

#[test]
fn holding_an_activation_key_sends_one_offline_lookup_per_press() {
    let ui = open(2);
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let calls = count.clone();
    ui.on_find_dtc(move || calls.set(calls.get() + 1));
    jump(&ui, 91);
    ui.set_dtc_search_input("P0300".into());
    press(&ui, Key::Tab.into());
    for (index, text) in [SharedString::from(Key::Return), SharedString::from(" ")]
        .into_iter()
        .enumerate()
    {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        for _ in 0..3 {
            ui.window()
                .dispatch_event(WindowEvent::KeyPressRepeated { text: text.clone() });
        }
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        assert_eq!(count.get(), index + 1);
    }
    ui.hide().unwrap();
}

#[test]
fn vehicle_links_never_type_in_the_manual_vin_after_leaving_it() {
    let ui = open(3);
    ui.on_probe_adapter(|| panic!("navigation must not start identification"));
    ui.on_read_vin(|| panic!("navigation must not read the VIN"));
    jump(&ui, 858);
    press(&ui, "A".into());
    assert_eq!(ui.get_offline_vin_input(), "A");
    for x in [589, 354, 96] {
        jump(&ui, x);
        press(&ui, "B".into());
        assert_eq!(ui.get_offline_vin_input(), "A");
        assert!(!ui.get_identify_after_connect());
        assert!(!ui.get_remember_capabilities());
    }
    ui.hide().unwrap();
}

#[test]
fn a_new_profile_keeps_the_migration_tab_until_the_user_moves_to_another_section() {
    let ui = open(6);
    ui.set_preferences_import_available(true);
    ui.set_unit_editable(true);
    ui.on_import_preferences(|| panic!("changing sections must not open the picker"));
    ui.on_save_units(|| panic!("changing sections must not commit the draft"));
    ui.invoke_focus_migration();
    ui.set_preference_summary(
        crate::imported_connection::synthetic_preferences()
            .unwrap()
            .summary(),
    );
    ui.set_preference_operation(crate::UiStatus::PreferencesImported);
    let y = section_underline(&ui);
    assert_section(&ui, 878, y);
    assert!(ui.get_migration_current());
    assert!(ui.get_migration_overflow() <= 1.);
    jump(&ui, 477);
    press(&ui, Key::End.into());
    assert_eq!(ui.get_speed_choice(), 2);
    assert!(!ui.get_migration_current());
    ui.window().set_size(slint::LogicalSize::new(1024., 768.));
    let y = section_underline(&ui);
    assert_section(&ui, 477, y);
    assert!(!ui.get_migration_current());
    assert!(ui.get_units_dirty());
    ui.hide().unwrap();
}

#[test]
fn settings_links_preserve_drafts_and_move_arrows_away_from_inactive_fields() {
    let ui = open(6);
    ui.set_unit_editable(true);
    ui.on_save_units(|| panic!("navigation must not save the draft"));
    ui.on_import_preferences(|| panic!("navigation must not open the picker"));
    jump(&ui, 477);
    assert_eq!(ui.get_speed_choice(), 0);
    press(&ui, Key::PageDown.into());
    assert_eq!(ui.get_speed_choice(), 2);
    press(&ui, Key::PageUp.into());
    assert_eq!(ui.get_speed_choice(), 0);
    press(&ui, Key::DownArrow.into());
    assert_eq!(ui.get_speed_choice(), 1);
    assert!(ui.get_units_dirty());
    jump(&ui, 852);
    press(&ui, Key::DownArrow.into());
    assert_eq!(ui.get_speed_choice(), 1);
    jump(&ui, 92);
    jump(&ui, 477);
    press(&ui, Key::End.into());
    assert_eq!(ui.get_speed_choice(), 2);
    ui.set_unit_editable(false);
    jump(&ui, 477);
    press(&ui, Key::PageUp.into());
    assert_eq!(ui.get_speed_choice(), 2);
    press(&ui, Key::Home.into());
    assert_eq!(ui.get_speed_choice(), 2);
    assert!(!ui.get_units_save_available());
    ui.hide().unwrap();
}

#[test]
fn vehicle_choices_expose_focus_and_ignore_modified_activation_in_both_themes() {
    let ui = open(3);
    ui.on_probe_adapter(|| panic!("changing preferences must not probe"));
    ui.on_read_vin(|| panic!("changing preferences must not identify a vehicle"));
    for (scheme, disabled, ink) in [
        (1, [0xe1, 0xe9, 0xed, 255], [0x16, 0x66, 0x75, 255]),
        (2, [0x26, 0x34, 0x3c, 255], [0x79, 0xca, 0xd2, 255]),
    ] {
        ui.invoke_prepare_visual_evidence(3, scheme, false, false, false);
        ui.set_identify_after_connect(false);
        ui.set_remember_capabilities(false);
        let snapshot = || {
            slint::platform::update_timers_and_animations();
            ui.window().take_snapshot().unwrap()
        };
        let first = snapshot();
        let stride = first.width() as usize * 4;
        let bottom = first
            .as_bytes()
            .chunks_exact(stride)
            .enumerate()
            .skip_while(|(_, row)| {
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| **p == disabled)
                    .count()
                    < 690
            })
            .take_while(|(_, row)| {
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| **p == disabled)
                    .count()
                    >= 690
            })
            .last()
            .map(|(y, _)| y)
            .expect("disabled identify button");
        click(&ui, slint::LogicalPosition::new(130., bottom as f32 + 20.));
        assert!(ui.get_identify_after_connect());
        ui.window().dispatch_event(WindowEvent::PointerExited);
        let focused = snapshot();
        let edges = focused
            .as_bytes()
            .chunks_exact(stride)
            .skip(bottom + 1)
            .take(40)
            .filter(|row| row.as_chunks::<4>().0.iter().filter(|p| **p == ink).count() > 690)
            .count();
        assert!(edges >= 4, "no two-pixel focus outline in scheme {scheme}");
        let fill = if scheme == 1 {
            [202, 231, 236, 255]
        } else {
            [33, 70, 79, 255]
        };
        let highlight = |image: &slint::SharedPixelBuffer<slint::Rgba8Pixel>| {
            image
                .as_bytes()
                .chunks_exact(stride)
                .skip(bottom + 1)
                .take(30)
                .flat_map(|row| row.as_chunks::<4>().0.iter())
                .filter(|pixel| **pixel == fill)
                .count()
        };
        assert!(
            highlight(&focused) > highlight(&first) + 6000,
            "missing row highlight"
        );
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        press(&ui, " ".into());
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        assert!(ui.get_identify_after_connect());
        press(&ui, " ".into());
        assert!(!ui.get_identify_after_connect());
        press(&ui, Key::Tab.into());
        press(&ui, Key::Return.into());
        assert!(ui.get_remember_capabilities());
        assert!(!ui.get_identify_after_connect());
    }
    ui.hide().unwrap();
}

#[test]
fn historical_filter_previews_real_rows_and_commits_only_on_acceptance() {
    use slint::{ModelRc, VecModel};
    let ui = open(2);
    crate::configure_measurements(&ui);
    ui.on_read_frame(|| panic!("changing the filter must never request a frame"));
    let labels = [
        "DTC",
        "PID 0x04",
        "PID 0x05",
        "PID 0x06",
        "PID 0x07",
        "RPM · PID 0x0C",
        "Velocidade · PID 0x0D",
        "Pressão · PID 0x0A",
        "Pressão · PID 0x0B",
    ];
    let model = |labels: &[&str]| {
        ModelRc::new(VecModel::from(
            labels
                .iter()
                .copied()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        ))
    };
    ui.set_native_frame_names(model(&labels));
    ui.set_frame_read_available(true);
    jump(&ui, 656);
    let key = |k: Key| press(&ui, k.into());
    let type_query = |query: &str| {
        for c in query.chars() {
            press(&ui, c.to_string().into());
        }
    };
    key(Key::Return);
    key(Key::DownArrow);
    assert_eq!(ui.get_native_frame_index(), 0, "preview changed the PID");
    key(Key::Escape);
    assert_eq!(ui.get_native_frame_index(), 0);
    key(Key::Return);
    let menu_height = || {
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        let mut edges = image
            .as_bytes()
            .chunks_exact(image.width() as usize * 4)
            .enumerate()
            .filter_map(|(y, row)| {
                let ink = row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|&&pixel| pixel == [0x16, 0x66, 0x75, 255])
                    .count();
                (ink > 875).then_some(y)
            });
        let top = edges.next().expect("top of the list");
        edges.next_back().expect("bottom of the list") - top
    };
    let full = menu_height();
    type_query("pressao");
    let filtered = menu_height();
    assert!(
        full > 300 && (150..=180).contains(&filtered),
        "unfiltered {full}, two results {filtered}"
    );
    key(Key::DownArrow);
    key(Key::Return);
    assert_eq!(ui.get_native_frame_index(), 8, "wrong original index");
    key(Key::Return);
    type_query("absent");
    let empty = menu_height();
    assert!((110..=135).contains(&empty), "empty result {empty}");
    key(Key::Return);
    assert_eq!(ui.get_native_frame_index(), 8);
    key(Key::Escape);
    key(Key::Return);
    type_query("0d vel");
    key(Key::Return);
    assert_eq!(ui.get_native_frame_index(), 6);
    let jump_result = |target| {
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        key(target);
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
    };
    key(Key::Return);
    type_query("pressao");
    jump_result(Key::End);
    assert_eq!(ui.get_native_frame_index(), 6);
    key(Key::Return);
    assert_eq!(ui.get_native_frame_index(), 8);
    key(Key::Return);
    type_query("pressao");
    jump_result(Key::End);
    jump_result(Key::Home);
    key(Key::Return);
    assert_eq!(ui.get_native_frame_index(), 7);
    key(Key::Return);
    type_query("0d vel");
    key(Key::Return);
    assert_eq!(ui.get_native_frame_index(), 6);
    // Replacing a model while browsing must not accept an obsolete row.
    key(Key::Return);
    type_query("rpm");
    ui.set_native_frame_names(model(&labels[0..7]));
    slint::platform::update_timers_and_animations();
    key(Key::Return);
    assert_eq!(ui.get_native_frame_index(), 6);
    key(Key::Escape);
    key(Key::Home);
    assert_eq!(ui.get_native_frame_index(), 0);
    ui.hide().unwrap();
}

#[test]
fn enabled_selectors_accept_keys_without_starting_a_read_or_reusing_a_stale_target() {
    let ui = open(2);
    ui.on_read_dtcs(|_| panic!("section navigation must not request DTCs"));
    ui.on_read_frame(|| panic!("section navigation must not request a frame"));
    ui.on_read_readiness(|| panic!("section navigation must not request readiness"));
    crate::vehicle_frame::refresh_choices(&ui);
    ui.set_dtc_read_available(true);
    ui.set_frame_read_available(true);
    ui.set_readiness_read_available(true);
    jump(&ui, 286);
    press(&ui, Key::DownArrow.into());
    assert_eq!(ui.get_dtc_selection(), 1);
    jump(&ui, 656);
    press(&ui, Key::DownArrow.into());
    assert_eq!(ui.get_native_frame_index(), 1);
    assert_eq!(ui.get_dtc_selection(), 1);
    jump(&ui, 466);
    // Re-activating a section that has only a command must be harmless.
    press(&ui, " ".into());
    press(&ui, Key::DownArrow.into());
    assert_eq!(ui.get_native_frame_index(), 1);
    ui.set_dtc_read_available(false);
    jump(&ui, 286);
    press(&ui, Key::Home.into());
    assert_eq!(ui.get_dtc_selection(), 1);
    ui.hide().unwrap();
}

#[test]
fn compact_unit_actions_follow_a_draft_across_sections_without_implicit_saves() {
    use crate::{UiLanguage, UnitStatus};
    let ui = open(6);
    ui.set_unit_editable(true);
    ui.set_unit_status(UnitStatus::Loaded);
    ui.on_save_units(|| panic!("changing sections or resetting must not write"));
    for language in [UiLanguage::English, UiLanguage::PortuguesePortugal] {
        crate::apply_ui_language(&ui, language).unwrap();
        for panels in [true, false] {
            ui.invoke_prepare_visual_evidence(6, 1, panels, panels, false);
            let visible = || {
                slint::platform::update_timers_and_animations();
                ui.window().take_snapshot().unwrap();
                assert!(ui.get_page_fits());
                assert!(
                    ui.get_unit_actions_visible(),
                    "{language:?}, panels={panels}, save overflow {} px",
                    ui.get_unit_save_overflow()
                );
            };
            visible();
            assert!(!ui.get_units_save_available());
            ui.set_speed_choice(2);
            ui.set_flow_rate_choice(1);
            ui.set_unit_status(UnitStatus::Failed);
            visible();
            assert!(ui.get_units_save_available());
            assert_eq!(ui.get_pending_unit_count(), 2);
            let failure = ui.get_unit_message();
            assert!(!failure.is_empty());
            if !panels {
                jump(&ui, 835);
                visible();
                jump(&ui, 460);
                visible();
            }
            assert_eq!(ui.get_unit_message(), failure);
            ui.invoke_discard_unit_changes();
            visible();
            assert_eq!(ui.get_pending_unit_count(), 0);
            assert!(!ui.get_units_save_available());
        }
    }
    ui.hide().unwrap();
}

#[test]
fn unit_edits_keep_the_same_section_when_a_recording_destination_appears_and_disappears() {
    let ui = open(6);
    ui.on_control_capture(|_| panic!("revealing a section must not change capture"));
    ui.on_save_units(|| panic!("changing sections must not commit a draft"));
    ui.set_unit_editable(true);
    jump(&ui, 477);
    press(&ui, Key::End.into());
    assert_eq!(ui.get_speed_choice(), 2);

    for (connected, x) in [(true, 589), (false, 477)] {
        ui.set_native_active(connected);
        slint::platform::update_timers_and_animations();
        let y = section_underline(&ui);
        assert_section(&ui, x, y);
        press(&ui, Key::Home.into());
        assert_eq!(ui.get_speed_choice(), 0);
        press(&ui, Key::End.into());
        assert_eq!(ui.get_speed_choice(), 2);
        assert!(!ui.get_capture_consent() && !ui.get_capture_confirm_discard());
        assert!(ui.get_units_dirty());
    }
    ui.hide().unwrap();
}

#[test]
fn recording_adds_a_destination_without_capturing_unit_edits_or_consent() {
    let ui = open(6);
    ui.on_control_capture(|_| panic!("navigation must not record, save or discard"));
    ui.on_save_units(|| panic!("navigation must not commit unit choices"));
    ui.set_native_active(true);
    ui.set_capture_start_available(true);
    ui.set_unit_editable(true);
    jump(&ui, 589);
    press(&ui, Key::End.into());
    assert_eq!(ui.get_speed_choice(), 2);
    jump(&ui, 94);
    press(&ui, " ".into());
    press(&ui, Key::Home.into());
    assert!(!ui.get_capture_consent());
    assert!(!ui.get_capture_confirm_discard());
    assert_eq!(ui.get_speed_choice(), 2);
    // The newly visible section changes the ordinal of Overview.
    jump(&ui, 334);
    assert!(ui.get_appearance_top() > 0. && ui.get_appearance_top() < 465.);
    press(&ui, Key::Tab.into());
    let initial = ui.get_language_index();
    let seen = std::rc::Rc::new(std::cell::Cell::new(None));
    let observed = seen.clone();
    ui.on_select_language(move |index| observed.set(Some(index)));
    press(&ui, Key::DownArrow.into());
    assert_eq!(seen.get(), Some(initial + 1));
    assert_eq!(ui.get_speed_choice(), 2);
    ui.hide().unwrap();
}

#[test]
fn console_sections_preserve_drafts_and_move_focus_without_sending_a_read() {
    let ui = open(7);
    ui.on_submit_console(|| panic!("section navigation must never issue a command"));
    ui.set_console_code("01".into());
    jump(&ui, 803);
    press(&ui, "A".into());
    assert_eq!(ui.get_console_code(), "01");
    jump(&ui, 480);
    press(&ui, Key::Return.into());
    assert_eq!(ui.get_console_code(), "01");
    jump(&ui, 118);
    press(&ui, Key::End.into());
    press(&ui, "0".into());
    assert_eq!(ui.get_console_code(), "010");
    ui.hide().unwrap();
}

#[test]
fn demo_sections_preserve_choices_without_requesting_another_sample() {
    let ui = open(4);
    ui.set_demo_active(true);
    ui.set_demo_available(true);
    ui.set_sample_available(true);
    ui.set_sensor_index(2);
    ui.set_dtc_service_index(1);
    ui.on_toggle_demo(|| panic!("section navigation changed the demo"));
    ui.on_request_sample(|| panic!("section navigation requested a sample"));
    jump(&ui, 805);
    press(&ui, Key::Return.into());
    jump(&ui, 480);
    jump(&ui, 125);
    assert_eq!(ui.get_sensor_index(), 2);
    assert_eq!(ui.get_dtc_service_index(), 1);
    ui.hide().unwrap();
}

#[test]
fn recorded_dtc_section_survives_the_insertion_and_removal_of_the_chart() {
    let ui = open(5);
    ui.set_recording_replay_available(true);
    ui.set_recording_replay_index(1);
    ui.set_recorded_dtc_selection(2);
    ui.on_read_next_recorded_response(|_| panic!("revealing a graph must not advance a PID"));
    ui.on_read_recorded_dtcs(|_| panic!("navigation must not advance DTCs"));
    jump(&ui, 585);
    use obdium::isotp::CanId;
    use obdium::live_data::LivePid;
    use obdium::replay::{
        RecordedLiveOutcome, RecordedLiveRead, RecordedLiveReply, RecordedLiveValue,
    };
    use obdium::scalar::{Scalar, Unit};

    let pid = LivePid::VehicleSpeed;
    let mut history = crate::recorded_trends::History::default();
    history
        .receive(
            pid,
            Ok(RecordedLiveRead {
                entry: 1,
                pid,
                outcome: RecordedLiveOutcome::Replies(vec![RecordedLiveReply {
                    source: Some(CanId::Standard(0x7E8)),
                    payload: vec![0x41, 0x0D, 42],
                    value: RecordedLiveValue::Measurement(Scalar {
                        value: 42.,
                        unit: Unit::KilometersPerHour,
                    }),
                }]),
            }),
        )
        .unwrap();
    let recorded = history.display(pid, Default::default());
    assert_eq!(slint::Model::row_count(&recorded.charts), 1);
    ui.set_recorded_history(recorded);
    let y = section_underline(&ui);
    assert_section(&ui, 670, y);
    let response = ui.get_recording_response_index();
    ui.set_recorded_history(Default::default());
    let y = section_underline(&ui);
    assert_section(&ui, 585, y);
    assert_eq!(ui.get_recording_response_index(), response);
    assert_eq!(ui.get_recorded_dtc_selection(), 2);
    ui.hide().unwrap();
}

#[test]
fn recording_sections_do_not_advance_the_file_or_change_the_selected_codes() {
    let ui = open(5);
    ui.set_recording_replay_available(true);
    ui.set_recording_replay_index(1);
    ui.set_recorded_dtc_selection(2);
    ui.on_read_next_recorded_response(|_| panic!("navigation advanced a PID"));
    ui.on_read_recorded_dtcs(|_| panic!("navigation advanced the DTC history"));
    ui.on_read_recorded_readiness(|| panic!("navigation advanced readiness"));
    jump(&ui, 820);
    press(&ui, Key::Return.into());
    jump(&ui, 585);
    jump(&ui, 355);
    jump(&ui, 110);
    assert_eq!(ui.get_recording_replay_index(), 1);
    assert_eq!(ui.get_recorded_dtc_selection(), 2);
    ui.hide().unwrap();
}

#[test]
fn catalogue_search_tracks_language_section_and_missing_values_without_another_lookup() {
    use crate::{CatalogueAttribute, CatalogueProblem, CatalogueRow};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(3);
    crate::configure_measurements(&ui);
    ui.on_lookup_catalogue(|| panic!("filtering must remain local"));
    crate::apply_ui_language(&ui, crate::UiLanguage::English).unwrap();
    ui.set_catalogue_rows(ModelRc::new(VecModel::from(vec![
        CatalogueRow {
            attribute: CatalogueAttribute::ModelYear,
            problem: CatalogueProblem::Ambiguous,
            raw: "hidden".into(),
            ..Default::default()
        },
        CatalogueRow {
            attribute: CatalogueAttribute::DisplacementLitres,
            section: 1,
            raw: "1.65".into(),
            decimal: true,
            ..Default::default()
        },
        CatalogueRow {
            attribute: CatalogueAttribute::Seats,
            raw: "0".into(),
            ..Default::default()
        },
    ])));
    slint::platform::update_timers_and_animations();
    let results = || ui.get_catalogue_results();
    assert_eq!(results().row_count(), 2);
    ui.set_catalogue_query("DISPLACEMENT 1.65".into());
    assert_eq!(results().row_count(), 1);
    assert_eq!(results().row_data(0).unwrap().section, 1);
    crate::apply_ui_language(&ui, crate::UiLanguage::PortuguesePortugal).unwrap();
    assert_eq!(results().row_count(), 0);
    ui.set_catalogue_query("cilindrada 1,65".into());
    assert_eq!(results().row_count(), 1);
    ui.set_catalogue_original(true);
    assert_eq!(results().row_count(), 0);
    ui.set_catalogue_query("hidden".into());
    assert_eq!(results().row_count(), 0);
    ui.set_catalogue_query("x".repeat(257).into());
    assert_eq!(results().row_count(), 0);
    ui.set_catalogue_query(Default::default());
    ui.set_catalogue_filter_index(1);
    assert_eq!(results().row_count(), 1);
    assert_eq!(results().row_data(0).unwrap().raw, "0");
    ui.hide().unwrap();
}

fn catalogue_review_window() -> PreviewWindow {
    let ui = open(3);
    crate::configure_measurements(&ui);
    crate::apply_ui_language(&ui, crate::UiLanguage::PortuguesePortugal).unwrap();
    ui.on_lookup_catalogue(|| panic!("local filters cannot start a second lookup"));
    ui.on_install_catalogue(|| panic!("review must never grant installation consent"));
    ui.set_offline_vin_input("DRAFT".into());
    crate::vin_view::catalogue::synthetic::populate(&ui, false);
    slint::platform::update_timers_and_animations();
    ui
}

#[test]
fn catalogue_review_finds_accented_fields_without_changing_their_value_or_status() {
    use crate::{CatalogueAttribute, CatalogueProblem};
    use slint::Model;
    let ui = catalogue_review_window();
    ui.set_catalogue_query("combustivel ALIMENTACAO".into());
    let found = ui.get_catalogue_results();
    assert_eq!(found.row_count(), 1);
    let row = found.row_data(0).unwrap();
    assert_eq!(row.attribute, CatalogueAttribute::FuelDelivery);
    assert_eq!(row.problem, CatalogueProblem::Missing);
    assert!(row.raw.is_empty());
    assert_eq!(
        ui.invoke_catalogue_field(row.attribute),
        "Alimentação de combustível"
    );
    ui.hide().unwrap();
}

#[test]
fn catalogue_review_lists_all_six_sections_without_a_dummy_query() {
    use slint::Model;
    let ui = catalogue_review_window();
    ui.set_catalogue_section(6);
    let rows = ui.get_catalogue_results();
    assert_eq!(rows.row_count(), 41);
    let mut groups = rows.iter().map(|row| row.section).collect::<Vec<_>>();
    groups.dedup();
    assert_eq!(groups, [0, 1, 2, 3, 4, 5]);
    ui.hide().unwrap();
}

#[test]
fn catalogue_review_keeps_each_problem_separate_and_counts_before_filtering() {
    use crate::{CatalogueAttribute, CatalogueProblem as Problem, CatalogueRow};
    use slint::{Model, ModelRc, VecModel};

    let ui = catalogue_review_window();
    let mut profile = ui.get_catalogue_rows().iter().collect::<Vec<_>>();
    for (attribute, problem) in [
        (CatalogueAttribute::SeatRows, Problem::Invalid),
        (CatalogueAttribute::Seats, Problem::Unsupported),
    ] {
        let row = profile
            .iter_mut()
            .find(|r| r.attribute == attribute)
            .unwrap();
        *row = CatalogueRow {
            attribute,
            problem,
            raw: "not-shown".into(),
            ..Default::default()
        };
    }
    ui.set_catalogue_rows(ModelRc::new(VecModel::from(profile)));
    slint::platform::update_timers_and_animations();
    ui.set_catalogue_section(6);
    for language in [
        crate::UiLanguage::English,
        crate::UiLanguage::PortuguesePortugal,
    ] {
        crate::apply_ui_language(&ui, language).unwrap();
        for (index, problem, expected) in [
            (1, Problem::None, 8),
            (3, Problem::Missing, 29),
            (4, Problem::Ambiguous, 1),
            (5, Problem::Invalid, 1),
            (6, Problem::Unsupported, 1),
            (7, Problem::Unavailable, 1),
        ] {
            ui.set_catalogue_filter_index(index);
            let view = ui.get_catalogue_review();
            assert_eq!((view.total, view.single, view.missing), (41, 8, 29));
            assert_eq!(
                (
                    view.invalid,
                    view.unsupported,
                    view.unavailable,
                    view.ambiguous
                ),
                (1, 1, 1, 1)
            );
            assert_eq!(view.rows.row_count(), expected);
            assert!(view.rows.iter().all(|row| row.problem == problem));
        }
        ui.set_catalogue_filter_index(2);
        let pending = ui.get_catalogue_results();
        assert_eq!(pending.row_count(), 33);
        assert!(pending.iter().all(|row| row.problem != Problem::None));
        ui.set_catalogue_query("not-shown".into());
        assert_eq!(ui.get_catalogue_review().total, 0);
        ui.set_catalogue_query(Default::default());
    }
    ui.hide().unwrap();
}

#[test]
fn catalogue_review_bounds_search_and_drops_stale_filters_with_the_profile() {
    use slint::Model;
    let ui = catalogue_review_window();
    ui.set_catalogue_filter_index(1);
    ui.set_catalogue_query((" ".repeat(254) + "S1").into());
    let found = ui.get_catalogue_review();
    assert!(found.searching && !found.query_rejected);
    assert_eq!(found.rows.row_count(), 1);
    ui.set_catalogue_query((" ".repeat(254) + "áx").into());
    let rejected = ui.get_catalogue_review();
    assert!(rejected.query_rejected);
    assert_eq!((rejected.total, rejected.rows.row_count()), (0, 0));
    crate::vin_view::catalogue::synthetic::populate(&ui, true);
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_catalogue_filter_index(), 0);
    assert!(ui.get_catalogue_query().is_empty());
    assert_eq!(ui.get_catalogue_results().row_count(), 0);
    assert!(!ui.get_catalogue_review().query_rejected);
    crate::vin_view::catalogue::synthetic::populate(&ui, false);
    slint::platform::update_timers_and_animations();
    let fresh = ui.get_catalogue_review();
    assert_eq!(
        (fresh.total, fresh.single, fresh.unavailable, fresh.missing),
        (6, 4, 1, 1)
    );
    ui.hide().unwrap();
}

#[test]
fn catalogue_review_scroll_to_end_marks_results_even_with_room_above_them() {
    let ui = catalogue_review_window();
    ui.set_visual_evidence_catalogue(true);
    let y = section_underline(&ui);
    ui.invoke_show_catalogue_evidence();
    assert_section(&ui, 880, y);
    assert!(ui.get_catalogue_panel_fits());
    jump(&ui, 680);
    jump(&ui, 880);
    ui.hide().unwrap();
}

#[test]
fn export_consent_keeps_the_results_section_after_cancellation_and_reopening() {
    use crate::{ProfileReview, ReportStatus};
    let ui = catalogue_review_window();
    ui.set_visual_evidence_catalogue(true);
    let y = section_underline(&ui);
    for status in [ReportStatus::Idle, ReportStatus::Cancelled] {
        ui.set_profile_save_status(status);
        jump(&ui, 680);
        ui.set_profile_save_status(ReportStatus::Idle);
        for review in [
            ProfileReview::WithoutVin,
            ProfileReview::Identified,
            ProfileReview::WithoutVin,
            ProfileReview::Closed,
        ] {
            ui.set_profile_review(review);
            assert_section(&ui, 880, y);
            assert!(ui.get_catalogue_panel_fits());
        }
    }
    ui.hide().unwrap();
}

#[test]
fn catalogue_review_shortcut_focuses_the_local_filter_instead_of_the_vin_draft() {
    let ui = catalogue_review_window();
    let draft = ui.get_offline_vin_input();
    jump(&ui, 880);
    press(&ui, "m".into());
    assert_eq!(ui.get_catalogue_query(), "m");
    assert_eq!(ui.get_offline_vin_input(), draft);
    ui.hide().unwrap();
}

#[test]
fn comparing_one_pid_keeps_unseen_blocks_distinct_and_never_queries_the_vehicle() {
    use obdium::pid_support::{Pid00Inventory, PidInventory};
    use slint::Model;
    let ui = open(3);
    crate::configure_measurements(&ui);
    crate::apply_ui_language(&ui, crate::UiLanguage::English).unwrap();
    ui.on_collect_pid_inventory(|| panic!("comparison must be local"));
    let probe = Pid00Inventory::from_offline_automatic_probe(
        "A6",
        "7E8 06 41 00 80 00 00 01\r7E9 06 41 00 00 00 00 00",
    )
    .unwrap();
    let mut inventory = PidInventory::new(probe);
    inventory.append_reply("7E8 06 41 20 80 00 00 00").unwrap();
    crate::pid_inventory::show_page(&ui, &inventory, 0);
    jump(&ui, 354);
    let verdict =
        |index| ui.invoke_inventory_verdict(ui.get_pid_inventory_rows().row_data(index).unwrap());
    assert_eq!(ui.get_inventory_codes().row_count(), 32);
    assert_eq!(ui.get_inventory_columns().row_count(), 31);
    // Hit the first mixed column using the supported segment, independent of font metrics.
    let map = ui.window().take_snapshot().unwrap();
    let (x, y) = map
        .as_bytes()
        .as_chunks::<{ 960 * 4 }>()
        .0
        .iter()
        .enumerate()
        .find_map(|(y, row)| {
            row.as_chunks::<4>()
                .0
                .windows(12)
                .position(|run| run.iter().all(|pixel| *pixel == [0x24, 0x61, 0x3d, 255]))
                .map(|x| (x + 6, y + 3))
        })
        .expect("visible PID comparison map");
    let position = slint::LogicalPosition::new(x as f32, y as f32);
    click(&ui, position);
    assert_eq!(ui.get_inventory_index(), 1);
    click(&ui, position);
    assert_eq!(ui.get_inventory_index(), 0);
    assert_eq!(ui.get_inventory_mixed().iter().collect::<Vec<_>>(), [1]);
    assert_eq!(
        ui.invoke_next_inventory_index(ui.get_inventory_mixed(), 1),
        1
    );
    assert_eq!(
        ui.invoke_inventory_counts(1),
        "PID 01 · Supported 1 · Unsupported 1 · Unknown 0"
    );
    assert_eq!(
        ui.invoke_inventory_counts(31),
        "PID 1F · Supported 0 · Unsupported 2 · Unknown 0"
    );
    ui.set_inventory_index(1);
    assert_eq!(verdict(0), "CAN 7E8 · PID 01 · Reported as supported");
    assert_eq!(verdict(1), "CAN 7E9 · PID 01 · Reported as unsupported");
    crate::pid_inventory::show_page(&ui, &inventory, 1);
    assert!(!ui.get_comparing_pid());
    crate::apply_ui_language(&ui, crate::UiLanguage::PortuguesePortugal).unwrap();
    ui.set_inventory_index(1);
    assert_eq!(ui.get_inventory_mixed().row_count(), 0);
    assert_eq!(ui.get_inventory_positive().row_count(), 1);
    assert_eq!(
        ui.invoke_inventory_counts(1),
        "PID 21 · Suportado 1 · Não suportado 0 · Desconhecido 1"
    );
    assert_eq!(verdict(0), "CAN 7E8 · PID 21 · Indicado como suportado");
    assert_eq!(
        verdict(1),
        "CAN 7E9 · PID 21 · Desconhecido · Bloco não observado"
    );
    slint::platform::update_timers_and_animations();
    let shot = ui.window().take_snapshot().unwrap();
    assert!(
        shot.as_bytes()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&pixel| pixel == [0x87, 0x55, 0x1d, 0xff])
            .count()
            > 25
    );
    ui.set_inventory_index(32);
    assert!(verdict(1).is_empty());
    crate::pid_inventory::render(&ui, &crate::DiagnosticSession::default());
    assert_eq!(ui.get_inventory_codes().row_count(), 0);
    assert_eq!(ui.get_inventory_columns().row_count(), 0);
    assert_eq!(ui.get_inventory_positive().row_count(), 0);
    assert!(ui.invoke_inventory_counts(1).is_empty());
    ui.hide().unwrap();
}

#[test]
fn readiness_focus_keeps_each_ecu_missing_reply_and_incomplete_monitor() {
    use crate::ReadinessDisplayKind as Kind;
    use obdium::pid_support::EcuSource;
    use obdium::readiness::{decode_can_readiness_transaction, ReadinessRead, ReadinessReadStatus};
    use slint::Model;
    let ui = open(2);
    crate::configure_measurements(&ui);
    let read = ReadinessRead {
        status: ReadinessReadStatus::Observed,
        replies: decode_can_readiness_transaction(
            "7E8 06 41 01 82 01 01 00\r7E9 06 41 01 00 11 00 00",
        )
        .unwrap(),
        missing_sources: vec![EcuSource::Can11(0x7EA)],
        unsupported_sources: vec![EcuSource::Can11(0x7EB)],
    };
    let now = std::time::Instant::now();
    crate::set_native_readiness_read(&ui, Some(&read), Some(now), now);
    crate::apply_ui_language(&ui, crate::UiLanguage::PortuguesePortugal).unwrap();
    ui.invoke_prepare_visual_evidence(2, 1, false, false, true);
    jump(&ui, 480);
    let full = ui.window().take_snapshot().unwrap();
    ui.set_native_readiness_reduced(true);
    slint::platform::update_timers_and_animations();
    let reduced = ui.window().take_snapshot().unwrap();
    // The amber edge for the missing ECU must be inside the compact
    // viewport after folding. The first reply also has its MIL on.
    let warnings = |shot: &[u8]| {
        shot.as_chunks::<4>()
            .0
            .iter()
            .filter(|&&px| px == [0x87, 0x55, 0x1d, 0xff])
            .count()
    };
    assert!(warnings(reduced.as_bytes()) > warnings(full.as_bytes()));
    ui.set_native_readiness_reduced(false);
    slint::platform::update_timers_and_animations();
    assert_eq!(
        warnings(ui.window().take_snapshot().unwrap().as_bytes()),
        warnings(full.as_bytes())
    );
    ui.set_native_readiness_reduced(true);
    assert!(!ui.get_recorded_readiness_reduced());
    let all = ui.get_native_readiness_rows();
    assert_eq!(all.row_count(), 26);
    let differing = ui.invoke_differing_monitors(all.clone());
    let pairs = differing.iter().collect::<Vec<_>>();
    assert!(!pairs.is_empty());
    assert_eq!(pairs.len() % 2, 0);
    for pair in pairs.as_chunks::<2>().0 {
        assert_eq!(pair[0].kind, Kind::Monitor);
        assert_eq!(pair[0].monitor, pair[1].monitor);
        assert_ne!(pair[0].source, pair[1].source);
        assert!(
            pair[0].availability != pair[1].availability
                || pair[0].completeness != pair[1].completeness
        );
    }
    let same = |mut other: crate::ReadinessResultRow| {
        other.source = "7EC".into();
        slint::ModelRc::new(slint::VecModel::from(vec![pairs[0].clone(), other]))
    };
    assert_eq!(
        ui.invoke_differing_monitors(same(pairs[0].clone()))
            .row_count(),
        0
    );
    let mut unknown = pairs[1].clone();
    unknown.monitor = crate::ReadinessMonitorName::Unknown;
    assert_eq!(ui.invoke_differing_monitors(same(unknown)).row_count(), 0);
    let sources = ui.invoke_readiness_sources(all.clone(), "All".into(), "Legacy".into());
    assert_eq!(sources.keys.row_count(), 3);
    for index in [1, 2] {
        let focused = ui.invoke_focus_readiness(all.clone(), index, sources.clone());
        let target = sources.keys.row_data(index as usize).unwrap();
        assert!(focused.row_count() < all.row_count());
        assert!(focused.iter().any(|r| r.can_hide && r.source == target));
        assert!(focused.iter().all(|r| !r.can_hide || r.source == target));
        assert_eq!(
            ui.invoke_readiness_attention(focused)
                .iter()
                .collect::<Vec<_>>(),
            ui.invoke_readiness_attention(all.clone())
                .iter()
                .collect::<Vec<_>>()
        );
    }
    for index in [0, -1, 3] {
        assert_eq!(
            ui.invoke_focus_readiness(all.clone(), index, sources.clone())
                .row_count(),
            26
        );
    }
    let visible = ui
        .invoke_readiness_attention(all)
        .iter()
        .collect::<Vec<_>>();
    assert_eq!(
        visible.iter().map(|r| r.kind).collect::<Vec<_>>(),
        [
            Kind::EcuSummary,
            Kind::EcuSummary,
            Kind::Monitor,
            Kind::NoReply,
            Kind::PidUnsupported
        ]
    );
    assert!(visible[0].mil_on);
    assert_eq!(visible[0].dtc_count, "2");
    assert_eq!(
        (
            visible[0].complete_count,
            visible[0].incomplete_count,
            visible[0].unsupported_count
        ),
        (2, 0, 9)
    );
    assert_eq!(
        (
            visible[1].complete_count,
            visible[1].incomplete_count,
            visible[1].unsupported_count
        ),
        (0, 1, 10)
    );
    assert_eq!(visible[2].source, "CAN 7E9");
    assert_eq!(
        visible[2].completeness,
        crate::ReadinessMonitorCompleteness::Incomplete
    );
    assert_eq!(visible[3].source, "CAN 7EA");
    assert_eq!(visible[4].source, "CAN 7EB");
    let mut uncertain = crate::diagnostic_view::readiness_display(&read).rows;
    uncertain[1].availability = obdium::readiness::MonitorAvailability::Unknown;
    uncertain[1].completeness = obdium::readiness::MonitorCompleteness::Unknown;
    let projected = crate::slint_readiness_rows(uncertain);
    assert_eq!(projected[0].unknown_count, 1);
    assert!(!projected[1].can_hide);
    assert_eq!(ui.get_native_readiness_rows().row_count(), 26);
    crate::set_native_readiness_read(&ui, None, None, now);
    slint::platform::update_timers_and_animations();
    assert!(!ui.get_native_readiness_reduced());
    assert_eq!(ui.get_native_readiness_rows().row_count(), 0);
    ui.hide().unwrap();
}

#[test]
fn dtc_focus_only_excludes_explicit_zero_replies() {
    use crate::{DtcResultKind as Kind, DtcResultRow};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(2);
    crate::configure_measurements(&ui);
    let rows = ModelRc::new(VecModel::from(vec![
        DtcResultRow {
            kind: Kind::ZeroCodes,
            ..Default::default()
        },
        DtcResultRow {
            kind: Kind::Codes,
            source: "CAN 7E9".into(),
            codes: "P0310".into(),
            lookup_codes: ModelRc::new(VecModel::from(vec!["P0310".into()])),
            omitted: "2".into(),
            continuation: false,
        },
        DtcResultRow {
            kind: Kind::NoReply,
            source: "CAN 7EA".into(),
            ..Default::default()
        },
        DtcResultRow {
            kind: Kind::NoValidatedReplies,
            ..Default::default()
        },
    ]));
    let counts = ui.invoke_dtc_breakdown(rows.clone());
    assert_eq!(
        (
            counts.reported,
            counts.zero,
            counts.missing,
            counts.unverified
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(counts.lookup_codes.row_count(), 1);
    assert_eq!(counts.lookup_codes.row_data(0).unwrap(), "P0310");
    assert_eq!(counts.attention.row_count(), 3);
    for index in 0..3 {
        assert_eq!(counts.attention.row_data(index), rows.row_data(index + 1));
    }
    assert_eq!(rows.row_count(), 4);
    ui.set_native_dtc_rows(rows.clone());
    ui.set_recorded_dtc_rows(rows.clone());
    ui.set_dtc_rows(rows);
    crate::apply_ui_language(&ui, crate::UiLanguage::English).unwrap();
    assert_eq!(
        ui.get_native_dtc_row_zero(),
        "Unknown source: Zero codes reported"
    );
    assert_eq!(ui.get_recorded_dtc_first(), ui.get_native_dtc_row_zero());
    assert_eq!(ui.get_dtc_row_zero(), ui.get_native_dtc_row_zero());
    crate::apply_ui_language(&ui, crate::UiLanguage::PortuguesePortugal).unwrap();
    assert!(ui
        .get_native_dtc_row_zero()
        .starts_with("Origem desconhecida"));
    ui.hide().unwrap();
}

#[test]
fn compact_readings_keep_zero_and_never_hide_negative_or_unattributed_bytes() {
    use crate::{LiveResultKind, LiveResultRow, RecordedFrame, ReplayKind, ReplayRow};
    let ui = open(2);
    crate::configure_measurements(&ui);
    let reading = LiveResultRow {
        kind: LiveResultKind::Value,
        source: "CAN 7E8".into(),
        value: "0".into(),
        unit: "km/h".into(),
        payload: "41 0D 00".into(),
    };
    assert_eq!(
        ui.invoke_displayed_reading(reading.clone(), true),
        "CAN 7E8: 0 km/h"
    );
    assert!(ui
        .invoke_displayed_reading(reading, false)
        .contains("41 0D 00"));
    let mut replay = ReplayRow {
        kind: ReplayKind::Negative,
        nrc: "22".into(),
        payload: "7F 01 22".into(),
        sample: RecordedFrame {
            entry: "4".into(),
            source: "CAN 7E9".into(),
            ..Default::default()
        },
    };
    assert!(ui
        .invoke_displayed_replay(replay.clone(), true)
        .contains("7F 01 22"));
    replay.kind = ReplayKind::Measurement;
    replay.payload = "41 0D 00".into();
    replay.sample.value = "0".into();
    replay.sample.unit = "km/h".into();
    assert!(!ui
        .invoke_displayed_replay(replay.clone(), true)
        .contains("41 0D 00"));
    replay.sample.source = "".into();
    assert!(ui
        .invoke_displayed_replay(replay, true)
        .contains("41 0D 00"));
    ui.hide().unwrap();
}

#[test]
fn scan_categories_retain_general_results_and_only_matching_source_headings() {
    use crate::{OemRow, OemRowKind as Kind};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(3);
    crate::configure_measurements(&ui);
    let row = |kind, label: &str| OemRow {
        kind,
        label: label.into(),
        ..Default::default()
    };
    ui.set_vehicle_scan_rows(ModelRc::new(VecModel::from(vec![
        row(Kind::ConflictingVin, "general"),
        row(Kind::EcuHeading, "7E8"),
        row(Kind::NoValue, "A"),
        row(Kind::WarningLampOn, "B"),
        row(Kind::EcuHeading, "7E9"),
        row(Kind::InvalidMeasurement, "C"),
        row(Kind::ReadinessUnsupported, "D"),
        row(Kind::DtcNoReply, "E"),
    ])));
    slint::platform::update_timers_and_animations();
    ui.set_scan_attention(true);
    slint::platform::update_timers_and_animations();
    let labels = || {
        ui.get_visible_scan_rows()
            .iter()
            .map(|r| r.label.to_string())
            .collect::<Vec<_>>()
    };
    ui.set_scan_category(3);
    assert_eq!(labels(), ["general", "7E8", "A", "7E9", "E"]);
    let review = ui.get_scan_review();
    assert_eq!(
        (
            review.alerts,
            review.conflicts,
            review.ecu_alerts,
            review.matched
        ),
        (6, 2, 5, 2)
    );
    assert_eq!(
        (
            review.invalid,
            review.diagnostic,
            review.missing,
            review.other
        ),
        (1, 1, 2, 1)
    );
    ui.set_scan_category(2);
    assert_eq!(labels(), ["general", "7E8", "B"]);
    ui.set_scan_category(1);
    assert_eq!(labels(), ["general", "7E9", "C"]);
    ui.set_scan_category(4);
    assert_eq!(labels(), ["general", "7E9", "D"]);
    ui.set_scan_source_index(1);
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_scan_category(), 0);
    ui.set_scan_attention(true);
    slint::platform::update_timers_and_animations();
    ui.set_scan_category(1);
    assert_eq!(labels(), ["general"]);
    assert_eq!(ui.get_scan_review().matched, 0);
    ui.hide().unwrap();
}

#[test]
fn scan_selection_preserves_general_evidence_and_resets_on_replacement() {
    use crate::{OemRow, OemRowKind as Kind};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(3);
    crate::configure_measurements(&ui);
    let row = |kind, label: &str| OemRow {
        kind,
        label: label.into(),
        ..Default::default()
    };
    ui.set_vehicle_scan_rows(ModelRc::new(VecModel::from(vec![
        row(Kind::ConflictingVin, "general"),
        row(Kind::EcuHeading, "7E8"),
        row(Kind::Value, "A"),
        row(Kind::EcuHeading, "7E9"),
        row(Kind::NoValue, "B"),
    ])));
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_scan_choices().keys.row_count(), 3);
    assert_eq!(ui.get_scan_review().alerts, 2);
    assert_eq!(ui.get_scan_review().conflicts, 1);
    let mut codes = row(Kind::TroubleCodes, "7E8");
    assert!(!ui.invoke_scan_alert(codes.clone()));
    codes.value = "P0100".into();
    assert!(ui.invoke_scan_alert(codes));
    assert!(ui.invoke_scan_alert(row(Kind::ReadinessUnsupported, "7E8")));
    let mut lamp = row(Kind::WarningLampOff, "7E9");
    lamp.value = "0".into();
    assert!(!ui.invoke_scan_alert(lamp.clone()));
    lamp.value = "1".into();
    assert!(ui.invoke_scan_alert(lamp));
    ui.set_scan_attention(true);
    assert_eq!(
        ui.get_visible_scan_rows()
            .iter()
            .map(|r| r.label.to_string())
            .collect::<Vec<_>>(),
        ["general", "7E9", "B"]
    );
    ui.set_scan_source_index(2);
    slint::platform::update_timers_and_animations();
    assert!(!ui.get_scan_attention());
    assert_eq!(
        ui.get_visible_scan_rows()
            .iter()
            .map(|r| r.label.to_string())
            .collect::<Vec<_>>(),
        ["general", "7E9", "B"]
    );
    for kind in [
        Kind::ConflictingVin,
        Kind::InvalidSoftware,
        Kind::ConflictingSoftware,
        Kind::InvalidMeasurement,
    ] {
        assert!(ui.invoke_oem_invalid(kind));
        assert!(ui.invoke_oem_caution(kind));
    }
    assert!(ui.invoke_oem_caution(Kind::NoValue));
    assert!(!ui.invoke_oem_caution(Kind::Value));
    ui.set_vehicle_scan_rows(ModelRc::new(VecModel::from(vec![row(
        Kind::EcuHeading,
        "7EA",
    )])));
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_scan_source_index(), 0);
    assert_eq!(ui.get_visible_scan_rows().row_count(), 1);
    ui.hide().unwrap();
}

#[test]
fn capability_filter_keeps_protocol_warnings_and_separates_uncertain_scales() {
    use crate::{
        CapabilityDetailKind as Kind, CapabilityDetailRow, CapabilitySupportStatus as Status,
    };
    use slint::{Model, ModelRc, VecModel};
    let ui = open(3);
    crate::configure_measurements(&ui);
    let mut rows = vec![CapabilityDetailRow {
        kind: Kind::UnsupportedProtocol,
        ..Default::default()
    }];
    let statuses = [
        Status::Supported,
        Status::Unsupported,
        Status::Unknown,
        Status::ScaleUnverified,
    ];
    rows.extend(statuses.map(|status| CapabilityDetailRow {
        kind: Kind::EcuSupport,
        status,
        ..Default::default()
    }));
    let rows = ModelRc::new(VecModel::from(rows));
    for (i, status) in statuses.into_iter().enumerate() {
        let view = ui.invoke_filter_capabilities(rows.clone(), i as i32 + 1);
        assert_eq!(
            (
                view.supported,
                view.unsupported,
                view.unknown,
                view.unverified
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(view.rows.row_count(), 2);
        assert_eq!(
            view.rows.row_data(0).unwrap().kind,
            Kind::UnsupportedProtocol
        );
        assert_eq!(view.rows.row_data(1).unwrap().status, status);
    }
    assert_eq!(
        ui.invoke_filter_capabilities(rows.clone(), 0)
            .rows
            .row_count(),
        5
    );
    let detail = |source: &str, status| CapabilityDetailRow {
        source: source.into(),
        kind: Kind::EcuSupport,
        pid: crate::CapabilityPidName::VehicleSpeed,
        status,
        ..Default::default()
    };
    let compare = |items: Vec<CapabilityDetailRow>| {
        ui.invoke_filter_capabilities(ModelRc::new(VecModel::from(items)), 5)
    };
    let first = detail("7E8", Status::Supported);
    let same = detail("7E9", Status::Supported);
    let unknown = detail("7EA", Status::Unknown);
    let mut other = detail("7EB", Status::Unsupported);
    other.pid = crate::CapabilityPidName::EngineSpeed;
    let input = vec![
        rows.row_data(0).unwrap(),
        first.clone(),
        other,
        same,
        unknown,
    ];
    let compared = compare(input);
    assert_eq!(
        (compared.supported, compared.unsupported, compared.unknown),
        (2, 1, 1)
    );
    assert_eq!(compared.rows.row_count(), 4);
    assert_eq!(
        compared.rows.row_data(0).unwrap().kind,
        Kind::UnsupportedProtocol
    );
    assert_eq!(compared.rows.row_data(3).unwrap().source, "7EA");
    assert_eq!(
        compare(vec![
            first.clone(),
            detail("7E8", Status::Unknown),
            detail("", Status::Unknown)
        ])
        .rows
        .row_count(),
        0
    );
    assert_eq!(
        compare(vec![first, detail("7E9", Status::Supported)])
            .rows
            .row_count(),
        0
    );
    // Each status owns one quarter of the track. Changing the viewport
    // switches between a single stacked strip and four labelled columns.
    ui.set_native_capability_rows(rows);
    for (compact, x) in [(false, 360), (true, 530)] {
        ui.invoke_prepare_visual_evidence(3, 1, compact, false, false);
        jump(&ui, x);
        let frame = ui.window().take_snapshot().unwrap();
        let colors = [
            [0x16, 0x66, 0x75, 255],
            [0x25, 0x32, 0x3a, 255],
            [0x87, 0x55, 0x1d, 255],
            [0xa4, 0x38, 0x38, 255],
        ];
        let span = frame
            .as_bytes()
            .chunks_exact(frame.width() as usize * 4)
            .find_map(|line| {
                let pixels = line.as_chunks::<4>().0;
                let lengths = colors.map(|color| {
                    pixels
                        .split(|p| *p != color)
                        .map(|s| s.len())
                        .max()
                        .unwrap_or_default()
                });
                lengths.iter().all(|n| *n > 25).then_some(lengths)
            })
            .expect("visible capability status tracks");
        assert!(span.iter().max().unwrap() - span.iter().min().unwrap() <= 2);
        assert_eq!(span[0] > 100, compact);
        // The four legend swatches are independent of the width of each track.
        for color in colors {
            let square_rows = frame
                .as_bytes()
                .chunks_exact(frame.width() as usize * 4)
                .filter(|line| {
                    line.as_chunks::<4>()
                        .0
                        .split(|p| *p != color)
                        .any(|run| run.len() == 10)
                })
                .count();
            assert!(
                square_rows >= 10,
                "missing status key {color:?} in compact={compact}"
            );
        }
    }
    ui.hide().unwrap();
}

#[test]
fn recorded_pages_keep_warning_bytes_and_reset_after_filtering() {
    use crate::{RecordedFrame, ReplayKind, ReplayRow};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(5);
    crate::configure_measurements(&ui);
    ui.on_read_next_recorded_response(|_| panic!("search advanced the recording"));
    ui.set_recording_replay_available(true);
    ui.set_recording_replay_index(1);
    ui.set_recording_response_index(1);
    let rows = (0..19)
        .map(|i| ReplayRow {
            sample: RecordedFrame {
                entry: "23".into(),
                source: "7E8".into(),
                ..Default::default()
            },
            kind: if i % 2 == 0 {
                ReplayKind::Negative
            } else {
                ReplayKind::Measurement
            },
            nrc: format!("{i:02X}").into(),
            payload: format!("7F 01 {i:02X}").into(),
        })
        .collect::<Vec<_>>();
    ui.set_recording_replay_rows(ModelRc::new(VecModel::from(rows)));
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_replay_pages(), 3);
    ui.set_replay_page(2);
    assert_eq!(ui.get_visible_replay().row_count(), 3);
    assert_eq!(
        ui.get_visible_replay().row_data(2).unwrap().payload,
        "7F 01 12"
    );
    ui.set_replay_warnings_only(true);
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_replay_page(), 0);
    assert_eq!(ui.get_replay_pages(), 2);
    assert_eq!(ui.get_visible_replay().row_count(), 8);
    ui.set_replay_page(1);
    assert_eq!(
        ui.get_visible_replay().row_data(0).unwrap().payload,
        "7F 01 10"
    );
    for query in ["7f0110", "0x7F 01 10", "01 10"] {
        ui.set_replay_query(query.into());
        slint::platform::update_timers_and_animations();
        assert_eq!(ui.get_replay_page(), 0);
        assert_eq!(ui.get_visible_replay().row_count(), 1);
        assert_eq!(
            ui.get_visible_replay().row_data(0).unwrap().payload,
            "7F 01 10"
        );
    }
    ui.set_replay_prefix(true);
    assert_eq!(ui.get_visible_replay().row_count(), 0);
    ui.set_replay_query("7F01".into());
    assert_eq!(ui.get_filtered_replay().row_count(), 10);
    let hit = ui.invoke_replay_match("01 AA AA AA".into(), "0xaaaa".into(), false);
    assert_eq!((hit.first, hit.last, hit.count), (2, 3, 2));
    assert_eq!(hit.pattern, "AA AA");
    assert_eq!(
        ui.invoke_replay_match("01 AA AA AA".into(), "AAAA".into(), true)
            .count,
        0
    );
    ui.set_replay_query("".into());
    slint::platform::update_timers_and_animations();
    assert!(!ui.get_replay_prefix());
    for query in ["F 01", "ZZ", "7F 01 10 00 01", &" ".repeat(33)] {
        assert!(!ui.invoke_valid_replay_query(query.into()));
        ui.set_replay_query(query.into());
        assert_eq!(ui.get_visible_replay().row_count(), 0);
    }
    ui.set_replay_query("7F 01 11".into());
    assert_eq!(ui.get_visible_replay().row_count(), 0);
    ui.set_replay_warnings_only(false);
    assert_eq!(ui.get_visible_replay().row_count(), 1);
    ui.set_recording_replay_rows(ModelRc::default());
    slint::platform::update_timers_and_animations();
    assert!(ui.get_replay_query().is_empty());
    assert_eq!(ui.get_replay_page(), 0);
    assert_eq!(ui.get_visible_replay().row_count(), 0);
    ui.hide().unwrap();
}

#[test]
fn replay_filters_preserve_unattributed_responses_and_negative_bytes() {
    use crate::{RecordedFrame, ReplayKind as Kind, ReplayRow};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(5);
    crate::configure_measurements(&ui);
    let row = |kind, source: &str, payload: &str| ReplayRow {
        kind,
        payload: payload.into(),
        sample: RecordedFrame {
            source: source.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    ui.set_recording_replay_rows(ModelRc::new(VecModel::from(vec![
        row(Kind::Measurement, "7E8", "00"),
        row(Kind::Measurement, "7E9", "01"),
        row(Kind::Negative, "7E9", "7F 01 22"),
        row(Kind::Measurement, "", "02"),
        row(Kind::NoData, "", ""),
    ])));
    slint::platform::update_timers_and_animations();
    ui.set_replay_source_index(2);
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_sourced_replay().row_count(), 4);
    assert_eq!(
        ui.get_replay_totals().iter().collect::<Vec<_>>(),
        [1, 1, 0, 1, 0, 1]
    );
    ui.set_replay_warnings_only(true);
    let warnings = ui.get_visible_replay();
    assert_eq!(warnings.row_count(), 3);
    assert!(ui
        .invoke_displayed_replay(warnings.row_data(0).unwrap(), true)
        .contains("7F 01 22"));
    assert_eq!(warnings.row_data(1).unwrap().payload, "02");
    assert_eq!(warnings.row_data(2).unwrap().kind, Kind::NoData);
    slint::platform::update_timers_and_animations();
    ui.set_replay_category(1);
    assert_eq!(ui.get_visible_replay().row_count(), 1);
    assert_eq!(
        ui.get_visible_replay().row_data(0).unwrap().payload,
        "7F 01 22"
    );
    ui.set_replay_category(2);
    assert_eq!(ui.get_visible_replay().row_count(), 0);
    assert_eq!(
        ui.get_replay_totals().iter().collect::<Vec<_>>(),
        [1, 1, 0, 1, 0, 1]
    );
    ui.set_replay_category(5);
    assert_eq!(ui.get_visible_replay().row_data(0).unwrap().payload, "02");
    ui.set_recording_replay_rows(ModelRc::new(VecModel::from(vec![
        row(Kind::ResponsePending, "7E8", "7F 01 78"),
        row(Kind::ScaleRequired, "7E8", "01"),
        row(Kind::Empty, "", ""),
        row(Kind::NoData, "", ""),
    ])));
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_replay_category(), 0);
    assert_eq!(ui.get_visible_replay().row_count(), 4);
    assert_eq!(
        ui.get_replay_totals().iter().collect::<Vec<_>>(),
        [0, 0, 1, 2, 1, 0]
    );
    ui.set_replay_category(2);
    assert_eq!(
        ui.get_visible_replay().row_data(0).unwrap().payload,
        "7F 01 78"
    );
    ui.set_replay_category(3);
    assert_eq!(ui.get_visible_replay().row_count(), 2);
    ui.set_replay_category(4);
    assert_eq!(
        ui.get_visible_replay().row_data(0).unwrap().kind,
        Kind::ScaleRequired
    );
    ui.set_recording_replay_rows(ModelRc::new(VecModel::from(vec![row(
        Kind::Measurement,
        "7EA",
        "00",
    )])));
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_replay_source_index(), 0);
    assert!(!ui.get_replay_warnings_only());
    assert_eq!(ui.get_visible_replay().row_data(0).unwrap().payload, "00");
    ui.hide().unwrap();
}

#[test]
fn dtc_source_filter_counts_replies_once_and_keeps_missing_sources() {
    use crate::{DtcResultKind as Kind, DtcResultRow};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(2);
    crate::configure_measurements(&ui);
    let row = |source: &str, kind, continuation| DtcResultRow {
        source: source.into(),
        kind,
        continuation,
        ..Default::default()
    };
    let rows = ModelRc::new(VecModel::from(vec![
        DtcResultRow {
            lookup_codes: ModelRc::new(VecModel::from(vec!["P0310".into()])),
            ..row("7E8", Kind::Codes, false)
        },
        DtcResultRow {
            lookup_codes: ModelRc::new(VecModel::from(vec![
                "P0310".into(),
                "P0300".into(),
                "invalid".into(),
            ])),
            ..row("7E8", Kind::Codes, true)
        },
        row("7E9", Kind::ZeroCodes, false),
        row("7EA", Kind::NoReply, false),
    ]));
    let choices = ui.invoke_dtc_sources(rows.clone(), "All".into(), "Legacy".into());
    assert_eq!(choices.keys.row_count(), 3);
    let counts = ui.invoke_dtc_breakdown(rows.clone());
    assert_eq!((counts.reported, counts.zero, counts.missing), (1, 1, 1));
    assert_eq!(
        counts
            .lookup_codes
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>(),
        ["P0300", "P0310"]
    );
    let sources = |rows, code: &str| ui.invoke_dtc_reporters(rows, code.into(), "Legacy".into());
    assert_eq!(sources(rows.clone(), "P0310"), "7E8");
    assert_eq!(sources(rows.clone(), "P0300"), "7E8");
    assert!(sources(rows.clone(), "invalid").is_empty());
    assert!(sources(rows.clone(), "P0301").is_empty());
    let mut extra = rows.iter().collect::<Vec<_>>();
    for kind in [
        Kind::Codes,
        Kind::NoReply,
        Kind::ZeroCodes,
        Kind::NoValidatedReplies,
    ] {
        extra.push(DtcResultRow {
            lookup_codes: ModelRc::new(VecModel::from(vec!["P0310".into()])),
            ..row(if kind == Kind::Codes { "7EB" } else { "7EC" }, kind, false)
        });
    }
    assert_eq!(counts.shared_codes.row_count(), 0);
    extra.push(DtcResultRow {
        lookup_codes: ModelRc::new(VecModel::from(vec!["P0300".into()])),
        ..row("", Kind::Codes, false)
    });
    let shared = ui.invoke_dtc_breakdown(ModelRc::new(VecModel::from(extra.clone())));
    assert_eq!(shared.shared_codes.iter().collect::<Vec<_>>(), ["P0310"]);
    assert_eq!((shared.missing, shared.unverified, shared.zero), (2, 1, 2));
    assert_eq!(
        sources(ModelRc::new(VecModel::from(extra)), "P0310"),
        "7E8 · 7EB"
    );
    // P0300 appears only in the continuation. Keep the entire reply.
    let focused = ui.invoke_focus_dtc(rows.clone(), "P0300".into());
    assert_eq!(
        focused
            .iter()
            .map(|r| r.source.to_string())
            .collect::<Vec<_>>(),
        ["7E8", "7E8", "7EA"]
    );
    assert_eq!(
        ui.invoke_focus_dtc(rows.clone(), "invalid".into())
            .row_count(),
        4
    );
    assert_eq!(
        ui.invoke_focus_dtc(rows.clone(), "P0301".into())
            .row_count(),
        4
    );
    let codes = ui.invoke_select_dtc(rows.clone(), 1, choices.clone());
    assert_eq!(codes.row_count(), 3);
    assert!(codes.row_data(1).unwrap().continuation);
    assert_eq!(codes.row_data(2).unwrap().source, "7EA");
    let zero = ui.invoke_select_dtc(rows, 2, choices);
    assert!(sources(zero.clone(), "P0310").is_empty());
    let counts = ui.invoke_dtc_breakdown(zero);
    assert_eq!(counts.lookup_codes.row_count(), 0);
    assert_eq!((counts.reported, counts.zero, counts.missing), (0, 1, 1));
    assert_eq!(counts.attention.row_data(0).unwrap().source, "7EA");
    ui.hide().unwrap();
}

#[test]
fn offline_oem_filter_keeps_source_boundaries_and_report_warnings() {
    use crate::{oem_profiles::row, OemRowKind as Kind};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(5);
    crate::configure_measurements(&ui);
    ui.set_oem_rows(ModelRc::new(VecModel::from(vec![
        row(Kind::Selected, "CAN 7E8", "Demo"),
        row(Kind::Value, "RPM", "0"),
        row(Kind::UnverifiedValue, "CAN 7E9", "1"),
        row(Kind::NotFound, "CAN 7E9", ""),
        row(Kind::NotDecoded, "DID 0101", ""),
        row(Kind::Unreadable, "", "2"),
        row(Kind::Truncated, "", ""),
    ])));
    slint::platform::update_timers_and_animations();
    ui.set_recording_replay_available(true);
    jump(&ui, 848);
    assert_eq!(ui.get_oem_choices().keys.row_count(), 3);
    let kinds = || {
        ui.get_visible_oem()
            .iter()
            .map(|r| r.kind)
            .collect::<Vec<_>>()
    };
    ui.set_oem_source_index(1);
    slint::platform::update_timers_and_animations();
    assert_eq!(
        kinds(),
        [
            Kind::Selected,
            Kind::Value,
            Kind::UnverifiedValue,
            Kind::Unreadable,
            Kind::Truncated
        ]
    );
    ui.set_oem_query("  rpm ".into());
    assert_eq!(
        kinds(),
        [
            Kind::Selected,
            Kind::Value,
            Kind::Unreadable,
            Kind::Truncated
        ]
    );
    assert_eq!(ui.get_oem_search().matches, 1);
    ui.set_oem_attention(true);
    assert_eq!(ui.get_oem_search().matches, 0);
    assert_eq!(kinds(), [Kind::Selected, Kind::Unreadable, Kind::Truncated]);
    ui.set_oem_query("can 7e9".into());
    assert_eq!(
        kinds(),
        [
            Kind::Selected,
            Kind::UnverifiedValue,
            Kind::Unreadable,
            Kind::Truncated
        ]
    );
    ui.set_oem_source_index(2);
    slint::platform::update_timers_and_animations();
    assert!(ui.get_oem_query().is_empty());
    assert!(!ui.get_oem_attention());
    assert!(ui.invoke_oem_caution(Kind::NotFound));
    assert_eq!(
        kinds(),
        [
            Kind::NotFound,
            Kind::NotDecoded,
            Kind::Unreadable,
            Kind::Truncated
        ]
    );
    ui.set_oem_source_index(99);
    assert_eq!(kinds().len(), 7);
    ui.hide().unwrap();
}

#[test]
fn mode06_filters_preserve_repeated_tests_and_uncertain_support() {
    use crate::{LimitPosition as Limit, MonitorKind, MonitorRow, MonitorSupport as Support};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(5);
    crate::configure_measurements(&ui);
    let row = |source: &str, relation, support| MonitorRow {
        source: source.into(),
        relation,
        support,
        kind: MonitorKind::Raw,
        tid: "01".into(),
        ..Default::default()
    };
    ui.set_monitor_rows(ModelRc::new(VecModel::from(vec![
        row("7E8", Limit::Within, Support::Advertised),
        row("7E8", Limit::Above, Support::Advertised),
        row("7E8", Limit::Within, Support::PageMissing),
        row("7E9", Limit::Below, Support::Advertised),
        MonitorRow {
            source: "7E9".into(),
            kind: MonitorKind::NoData,
            ..Default::default()
        },
    ])));
    slint::platform::update_timers_and_animations();
    ui.set_recording_replay_available(true);
    ui.window().set_size(slint::LogicalSize::new(1024., 768.));
    jump(&ui, 930);
    slint::platform::update_timers_and_animations();
    // Find the two-of-five teal bar, independent of translated form heights.
    let shot = ui.window().take_snapshot().unwrap();
    let y = shot
        .as_bytes()
        .chunks_exact(shot.width() as usize * 4)
        .position(|line| {
            line[260 * 4..450 * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0x16, 0x66, 0x75, 0xff])
        })
        .expect("visible within-limits bar");
    click(&ui, slint::LogicalPosition::new(300., y as f32 + 5.));
    assert_eq!(ui.get_limit_selection(), 2);
    assert_eq!(ui.get_visible_monitor().row_count(), 2);
    press(&ui, Key::Return.into());
    assert_eq!(ui.get_limit_selection(), 0);
    let totals = ui.get_limit_counts();
    assert_eq!(
        (
            totals.below,
            totals.within,
            totals.above,
            totals.unavailable
        ),
        (1, 2, 1, 1)
    );
    ui.set_monitor_source_index(1);
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_selected_monitor().row_count(), 3);
    ui.set_monitor_attention_only(true);
    let visible = ui.get_visible_monitor();
    assert_eq!(visible.row_count(), 2);
    assert_eq!(visible.row_data(0).unwrap().relation, Limit::Above);
    assert_eq!(visible.row_data(1).unwrap().support, Support::PageMissing);
    ui.set_limit_selection(2);
    assert_eq!(ui.get_visible_monitor().row_count(), 1);
    assert_eq!(
        ui.get_visible_monitor().row_data(0).unwrap().support,
        Support::PageMissing
    );
    ui.set_limit_selection(1);
    assert_eq!(ui.get_visible_monitor().row_count(), 0);
    ui.invoke_clear_limit_filters();
    assert_eq!(ui.get_monitor_source_index(), 1);
    assert_eq!(ui.get_limit_selection(), 0);
    assert!(!ui.get_monitor_attention_only());
    assert_eq!(ui.get_visible_monitor().row_count(), 3);
    ui.set_monitor_attention_only(true);
    ui.set_limit_selection(99);
    assert_eq!(ui.get_visible_monitor().row_count(), 2);
    ui.set_limit_selection(3);
    assert_eq!(
        ui.get_visible_monitor().row_data(0).unwrap().relation,
        Limit::Above
    );
    ui.set_monitor_source_index(2);
    slint::platform::update_timers_and_animations();
    assert!(!ui.get_monitor_attention_only());
    assert_eq!(ui.get_limit_selection(), 0);
    ui.set_limit_selection(4);
    assert_eq!(ui.get_visible_monitor().row_count(), 1);
    assert_eq!(
        ui.get_visible_monitor().row_data(0).unwrap().kind,
        MonitorKind::NoData
    );
    ui.set_limit_selection(0);
    assert_eq!(
        ui.get_visible_monitor().row_data(1).unwrap().kind,
        MonitorKind::NoData
    );
    ui.set_monitor_rows(ModelRc::default());
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_monitor_source_index(), 0);
    assert_eq!(ui.get_visible_monitor().row_count(), 0);
    ui.hide().unwrap();
}

#[test]
fn temporary_monitor_filters_whole_definitions_without_losing_partial_evidence() {
    use crate::{
        CustomPidMonitorEntry, CustomPidMonitorStatus as Status, CustomPidResultKind,
        CustomPidResultRow,
    };
    use slint::{Model, ModelRc, VecModel};
    let ui = open(2);
    ui.on_start_custom_pid_monitor(|| panic!("filter must not start monitoring"));
    let zero = CustomPidResultRow {
        source: "7E8".into(),
        value: "0".into(),
        kind: CustomPidResultKind::Value,
        ..Default::default()
    };
    let missing = CustomPidResultRow {
        source: "7E9".into(),
        kind: CustomPidResultKind::NoReply,
        ..Default::default()
    };
    let entry = |name: &str, status, rows: Vec<CustomPidResultRow>| CustomPidMonitorEntry {
        name: name.into(),
        status,
        result_rows: ModelRc::new(VecModel::from(rows)),
        ..Default::default()
    };
    crate::configure_measurements(&ui);
    ui.set_custom_pid_monitor_entries(ModelRc::new(VecModel::from(vec![
        entry("zero", Status::Observed, vec![zero.clone()]),
        entry("mixed", Status::Observed, vec![zero.clone(), missing]),
        entry("old", Status::Failed, vec![zero]),
        entry("pending", Status::Reading, vec![]),
        entry("empty", Status::Observed, vec![]),
    ])));
    slint::platform::update_timers_and_animations();
    let review = ui.get_monitor_summary();
    assert_eq!(
        (
            review.observed,
            review.incomplete,
            review.failures,
            review.pending
        ),
        (1, 2, 1, 1)
    );
    ui.set_definition_attention_only(true);
    let shown = ui
        .get_custom_pid_monitor_entries()
        .iter()
        .filter(|e| ui.invoke_show_definition(ui.invoke_monitor_category(e.clone())))
        .collect::<Vec<_>>();
    assert_eq!(shown.len(), 3);
    assert_eq!(shown[0].name, "mixed");
    assert_eq!(shown[0].result_rows.row_count(), 2);
    assert_eq!(shown[1].name, "old");
    assert_eq!(ui.get_custom_pid_monitor_count(), 5);
    ui.set_custom_pid_monitor_entries(ModelRc::default());
    slint::platform::update_timers_and_animations();
    assert!(!ui.get_definition_attention_only());
    ui.hide().unwrap();
}

#[test]
fn response_review_keeps_unknown_sources_and_conversion_failures_separate_from_zero() {
    use crate::{CustomPidResultKind, CustomPidResultRow, LiveResultKind, LiveResultRow};
    use slint::{Model, ModelRc, VecModel};
    let ui = open(2);
    crate::configure_measurements(&ui);
    let zero = LiveResultRow {
        kind: LiveResultKind::Value,
        value: "0".into(),
        source: "7E8".into(),
        payload: "41 0D 00".into(),
        ..Default::default()
    };
    let legacy = LiveResultRow {
        source: Default::default(),
        ..zero.clone()
    };
    assert!(ui
        .invoke_displayed_reading(legacy.clone(), true)
        .contains("41 0D 00"));
    let review = ui.invoke_reading_summary(ModelRc::new(VecModel::from(vec![
        zero,
        legacy,
        LiveResultRow {
            kind: LiveResultKind::NoReply,
            ..Default::default()
        },
        LiveResultRow {
            kind: LiveResultKind::InvalidMeasurement,
            ..Default::default()
        },
    ])));
    let c = review.counts;
    assert_eq!((c.valid, c.missing, c.invalid, c.unresolved), (1, 1, 1, 1));
    assert_eq!(review.attention.row_count(), 3);
    assert_eq!(review.attention.row_data(0).unwrap().payload, "41 0D 00");
    let original = CustomPidResultRow {
        kind: CustomPidResultKind::Value,
        source: "7E8".into(),
        value: "0".into(),
        ..Default::default()
    };
    let failed = CustomPidResultRow {
        equivalent_unit: "mph".into(),
        ..original.clone()
    };
    let custom = ui.invoke_custom_summary(ModelRc::new(VecModel::from(vec![original, failed])));
    assert_eq!((custom.counts.valid, custom.counts.unresolved), (1, 1));
    assert_eq!(custom.attention.row_data(0).unwrap().value, "0");
}

#[test]
fn imported_units_are_a_reversible_draft_and_never_replace_an_unfinished_edit() {
    let ui = open(6);
    ui.on_save_units(|| panic!("preview must never persist preferences"));
    ui.set_unit_editable(true);
    ui.set_saved_speed_index(1);
    ui.set_saved_temperature_index(1);
    ui.set_saved_distance_index(1);
    ui.set_saved_torque_index(1);
    ui.set_saved_pressure_index(1);
    ui.set_saved_flow_rate_index(1);
    ui.invoke_discard_unit_changes();
    assert!(!ui.get_can_preview_import());
    ui.set_preference_summary(
        crate::imported_connection::synthetic_preferences()
            .unwrap()
            .summary(),
    );
    let active = (ui.get_active_units(), ui.get_extra_units());
    assert_eq!(ui.get_local_unit_count(), 6);
    ui.set_speed_choice(2);
    ui.invoke_preview_imported_units();
    assert_eq!(ui.get_speed_choice(), 2);
    ui.invoke_discard_unit_changes();
    assert!(ui.get_can_preview_import());
    ui.invoke_preview_imported_units();
    assert!(ui.get_units_save_available());
    assert_eq!(ui.get_local_unit_count(), 0);
    assert_eq!(ui.get_pending_unit_count(), 6);
    jump(&ui, 477);
    // Focus starts on the speed selector. The next stop restores only
    // this field even when the session banner occupies another row.
    press(&ui, Key::Tab.into());
    press(&ui, Key::Space.into());
    assert_eq!(ui.get_speed_choice(), 1);
    assert_eq!(ui.get_pending_unit_count(), 5);
    assert_eq!(ui.get_temperature_choice(), 0);
    assert_eq!((ui.get_active_units(), ui.get_extra_units()), active);
    ui.invoke_discard_unit_changes();
    assert_eq!(ui.get_local_unit_count(), 6);
    assert!(!ui.get_units_dirty());
    ui.set_unit_editable(false);
    ui.invoke_preview_imported_units();
    assert_eq!(ui.get_local_unit_count(), 6);
    ui.hide().unwrap();
}

#[test]
fn unavailable_actions_keep_their_own_readable_face_in_both_schemes() {
    let ui = open(1);
    for (scheme, fill, ink) in [
        (1, [225, 233, 237, 255], [73, 93, 104, 255]),
        (2, [38, 52, 60, 255], [181, 197, 206, 255]),
    ] {
        ui.invoke_prepare_visual_evidence(1, scheme, true, true, false);
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        let pixels = image.as_bytes().as_chunks::<4>().0;
        assert!(pixels.iter().filter(|&&p| p == fill).count() > 1500);
        assert!(pixels.iter().filter(|&&p| p == ink).count() > 25);
    }
    ui.hide().unwrap();
}

#[test]
fn locked_connection_choices_keep_their_values_and_change_surface_in_both_themes() {
    let ui = open(1);
    crate::imported_connection::configure(&ui);
    ui.set_port_names(slint::ModelRc::new(slint::VecModel::from(vec![
        SharedString::from("Demo"),
    ])));
    let initial = (ui.get_baud_index(), ui.get_protocol_index());
    for (scheme, fill, active) in [
        (1, [225, 233, 237, 255], [255; 4]),
        (2, [38, 52, 60, 255], [22, 29, 33, 255]),
    ] {
        ui.invoke_prepare_visual_evidence(1, scheme, true, true, false);
        let snapshot = |available| {
            ui.set_selection_available(available);
            slint::platform::update_timers_and_animations();
            ui.window().take_snapshot().unwrap()
        };
        let locked = snapshot(false);
        let available = snapshot(true);
        // Locate all three changed surfaces, excluding unchanged buttons
        // and the toolbar even when it wraps above the connection pane.
        let stride = locked.width() as usize * 4;
        let switched: Vec<_> = locked
            .as_bytes()
            .chunks_exact(stride)
            .zip(available.as_bytes().chunks_exact(stride))
            .enumerate()
            .filter_map(|(y, (before, after))| {
                let pixels = before.as_chunks::<4>().0[245..450]
                    .iter()
                    .zip(&after.as_chunks::<4>().0[245..450])
                    .filter(|(off, on)| **off == fill && **on == active)
                    .count();
                (pixels > 145).then_some(y)
            })
            .collect();
        let controls = switched
            .chunk_by(|a, b| *b <= *a + 11)
            .filter(|rows| rows.len() >= 18)
            .count();
        assert_eq!(
            controls, 3,
            "missing a port, baud or protocol surface in theme {scheme}"
        );
        assert_eq!((ui.get_baud_index(), ui.get_protocol_index()), initial);
    }
    ui.hide().unwrap();
}

#[test]
fn live_chart_alerts_render_separate_warning_and_error_marks() {
    let ui = open(1);
    ui.window().set_size(slint::LogicalSize::new(1024., 900.));
    ui.invoke_prepare_visual_evidence(1, 1, false, false, true);
    let marks = |capacity, conversion| {
        ui.set_live_chart_capacity_reached(capacity);
        ui.set_live_chart_conversion_failed(conversion);
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        // Severity ink belongs to the icon only. Long messages use the stronger body ink.
        for ink in [[135, 85, 29, 255], [164, 56, 56, 255]] {
            let columns = image
                .as_bytes()
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, pixel)| **pixel == ink)
                .map(|(index, _)| index % image.width() as usize);
            if let (Some(first), Some(last)) = (columns.clone().min(), columns.max()) {
                assert!(last - first < 16, "severity colour leaked into body text");
            }
        }
        // The solid base of each mark spans at least eight pixels.
        let has_mark = |ink: [u8; 4]| {
            image
                .as_bytes()
                .as_chunks::<4>()
                .0
                .windows(8)
                .any(|run| run.iter().all(|pixel| *pixel == ink))
        };
        (has_mark([135, 85, 29, 255]), has_mark([164, 56, 56, 255]))
    };
    assert_eq!(marks(false, false), (false, false));
    assert_eq!(marks(true, false), (true, false));
    assert_eq!(marks(false, true), (false, true));
    assert_eq!(marks(true, true), (true, true));
    ui.hide().unwrap();
}

#[test]
fn console_search_keeps_the_draft_and_never_issues_or_selects_a_read() {
    use slint::Model;
    let ui = open(7);
    crate::configure_measurements(&ui);
    for gate in [
        crate::ConsoleGate::Invalid,
        crate::ConsoleGate::Disconnected,
        crate::ConsoleGate::ProbeRequired,
        crate::ConsoleGate::Unsupported,
    ] {
        ui.set_console_gate(gate);
        assert!(ui.get_console_blocked());
        assert!(!ui.get_console_available());
    }
    ui.set_console_gate(crate::ConsoleGate::Idle);
    assert!(!ui.get_console_blocked());
    assert!(!ui.get_console_available());
    ui.on_submit_console(|| panic!("search submitted a command"));
    ui.on_edit_console(|_| panic!("search edited the command"));
    ui.set_console_code("010".into());
    let codes = || {
        ui.get_visible_console_options()
            .iter()
            .map(|item| item.code.to_string())
            .collect::<Vec<_>>()
    };
    for language in [
        crate::UiLanguage::English,
        crate::UiLanguage::PortuguesePortugal,
    ] {
        crate::apply_ui_language(&ui, language).unwrap();
        ui.set_console_category(1);
        assert_eq!(codes(), ["0100", "ATI", "0902"]);
        ui.set_console_category(2);
        assert_eq!(codes(), ["0104", "0105", "010C", "010D", "010F", "0111"]);
        ui.set_console_search("0a".into());
        assert!(codes().is_empty());
        ui.set_console_category(3);
        assert_eq!(codes(), ["0A"]);
        ui.invoke_clear_console_filters();
        assert_eq!(codes().len(), 13);
        assert!(ui.get_console_search().is_empty());
        ui.set_console_search("01 0c".into());
        assert_eq!(codes(), ["010C"]);
        ui.set_console_search("0C 01".into());
        assert!(codes().is_empty());
        ui.set_console_search("01 01".into());
        assert_eq!(codes(), ["0101"]);
        assert!(ui.get_console_draft().code.is_empty());
        ui.set_console_code("010c".into());
        assert_eq!(ui.get_console_draft().code, "010C");
        assert_eq!(ui.get_console_code(), "010c");
        ui.set_console_code("010".into());
        if matches!(language, crate::UiLanguage::PortuguesePortugal) {
            ui.set_console_search("identificacao".into());
            assert!(codes().contains(&"ATI".to_string()));
        }
        ui.set_console_search(" dtC  0a ".into());
        assert_eq!(codes(), ["0A"]);
        let label = ui.get_console_options().row_data(1).unwrap().label;
        ui.set_console_search(label.to_uppercase().into());
        assert_eq!(codes(), ["ATI"]);
        for invalid in ["04".repeat(155), "Mode 04".into()] {
            ui.set_console_search(invalid.into());
            assert!(codes().is_empty());
        }
        ui.set_console_search("".into());
        assert_eq!(codes().len(), 13);
        assert_eq!(ui.get_console_code(), "010");
    }
    ui.hide().unwrap();
}

#[test]
fn compact_console_search_accepts_only_one_match_and_never_submits_a_read() {
    use slint::Model;
    let ui = open(7);
    crate::configure_measurements(&ui);
    let (session, _worker, _) = super::super::new_failure_session();
    let weak = ui.as_weak();
    ui.on_edit_console(move |code| {
        super::super::console::edit(&weak.upgrade().unwrap(), &session, code)
    });
    ui.on_submit_console(|| panic!("search and draft entry must never send a command"));
    ui.set_console_code("03".into());
    jump(&ui, 803);
    for key in ["0", "1"] {
        press(&ui, key.into());
    }
    assert_eq!(ui.get_console_search(), "01");
    assert!(ui.get_visible_console_options().row_count() > 1);
    press(&ui, Key::Return.into());
    assert_eq!(ui.get_console_code(), "03");
    press(&ui, "F".into());
    assert_eq!(ui.get_visible_console_options().row_count(), 0);
    press(&ui, Key::Return.into());
    assert_eq!(ui.get_console_code(), "03");
    press(&ui, Key::Backspace.into());
    press(&ui, "0".into());
    press(&ui, "c".into());
    assert_eq!(ui.get_visible_console_options().row_count(), 1);
    ui.set_demo_active(true);
    press(&ui, Key::Return.into());
    assert_eq!(ui.get_console_code(), "03");
    ui.set_demo_active(false);
    jump(&ui, 803);
    press(&ui, Key::Return.into());
    assert_eq!(ui.get_console_code(), "010C");
    assert_eq!(ui.get_console_search(), "010c");
    press(&ui, Key::Return.into());
    press(&ui, Key::End.into());
    press(&ui, Key::Backspace.into());
    assert_eq!(ui.get_console_code(), "010");
    assert_eq!(ui.get_console_search(), "010c");
    ui.hide().unwrap();
}

#[test]
fn console_description_fills_the_draft_without_submitting() {
    let ui = open(7);
    crate::configure_measurements(&ui);
    let (session, _worker, _) = super::super::new_failure_session();
    let weak = ui.as_weak();
    ui.on_edit_console(move |code| {
        super::super::console::edit(&weak.upgrade().unwrap(), &session, code)
    });
    ui.on_submit_console(|| panic!("choosing a suggestion must not send a command"));
    jump(&ui, 803);
    slint::platform::update_timers_and_animations();
    // Selected descriptions use a fixed contrast pair even if the native
    // primary button would pick a different background.
    ui.set_console_code("0100".into());
    let selected = ui.window().take_snapshot().unwrap();
    assert_eq!(ui.get_console_draft().code, "0100");
    ui.set_console_code("".into());
    let frame = ui.window().take_snapshot().unwrap();
    // Identify the first 64px code chip and click well inside its description.
    let (x, y) = frame
        .as_bytes()
        .chunks_exact(frame.width() as usize * 4)
        .enumerate()
        .find_map(|(y, row)| {
            let pixels = &row.as_chunks::<4>().0[..400];
            pixels
                .windows(60)
                .position(|run| run.iter().all(|p| *p == [0xca, 0xe7, 0xec, 0xff]))
                .filter(|&x| {
                    pixels[x..]
                        .iter()
                        .take_while(|p| **p == [0xca, 0xe7, 0xec, 0xff])
                        .count()
                        <= 64
                })
                .map(|x| (x, y))
        })
        .expect("visible first read code");
    let description = |image: &slint::SharedPixelBuffer<slint::Rgba8Pixel>| {
        let start = (y * image.width() as usize + x + 72) * 4;
        image.as_bytes()[start..start + 90 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&p| p == [0x16, 0x66, 0x75, 255])
            .count()
    };
    assert!(description(&selected) > 60);
    assert_eq!(description(&frame), 0);
    click(
        &ui,
        slint::LogicalPosition::new((x + 146) as f32, (y + 10) as f32),
    );
    assert_eq!(ui.get_console_code(), "0100");
    press(&ui, Key::End.into());
    press(&ui, Key::Backspace.into());
    assert_eq!(ui.get_console_code(), "010");
    ui.hide().unwrap();
}

#[test]
fn reported_code_lookup_uses_the_local_catalogue_without_reading_again() {
    use crate::{DtcLookupStatus, DtcResultKind, DtcResultRow, RuntimePaths};
    use slint::{ModelRc, VecModel};
    let ui = open(2);
    crate::configure_measurements(&ui);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let paths = RuntimePaths::new(
        root.join("../../backend/data"),
        root.join("target/reference-test"),
    )
    .unwrap();
    let _lookup = crate::dtc_lookup::configure(&ui, paths);
    ui.on_read_dtcs(|_| panic!("lookup must not request vehicle data"));
    ui.set_native_dtc_result_present(true);
    ui.set_native_dtc_rows(ModelRc::new(VecModel::from(vec![DtcResultRow {
        source: "CAN 7E8".into(),
        codes: "P1000".into(),
        lookup_codes: ModelRc::new(VecModel::from(vec!["P1000".into()])),
        omitted: "0".into(),
        kind: DtcResultKind::Codes,
        ..Default::default()
    }])));
    jump(&ui, 286);
    // Find the narrow action at the right of the selector, excluding
    // full-width vehicle actions and the section navigation.
    let image = ui.window().take_snapshot().unwrap();
    let border = [0x63, 0x7c, 0x87, 255];
    let y = image
        .as_bytes()
        .chunks_exact(image.width() as usize * 4)
        .enumerate()
        .skip(150)
        .find_map(|(y, row)| {
            let pixels = row.as_chunks::<4>().0;
            pixels[680..]
                .split(|p| *p != border)
                .any(|run| (65..=140).contains(&run.len()))
                .then_some(y)
        })
        .expect("visible lookup button");
    click(&ui, slint::LogicalPosition::new(870., (y + 14) as f32));
    assert_eq!(ui.get_dtc_search_input(), "P1000");
    assert_eq!(ui.get_dtc_lookup_status(), DtcLookupStatus::Context);
    assert!(ui.get_dtc_reference_description().is_empty());
    assert!(ui.get_native_frame_panel_active());
    ui.hide().unwrap();
}

#[test]
fn menu_arrows_preview_destinations_until_explicit_activation() {
    let ui = open(1);
    ui.invoke_prepare_visual_evidence(1, 1, false, true, false);
    for page in 2..=7 {
        press(&ui, Key::DownArrow.into());
        assert_eq!(ui.get_current_destination(), page - 1);
        press(&ui, Key::Return.into());
        assert_eq!(ui.get_current_destination(), page);
    }
    for (key, page) in [
        (Key::DownArrow, 7),
        (Key::UpArrow, 6),
        (Key::Home, 1),
        (Key::UpArrow, 1),
        (Key::End, 7),
    ] {
        press(&ui, key.into());
        press(&ui, " ".into());
        assert_eq!(ui.get_current_destination(), page);
    }
}

#[test]
fn empty_catalogue_recovery_restores_every_section_and_preserves_input() {
    use slint::Model;
    let ui = catalogue_review_window();
    ui.set_catalogue_original(true);
    ui.set_catalogue_section(2);
    ui.set_catalogue_filter_index(1);
    ui.set_catalogue_query("x".repeat(257).into());
    assert_eq!(ui.get_catalogue_results().row_count(), 0);
    ui.invoke_show_all_catalogue_fields();
    assert_eq!(ui.get_catalogue_results().row_count(), 41);
    assert_eq!(ui.get_catalogue_filter_index(), 0);
    assert_eq!(ui.get_catalogue_section(), 6);
    assert!(ui.get_catalogue_query().is_empty());
    assert!(ui.get_catalogue_original());
    assert_eq!(ui.get_offline_vin_input(), "DRAFT");
    ui.hide().unwrap();
}

#[test]
fn console_response_prefill_is_local_and_requires_a_known_session_code() {
    let ui = open(7);
    crate::configure_measurements(&ui);
    let (session, _worker, _) = super::super::new_failure_session();
    let weak = ui.as_weak();
    ui.on_edit_console(move |code| {
        super::super::console::edit(&weak.upgrade().unwrap(), &session, code)
    });
    ui.on_submit_console(|| panic!("prefill must never send a read"));
    ui.set_console_code("010D".into());
    ui.set_console_reply_code("ATI".into());
    assert!(ui.get_console_other_response());
    ui.invoke_fill_response_code();
    assert_eq!(ui.get_console_code(), "ATI");
    assert!(!ui.get_console_other_response());
    assert!(!ui.get_can_fill_response());
    assert!(!ui.get_console_available());
    for code in ["", "04", "invalid"] {
        ui.set_console_reply_code(code.into());
        ui.invoke_fill_response_code();
        assert_eq!(ui.get_console_code(), "ATI");
    }
    ui.set_console_reply_code("010D".into());
    ui.set_demo_active(true);
    ui.invoke_fill_response_code();
    assert_eq!(ui.get_console_code(), "ATI");
    ui.hide().unwrap();
}
