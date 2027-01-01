//! Coordinates shared by standard PID plots and user-defined f64 readings.
use slint::{ModelRc, SharedString, VecModel};
use std::fmt::Write;
use std::time::Duration;

pub(crate) fn label(elapsed: Duration) -> SharedString {
    let text = format!("{}.{:09}", elapsed.as_secs(), elapsed.subsec_nanos());
    text.trim_end_matches('0').trim_end_matches('.').into()
}

pub(crate) fn ticks(offset: Duration, span: Duration) -> ModelRc<SharedString> {
    let parts = match span.as_nanos() {
        0 => 0,
        1..=3 => 1,
        _ => 4,
    };
    let mut labels = (0..=parts)
        .map(|i| label(offset + span.mul_f64(f64::from(i) / f64::from(parts.max(1)))))
        .collect::<Vec<_>>();
    // Leave room for precise labels on narrow screens.
    if labels.len() > 2 && labels.iter().any(|label| label.len() > 10) {
        labels.remove(3);
        labels.remove(1);
    }
    ModelRc::new(VecModel::from(labels))
}

pub(crate) fn position(elapsed: Duration, span: Duration) -> f64 {
    let fraction = if span.is_zero() {
        0.5
    } else {
        elapsed.as_secs_f64() / span.as_secs_f64()
    };
    2.0 + 96.0 * fraction
}

// Nearest rank selects observed values. Ties use the most recent request
// (smallest backward offset), even when there are gaps between readings.
pub(crate) fn observed_quartiles<T: Copy + Ord>(
    mut ranked: Vec<(f64, T)>,
) -> impl Iterator<Item = (f64, T)> {
    ranked.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    (1..=3).filter_map(move |quarter| {
        let rank = (quarter * ranked.len()).div_ceil(4);
        let &(value, _) = ranked.get(rank.checked_sub(1)?)?;
        let offset = ranked.iter().filter(|p| p.0 == value).map(|p| p.1).min()?;
        Some((value, offset))
    })
}

// A finite range can still overflow when subtracting opposite extremes.
// Halving only in that case retains all the resolution of narrow ranges.
pub(crate) fn fraction(value: f64, low: f64, high: f64) -> f64 {
    if low == high {
        return 0.5;
    }
    let span = high - low;
    let fraction = if span.is_finite() {
        (value - low) / span
    } else {
        (value * 0.5 - low * 0.5) / (high * 0.5 - low * 0.5)
    };
    fraction.clamp(0.0, 1.0)
}

pub(crate) fn ordinate(value: f64, low: f64, high: f64) -> f64 {
    95.0 - 90.0 * fraction(value, low, high)
}

pub(crate) fn line<T>(samples: &[Option<T>], coordinates: impl Fn(&T) -> (f64, f64)) -> String {
    let mut path = String::new();
    let mut connected = false;
    for (index, point) in samples.iter().enumerate() {
        let Some(p) = point else {
            connected = false;
            continue;
        };
        let (x, y) = coordinates(p);
        if !path.is_empty() {
            path.push(' ');
        }
        if connected {
            let _ = write!(path, "L {x:.3} {y:.3}");
        } else if samples.get(index + 1).is_some_and(Option::is_some) {
            let _ = write!(path, "M {x:.3} {y:.3}");
        } else {
            let _ = write!(path, "M {x:.3} {:.3} L {x:.3} {:.3}", y - 1.5, y + 1.5);
        }
        connected = true;
    }
    path
}

#[test]
fn observed_ranks_keep_real_values_and_the_newest_tied_request() {
    let rows = vec![(9., 7), (0., 6), (-3., 4), (0., 2), (9., 1)];
    assert_eq!(
        observed_quartiles(rows).collect::<Vec<_>>(),
        [(0., 2), (0., 2), (9., 1)]
    );
    assert_eq!(observed_quartiles(Vec::<(f64, usize)>::new()).count(), 0);
}
