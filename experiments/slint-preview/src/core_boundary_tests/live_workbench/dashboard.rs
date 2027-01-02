//! Exercise the public callbacks with actual simulated acquisition and the chart projector.
use super::*;
use crate::{CardAction, CardPanel, ReadingState, WatchFormat};
use std::time::Duration;

#[test]
fn dashboard_hold_does_not_pause_other_ecus_or_rewrite_the_history() {
    let f = Fixture::simulated(6);
    let watch = f.ui.global::<WatchPanel>();
    let panel = f.ui.global::<CardPanel>();
    let select = |action, id| panel.invoke_live_action(action, id, "".into());
    let card = |id| {
        panel
            .get_live()
            .rows
            .iter()
            .find(|row| row.key == id)
            .unwrap()
    };
    // An invisible action cannot hold a value or alter an export selection.
    select(CardAction::Hold, 2);
    watch.invoke_control(WatchAction::Mode, 1, 0);
    watch.invoke_control(WatchAction::Cursor, 1, 0);
    let cursor = watch.get_cursor_time();
    select(CardAction::Open, 0);
    let data = panel.get_live();
    assert!(data.active);
    assert_eq!(
        (data.total, data.matched, data.pages, data.held),
        (7, 7, 2, 0)
    );
    assert_eq!(card(2).source, "CAN 7E8");
    assert_eq!(card(3).source, "CAN 7E9");
    assert_eq!(card(2).value, "41");
    assert_eq!(card(3).value, "39");
    assert!(card(2).shared_scale && card(3).shared_scale);
    assert!(!card(1).shared_scale);
    assert_eq!(
        (card(2).axis_high.as_str(), card(3).axis_high.as_str()),
        ("41", "41")
    );
    assert_eq!(card(3).high, "39");
    assert!(card(3).last_y > card(2).last_y);
    for id in [i32::MIN, -1, 0, 7, 8, i32::MAX] {
        select(CardAction::Hold, id);
        select(CardAction::Prioritize, id);
        select(CardAction::Chart, id);
    }
    assert!(panel.get_live().active);
    assert_eq!((panel.get_live().priorities, panel.get_live().held), (0, 0));
    select(CardAction::Hold, 2);
    assert!(!watch.get_export_available());
    for only_visible in [false, true] {
        watch.invoke_save(WatchFormat::Json, only_visible);
        assert!(!f.export.borrow().busy());
    }
    select(CardAction::Back, 0);
    assert_eq!(watch.get_mode(), 1);
    assert_eq!(watch.get_cursor_time(), cursor);
    select(CardAction::Open, 0);
    watch.invoke_control(WatchAction::Resume, 0, 0);
    let tick = || {
        f.clock.set(f.clock.get() + Duration::from_secs(2));
        f.controller.tick(&f.ui, f.clock.get(), false);
    };
    tick();
    assert_eq!(watch.get_completed(), "42");
    assert_eq!(watch.get_state(), WatchState::Running);
    assert!(card(2).held);
    assert_eq!(card(2).age, "2");
    assert_eq!(card(2).value, "41");
    assert_eq!(card(2).count, 6);
    assert_eq!(card(3).status, ReadingState::Missing);
    assert!(card(3).value.is_empty());
    assert_eq!(card(3).gaps, 1);
    tick();
    assert_eq!(card(3).value, "58");
    assert_eq!(card(2).axis_high, "58");
    assert_eq!(card(2).high, "41");
    assert_eq!(card(2).high_back, 1);
    assert_eq!(card(2).readings.iter().last().unwrap().y, card(2).last_y);
    assert_eq!(card(3).breaks.row_count(), 1);
    assert_eq!(card(3).changes.iter().filter(|bar| !bar.paired).count(), 2);
    assert_eq!(card(3).changes.row_count(), card(3).count as usize);
    assert!(card(3).commands.matches("M ").count() >= 2);
    assert_eq!(card(2).value, "41");
    assert_eq!(card(3).readings.row_count(), 0);
    select(CardAction::Hold, 3);
    let held = card(3);
    let gap = held.readings.iter().find(|m| m.gap).unwrap();
    assert_eq!((gap.time.as_str(), gap.until.as_str()), ("10", "14"));
    assert!(gap.reading.is_empty());
    assert_eq!(
        panel.invoke_nearest_reading(held.readings.clone(), gap.x),
        2
    );
    assert_eq!(held.high_back, 1);
    assert_eq!(held.readings.row_data(7).unwrap().reading, "58");
    select(CardAction::ReleaseAll, 0);
    assert_eq!(card(3).readings.row_count(), 0);
    assert_eq!(card(2).value, "60");
    assert_eq!(card(2).count, 8);
    assert_eq!(card(2).status, ReadingState::Observed);
    watch.invoke_control(WatchAction::Pause, 0, 0);
    select(CardAction::Chart, 3);
    assert!(!panel.get_live().active);
    assert_eq!(
        (watch.get_mode(), watch.get_filter(), watch.get_isolated()),
        (0, 0, 3)
    );
    let speed = watch.get_traces().row_data(2).unwrap();
    assert_eq!(speed.value, "58");
    assert_eq!((speed.count, speed.gaps), (7, 1));
    assert!(watch.get_export_available());
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}

#[test]
fn dashboard_search_priority_and_reset_are_scoped_to_the_current_run() {
    let f = Fixture::simulated(1);
    let watch = f.ui.global::<WatchPanel>();
    let panel = f.ui.global::<CardPanel>();
    let key = |action, id| panel.invoke_live_action(action, id, "".into());
    let find = |text: &str| panel.invoke_live_action(CardAction::Search, 0, text.into());
    let first = || panel.get_live().rows.row_data(0).unwrap();
    key(CardAction::Open, 0);
    assert_eq!(panel.get_live().rows.row_count(), 6);
    key(CardAction::Next, 0);
    assert_eq!(first().key, 7);
    let title = first().title;
    key(CardAction::Previous, 0);
    find(&title);
    assert_eq!(panel.get_live().matched, 1);
    assert_eq!(first().key, 7);
    key(CardAction::Prioritize, 7);
    find("");
    assert_eq!(first().key, 7);
    assert!(first().priority);
    key(CardAction::PriorityOnly, 0);
    assert_eq!(panel.get_live().matched, 1);
    find("010D");
    assert_eq!(panel.get_live().matched, 0);
    key(CardAction::PriorityOnly, 0);
    assert_eq!(panel.get_live().matched, 2);
    find("veLocidade 7e9 010d");
    assert_eq!(panel.get_live().matched, 1);
    assert_eq!(first().value, "0");
    assert_eq!(first().key, 3);
    key(CardAction::Hold, 3);
    find(&"é".repeat(129));
    assert!(panel.get_live().invalid);
    assert_eq!(panel.get_live().rows.row_count(), 0);
    key(CardAction::Chart, 3);
    assert!(panel.get_live().active);
    find("   ");
    assert_eq!((panel.get_live().held, panel.get_live().priorities), (1, 1));
    watch.invoke_control(WatchAction::Stop, 0, 0);
    watch.invoke_control(WatchAction::Reset, 0, 0);
    assert!(!panel.get_live().active);
    assert_eq!(panel.get_live().rows.row_count(), 0);
    watch.invoke_control(WatchAction::Start, 0, 0);
    key(CardAction::Open, 0);
    assert_eq!((panel.get_live().held, panel.get_live().priorities), (0, 0));
    assert_eq!(first().status, ReadingState::Waiting);
    key(CardAction::Hold, 1);
    assert_eq!(panel.get_live().held, 0);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}
