//! Display-only coordinates for charts indexed by read order.
use crate::ChartMarks;
use slint::{ModelRc, VecModel};

pub(crate) fn marks(heights: &[Option<f32>], cursor: usize) -> ChartMarks {
    let Some((latest, latest_y)) = heights
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, point)| point.map(|y| (i, y)))
    else {
        return ChartMarks::default();
    };
    let cursor_y = heights.iter().rev().nth(cursor).copied().flatten();
    let missing = heights
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.is_none().then_some(i as i32))
        .collect::<Vec<_>>();
    ChartMarks {
        positions: heights.len() as i32,
        missing: if missing.is_empty() {
            ModelRc::default()
        } else {
            ModelRc::new(VecModel::from(missing))
        },
        latest_index: latest as i32,
        latest_y,
        cursor_present: cursor_y.is_some(),
        cursor_y: cursor_y.unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic_view::chart_slots;
    use slint::Model;

    #[test]
    fn cursor_and_missing_positions_follow_the_rendered_trace_even_with_a_trailing_gap() {
        let series = [Some(0.), None, Some(40.), Some(20.), None];
        let plot = chart_slots(series.into_iter()).unwrap();
        let latest = marks(&plot.heights, 0);
        assert_eq!(latest.positions, 5);
        assert_eq!(latest.missing.iter().collect::<Vec<_>>(), [1, 4]);
        assert_eq!(latest.latest_index, 3);
        assert_eq!(latest.latest_y, 50.);
        assert!(!latest.cursor_present);
        assert!(!marks(&plot.heights, 3).cursor_present);
        assert!(!marks(&plot.heights, 5).cursor_present);
        let zero = marks(&plot.heights, 4);
        assert!(zero.cursor_present);
        assert!((zero.cursor_y - 91.82).abs() < 0.005);
        let peak = marks(&plot.heights, 2);
        assert!(peak.cursor_present);
        assert!((peak.cursor_y - 8.18).abs() < 0.005);
    }
}
