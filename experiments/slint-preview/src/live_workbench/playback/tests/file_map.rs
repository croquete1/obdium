use super::*;
use crate::{FileHitKind, PlaybackAction::*};

#[test]
fn file_map_compares_all_sources_without_seeking_or_filling_a_gap() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let action = |a| panel.invoke_request(a, 0);
    action(Map);
    assert!(!panel.get_mapping());
    action(Example);
    action(Toggle);
    f.step(2);
    assert_eq!(panel.get_elapsed(), "00:02.000");
    action(Map);
    let page = panel.get_file_page();
    let marker = || panel.get_file_marker();
    let hit = |i| marker().hits.row_data(i).unwrap();
    let row = |i| page.rows.row_data(i).unwrap();
    assert!(panel.get_mapping() && !panel.get_playing());
    assert_eq!((page.page, page.pages, page.total), (1, 1, 29));
    assert_eq!(page.rows.row_count(), 6);
    assert_eq!(marker().instant, 2);
    assert_eq!(row(1).source, "CAN 7E8");
    assert_eq!(row(2).source, "CAN 7E9");
    assert_eq!((row(2).count, row(2).gaps), (27, 2));
    assert_eq!(row(2).breaks.row_count(), 2);
    assert_eq!(row(2).interval_plot.marks.row_count(), 29);
    assert_eq!(marker().next_break, 24);
    assert_eq!(marker().previous_break, 0);
    for invalid in [i32::MIN, 0, 30, i32::MAX] {
        panel.invoke_request(Mark, invalid);
        assert_eq!(marker().instant, 2);
    }
    for (x, expected) in [
        (0., 29),
        (2., 29),
        (50., 15),
        (100., 1),
        (101., 0),
        (f32::NAN, 0),
    ] {
        assert_eq!(panel.invoke_nearest_file_instant(x), expected);
    }
    panel.invoke_request(Mark, 6);
    assert_eq!(hit(2).reading, "39");
    assert!(hit(2).before_gap);
    assert_eq!(marker().next_break, 8);
    panel.invoke_request(Mark, 7);
    assert_eq!(marker().time, "12");
    assert_eq!(hit(1).reading, "54");
    assert_eq!(hit(2).kind, FileHitKind::Missing);
    assert!(hit(2).reading.is_empty());
    assert_eq!(marker().previous_break, 24);
    panel.invoke_request(Mark, 18);
    assert_eq!(marker().time, "34");
    assert_eq!(hit(2).kind, FileHitKind::Sample);
    assert_eq!(hit(2).reading, "0");
    // All transport paths, navigation and replacement stay out of the preview.
    for a in [Toggle, Next, Open, Prepare, Unload, Example] {
        action(a);
    }
    panel.invoke_request(Seek, 10000);
    panel.invoke_navigate(WatchAction::Filter, 2);
    f.step(600);
    assert_eq!(panel.get_filter(), 0);
    assert_eq!(panel.get_elapsed(), "00:02.000");
    assert_eq!(panel.get_plot().traces.row_data(2).unwrap().count, 2);
    assert!(!panel.get_preparing());
    assert!(f.targets.borrow().is_empty());
    action(ReturnToPlot);
    assert!(!panel.get_mapping());
    assert_eq!(panel.invoke_nearest_file_instant(50.), 0);
    assert_eq!(panel.get_elapsed(), "00:02.000");
    action(Map);
    assert_eq!(marker().instant, 2);
    panel.invoke_request(Mark, 7);
    action(Visit);
    assert!(!panel.get_mapping() && !panel.get_playing());
    assert_eq!(panel.get_elapsed(), "00:12.000");
    let actual = panel.get_plot().traces;
    assert_eq!(actual.row_data(1).unwrap().value, "54");
    assert_eq!(actual.row_data(2).unwrap().status, ReadingState::Missing);
    action(Map);
    f.ui.set_timeline_open(false);
    f.step(601);
    assert!(!panel.get_mapping() && panel.get_file_marker().hits.row_count() == 0);
    action(Visit);
    assert_eq!(panel.get_elapsed(), "00:12.000");
}

#[test]
fn file_map_keeps_waiting_and_different_cadences_distinct_and_refreshes_units() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let file = Archive::parse(&serde_json::to_vec(&document()).unwrap()).unwrap();
    f.controller
        .state
        .borrow_mut()
        .install(&f.ui, Ok(file), f.origin);
    f.step(0);
    panel.invoke_request(Map, 0);
    let hit = |i| panel.get_file_marker().hits.row_data(i).unwrap();
    assert_eq!(hit(0).reading, "0");
    assert_eq!(hit(1).kind, FileHitKind::Unsampled);
    assert_eq!(hit(2).kind, FileHitKind::Waiting);
    panel.invoke_request(Mark, 2);
    assert_eq!(hit(0).reading, "100");
    assert!(hit(0).before_gap);
    let mut imperial = UnitPreferences::default();
    imperial.set_speed(Unit::MilesPerHour);
    imperial.set_temp(Unit::Fahrenheit);
    f.controller.units.load(&f.ui, None, imperial);
    f.step(1);
    let row = |i| panel.get_file_page().rows.row_data(i).unwrap();
    assert_eq!(row(0).unit, "mph");
    assert_eq!(hit(0).reading, "62.137");
    assert_eq!(row(0).gaps, 1);
    assert_eq!(row(0).breaks.row_count(), 0);
    panel.invoke_request(Mark, 3);
    assert_eq!(hit(0).kind, FileHitKind::Missing);
    assert_eq!(hit(1).reading, "-0.4");
    assert_eq!(hit(2).kind, FileHitKind::Waiting);
    assert_eq!(panel.get_instant(), 1);
}

#[test]
fn file_map_last_page_keeps_the_same_time_and_all_sixty_real_points() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let dir = Directory::new("map-capacity");
    let path = dir.0.join("file.json");
    fs::write(&path, export::full_json_for_test()).unwrap();
    f.file(Open, Some(path));
    panel.invoke_request(Map, 0);
    panel.invoke_request(Mark, 60);
    assert_eq!(panel.get_file_page().pages, 22);
    for page in [22, 23, 0, i32::MIN] {
        panel.invoke_request(MapPage, page);
        assert_eq!(panel.get_file_page().page, 22);
    }
    let page = panel.get_file_page();
    assert_eq!(page.rows.row_count(), 2);
    let row = page.rows.row_data(1).unwrap();
    assert_eq!(row.source, "CAN 18DAF17F");
    assert_eq!((row.count, row.gaps), (60, 60));
    assert_eq!(row.breaks.row_count(), 59);
    let hit = panel.get_file_marker().hits.row_data(1).unwrap();
    assert!(hit.before_gap);
    assert_eq!(hit.reading, "20");
    assert_eq!(panel.get_instant(), 1);
    assert_eq!(panel.get_plot().page, 0);
    panel.invoke_request(Visit, 0);
    assert_eq!(panel.get_instant(), 60);
    assert_eq!(panel.get_plot().page, 0);
}

#[test]
fn file_map_keyboard_follows_real_instants_and_returns_to_the_trigger() {
    use crate::core_boundary_tests::press_key;
    use slint::platform::{Key, WindowEvent};
    let f = Fixture::new();
    let ui = &f.ui;
    let panel = ui.global::<PlaybackPanel>();
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let render = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
    };
    let press = |key| {
        press_key(ui, key);
        render();
    };
    render();
    panel.invoke_request(Example, 0);
    render();
    panel.invoke_request(Map, 0);
    render();
    for (key, time) in [
        (Key::PageDown, "10"),
        (Key::RightArrow, "12"),
        (Key::End, "56"),
        (Key::PageUp, "42"),
        (Key::Home, "0"),
    ] {
        press(key.into());
        assert_eq!(panel.get_file_marker().time, time);
        assert_eq!(panel.get_instant(), 1);
    }
    for row in 1..=3 {
        press(Key::DownArrow.into());
        assert_eq!(panel.get_file_marker().focused, row);
        assert_eq!(panel.get_file_marker().any_break, row == 3);
    }
    press(Key::PageDown.into());
    assert_eq!(panel.get_file_marker().time, "10");
    let mark = panel.get_file_marker();
    // Two laps have identical extremes. Visit the latest real ones.
    assert_eq!((mark.minimum, mark.maximum), (18, 24));
    for (index, time, reading) in [(mark.minimum, "34", "0"), (mark.maximum, "46", "58")] {
        panel.invoke_request(Mark, index);
        render();
        let marker = panel.get_file_marker();
        assert_eq!(marker.time, time);
        assert_eq!(marker.hits.row_data(2).unwrap().reading, reading);
    }
    for bad in [i32::MIN, -1, 7, i32::MAX] {
        panel.invoke_request(MapRow, bad);
        assert_eq!(panel.get_file_marker().focused, 3);
    }
    press(Key::Escape.into());
    assert!(panel.get_mapping());
    assert_eq!(panel.get_file_marker().focused, 0);
    assert_eq!(panel.get_file_marker().time, "46");
    assert_eq!(panel.get_instant(), 1);
    press(Key::Escape.into());
    assert!(!panel.get_mapping());
    press(" ".into());
    assert!(panel.get_mapping());
    assert!(f.targets.borrow().is_empty());
    ui.hide().unwrap();
}

#[test]
fn file_map_does_not_assign_a_missing_response_to_another_pid_or_round_the_seek() {
    let f = Fixture::new();
    let mut file = document();
    file["series"][0]["samples"][0]["gap_after"] = json!(true);
    // The second PID is observed 1 ns before the next speed. Both map to
    // the same pixel and clock label, but they are different file instants.
    file["series"][1]["samples"][0]["age_ns"] = json!(3_000_000_001_u64);
    file["series"][1]["last_read_age_ns"] = json!(3_000_000_001_u64);
    let parsed = Archive::parse(&serde_json::to_vec(&file).unwrap()).unwrap();
    f.controller
        .state
        .borrow_mut()
        .install(&f.ui, Ok(parsed), f.origin);
    f.step(0);
    let panel = f.ui.global::<PlaybackPanel>();
    let marker = || panel.get_file_marker();
    panel.invoke_request(Map, 0);
    panel.invoke_request(Mark, 2);
    assert_eq!(marker().time, "1.999999999");
    let gap = marker().hits.row_data(0).unwrap();
    assert_eq!(gap.kind, FileHitKind::Gap);
    assert!(gap.reading.is_empty());
    assert_eq!(marker().hits.row_data(1).unwrap().reading, "-18");
    panel.invoke_request(Visit, 0);
    assert_eq!(panel.get_instant(), 2);
    let row = || panel.get_plot().traces.row_data(0).unwrap();
    assert_eq!(row().count, 1);
    assert_eq!(row().value, "0");
    assert_eq!(row().gaps, 0);
    panel.invoke_request(Next, 0);
    assert_eq!(row().value, "100");
    assert_eq!(row().gaps, 1);
    panel.invoke_request(Map, 0);
    assert_eq!(marker().time, "2");
    assert_eq!(marker().hits.row_data(0).unwrap().reading, "100");
}

#[test]
fn file_map_centres_a_single_observation_and_keeps_playback_paused() {
    let f = Fixture::new();
    let mut file = document();
    file["series"] = json!([file["series"][1]]);
    let parsed = Archive::parse(&serde_json::to_vec(&file).unwrap()).unwrap();
    f.controller
        .state
        .borrow_mut()
        .install(&f.ui, Ok(parsed), f.origin);
    f.step(0);
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(Map, 0);
    assert_eq!(panel.get_file_page().ticks.row_count(), 1);
    let marker = panel.get_file_marker();
    assert_eq!(marker.instant, 1);
    assert_eq!(marker.time, "0");
    assert_eq!(marker.x, 50.);
    assert_eq!(marker.hits.row_data(0).unwrap().reading, "-18");
    assert!(!marker.any_break);
    assert_eq!(panel.invoke_nearest_file_instant(100.), 1);
    panel.invoke_request(Visit, 0);
    assert!(!panel.get_mapping() && !panel.get_playing());
    assert!(panel.get_first() && panel.get_last());
}
