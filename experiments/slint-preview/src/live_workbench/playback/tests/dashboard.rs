//! Public recording controls, real import, bounded channels and independent holds.
use super::*;
use crate::{CardAction, CardPanel};

#[test]
fn dashboard_rewind_drops_future_holds_even_outside_cards_and_units_use_raw_samples() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let deck = f.ui.global::<CardPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    let select = |action, id| deck.invoke_file_action(action, id, "".into());
    let card = |id| {
        deck.get_recorded()
            .rows
            .iter()
            .find(|row| row.key == id)
            .unwrap()
    };
    select(CardAction::Open, 0);
    assert_eq!(deck.get_recorded().rows.row_count(), 6);
    for _ in 0..6 {
        panel.invoke_request(PlaybackAction::Next, 0);
    }
    assert_eq!(card(2).source, "CAN 7E8");
    assert_eq!(card(3).source, "CAN 7E9");
    assert_eq!(card(2).value, "54");
    assert_eq!(card(3).status, ReadingState::Missing);
    assert_eq!(card(3).file_time, "12");
    assert!(card(3).shared_scale);
    assert_eq!(card(3).axis_high, "54");
    assert_eq!(card(3).high, "39");
    assert!(card(3).value.is_empty());
    select(CardAction::Hold, 3);
    panel.invoke_request(PlaybackAction::Next, 0);
    assert_eq!(card(2).value, "60");
    assert_eq!(card(2).file_time, "14");
    assert!(card(3).held);
    assert_eq!(card(3).status, ReadingState::Missing);
    assert_eq!(card(3).file_time, "12");
    select(CardAction::ReleaseAll, 0);
    assert_eq!(card(3).value, "58");
    assert_eq!(card(3).breaks.row_count(), 1);
    assert_eq!(card(3).changes.iter().filter(|bar| !bar.paired).count(), 2);
    assert_eq!(card(3).changes.row_count(), card(3).count as usize);
    assert_eq!(card(3).gaps, 1);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    assert_eq!(card(3).file_time, "42");
    assert_eq!(card(3).value, "39");
    select(CardAction::Hold, 3);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    assert_eq!(card(2).value, "31");
    assert_eq!(card(3).value, "39");
    assert_eq!(card(3).age, "14");
    let mut imperial = UnitPreferences::default();
    imperial.set_speed(Unit::MilesPerHour);
    f.controller
        .state
        .borrow_mut()
        .player
        .as_mut()
        .unwrap()
        .present(&f.ui, imperial, false);
    assert_eq!(card(3).unit, "mph");
    assert_eq!(card(3).value, "24.233");
    select(CardAction::Back, 0);
    assert_eq!(panel.get_plot().traces.row_data(2).unwrap().value, "29");
    panel.invoke_request(PlaybackAction::Seek, 0);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    select(CardAction::Open, 0);
    assert_eq!(deck.get_recorded().held, 0);
    assert_eq!(card(3).file_time, "56");
    assert_eq!(card(3).value, "29");
    select(CardAction::Hold, 3);
    panel.invoke_request(PlaybackAction::Previous, 0);
    assert_eq!(deck.get_recorded().held, 0);
    assert_eq!(card(3).file_time, "54");
}

#[test]
fn dashboard_file_replacement_preserves_or_discards_the_correct_snapshot_and_selection() {
    let dir = Directory::new("card-selection");
    let path = dir.0.join("recorded.json");
    fs::write(&path, serde_json::to_vec(&document()).unwrap()).unwrap();
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let deck = f.ui.global::<CardPanel>();
    f.file(PlaybackAction::Open, Some(path.clone()));
    let select = |action, id| deck.invoke_file_action(action, id, "".into());
    let card = |id| {
        deck.get_recorded()
            .rows
            .iter()
            .find(|row| row.key == id)
            .unwrap()
    };
    select(CardAction::Open, 0);
    assert_eq!(card(1).value, "0");
    assert_eq!(card(2).status, ReadingState::Waiting);
    select(CardAction::Hold, 2);
    assert_eq!(deck.get_recorded().held, 0);
    select(CardAction::Hold, 1);
    select(CardAction::Prioritize, 1);
    panel.invoke_request(PlaybackAction::Next, 0);
    assert_eq!(card(1).value, "0");
    assert_eq!(card(1).status, ReadingState::Historical);
    assert_eq!(card(1).count, 1);
    assert_eq!(card(1).readings.row_count(), 1);
    assert_eq!(card(1).readings.row_data(0).unwrap().reading, "0");
    deck.invoke_file_action(CardAction::Search, 0, "010d".into());
    assert_eq!(deck.get_recorded().matched, 1);
    let bad = dir.0.join("invalid.json");
    fs::write(&bad, b"{}").unwrap();
    for target in [None, Some(bad)] {
        f.file(PlaybackAction::Open, target);
        assert!(deck.get_recorded().active);
        assert_eq!(panel.get_instant(), 2);
        assert!(card(1).held && card(1).priority);
        assert_eq!(deck.get_recorded().query, "010d");
        assert_eq!(card(1).value, "0");
    }
    assert_eq!(panel.get_feedback(), FileFeedback::Invalid);
    select(CardAction::Hold, 1);
    assert_eq!(card(1).value, "100");
    deck.invoke_file_action(CardAction::Search, 0, "".into());
    panel.invoke_request(PlaybackAction::Next, 0);
    assert_eq!(card(1).status, ReadingState::Missing);
    assert_eq!(card(2).value, "-18");
    assert_eq!(card(3).status, ReadingState::Waiting);
    select(CardAction::Hold, 2);
    f.file(PlaybackAction::Open, Some(path));
    assert_eq!(panel.get_instant(), 1);
    assert!(!deck.get_recorded().active);
    select(CardAction::Open, 0);
    assert_eq!(
        (deck.get_recorded().held, deck.get_recorded().priorities),
        (0, 0)
    );
    assert_eq!(card(2).status, ReadingState::Waiting);
    panel.invoke_request(PlaybackAction::Unload, 0);
    assert!(!deck.get_recorded().active);
    assert_eq!(deck.get_recorded().rows.row_count(), 0);
    select(CardAction::Open, 0);
    assert!(!deck.get_recorded().active);
}

#[test]
fn dashboard_full_recording_opens_the_exact_extended_address_after_filter_and_reorder() {
    let dir = Directory::new("card-capacity");
    let path = dir.0.join("retained.json");
    fs::write(&path, export::full_json_for_test()).unwrap();
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let deck = f.ui.global::<CardPanel>();
    f.file(PlaybackAction::Open, Some(path));
    let select = |action, id| deck.invoke_file_action(action, id, "".into());
    select(CardAction::Open, 0);
    assert_eq!(deck.get_recorded().pages, 22);
    assert_eq!(deck.get_recorded().total, 128);
    let mut keys = Vec::new();
    for page in 0..22 {
        assert_eq!(deck.get_recorded().page, page);
        keys.extend(deck.get_recorded().rows.iter().map(|row| row.key));
        select(CardAction::Next, 0);
    }
    assert_eq!(keys, (1..=128).collect::<Vec<_>>());
    assert_eq!(deck.get_recorded().rows.row_count(), 2);
    select(CardAction::Prioritize, 128);
    let first = || deck.get_recorded().rows.row_data(0).unwrap();
    assert_eq!(first().key, 128);
    assert_eq!(first().source, "CAN 18DAF17F");
    assert_eq!(first().value, "-39");
    select(CardAction::Hold, 128);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    assert_eq!(first().value, "-39");
    assert_eq!(first().count, 1);
    deck.invoke_file_action(CardAction::Search, 0, "18daf17f".into());
    assert_eq!(deck.get_recorded().matched, 1);
    select(CardAction::Chart, 128);
    assert!(!deck.get_recorded().active);
    assert_eq!((panel.get_plot().page, panel.get_isolated()), (31, 4));
    let trace = panel.get_plot().traces.row_data(3).unwrap();
    assert_eq!(trace.source, "CAN 18DAF17F");
    assert_eq!(trace.value, "20");
    assert_eq!((trace.count, trace.gaps), (60, 60));
    assert!(panel.get_last());
}
