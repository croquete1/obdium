//! Coordinates shared by standard PID plots and user-defined f64 readings.
use slint::SharedString;
use std::fmt::Write;
use std::time::Duration;

pub(crate) fn label(elapsed: Duration) -> SharedString {
    let text = format!("{}.{:09}", elapsed.as_secs(), elapsed.subsec_nanos());
    text.trim_end_matches('0').trim_end_matches('.').into()
}

pub(crate) fn position(elapsed: Duration, span: Duration) -> f64 {
    let fraction = if span.is_zero() {
        0.5
    } else {
        elapsed.as_secs_f64() / span.as_secs_f64()
    };
    2.0 + 96.0 * fraction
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
