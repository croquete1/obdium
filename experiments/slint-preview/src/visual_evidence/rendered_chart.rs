//! Evidence for the isolated chart benchmark. Never used by a live session.
use super::PreviewWindow;
use slint::{Color, ComponentHandle, Model, Rgba8Pixel, SharedPixelBuffer};
use std::hash::{DefaultHasher, Hasher};
use std::io;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RenderedChart {
    pub card: u64,
    pub trace: u64,
}

fn pixel_range(offset: f32, extent: f32, scale: f32, limit: u32) -> io::Result<Range<usize>> {
    let start = (offset * scale).round();
    let end = ((offset + extent) * scale).round();
    if !start.is_finite() || !end.is_finite() || start < 0. || end > limit as f32 || start >= end {
        return Err(io::Error::other("Chart bounds exceed the visible image"));
    }
    Ok(start as usize..end as usize)
}

fn matches(pixel: &Rgba8Pixel, color: Color) -> bool {
    pixel.a == 255 && pixel.r == color.red() && pixel.g == color.green() && pixel.b == color.blue()
}

pub(super) fn observe(
    ui: &PreviewWindow,
    image: &SharedPixelBuffer<Rgba8Pixel>,
    expected_gaps: usize,
) -> io::Result<RenderedChart> {
    let window = ui.window();
    let size = window.size();
    if !window.is_visible()
        || ui.get_workbench_page() != 1
        || !ui.get_live_chart_fits()
        || ui.get_live_trend_count() != 1
        || image.width() != size.width
        || image.height() != size.height
    {
        return Err(io::Error::other(format!(
            "Expected a visible live chart ({} series, top {}, height {}, viewport {} + {}, fits {})",
            ui.get_live_trend_count(),
            ui.get_live_chart_top(),
            ui.get_live_chart_height(),
            ui.get_live_viewport_top(),
            ui.get_live_viewport_height(),
            ui.get_live_chart_fits()
        )));
    }

    let scale = window.scale_factor();
    let x = pixel_range(
        ui.get_live_chart_left(),
        ui.get_live_chart_width(),
        scale,
        size.width,
    )?;
    let y = pixel_range(
        ui.get_live_chart_top(),
        ui.get_live_chart_height(),
        scale,
        size.height,
    )?;
    let ink = ui.get_live_chart_ink().color();
    let gap = ui.get_live_chart_gap().color();
    let mut card = DefaultHasher::new();
    let mut trace = DefaultHasher::new();
    let mut ink_columns = vec![false; x.len()];
    let mut gap_columns = vec![false; x.len()];
    let pitch = image.width() as usize;

    // Check the whole card, then its actual stroke and gap marks separately.
    // Label changes, an animated toolbar and the capacity image cannot stand
    // in for a missing reading. None of this work is in the timed region.
    for row in y.clone() {
        let start = row * pitch + x.start;
        let end = row * pitch + x.end;
        card.write(&image.as_bytes()[4 * start..4 * end]);
        for (col, pixel) in image.as_slice()[start..end].iter().enumerate() {
            if matches(pixel, ink) {
                ink_columns[col] = true;
                trace.write_usize((row - y.start) * x.len() + col);
            } else if matches(pixel, gap) {
                gap_columns[col] = true;
            }
        }
    }

    let mut gaps = 0;
    let mut inside = false;
    for (col, marked) in gap_columns.into_iter().enumerate() {
        if marked && !inside {
            gaps += 1;
            trace.write_usize(col);
        }
        inside = marked;
    }
    // Every shared trace begins with two adjacent readings. After the
    // first update a real segment must span more than any isolated marker
    // (up to 12 logical pixels), even when all labels and dots are intact.
    let first = ui
        .get_live_trends()
        .row_data(0)
        .is_some_and(|row| row.marks.positions == 1);
    let required = if first {
        1
    } else {
        (24. * scale).ceil() as usize
    };
    let span = ink_columns
        .split(|marked| !marked)
        .map(<[bool]>::len)
        .max()
        .unwrap_or(0);
    if span < required || gaps != expected_gaps {
        return Err(io::Error::other(format!(
            "Live trace spans {span} columns, need {required}. Expected {expected_gaps} gap marks, saw {gaps}"
        )));
    }
    Ok(RenderedChart {
        card: card.finish(),
        trace: trace.finish(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_snapshot_bounds_reject_missing_clipped_and_nonfinite_regions() {
        assert_eq!(pixel_range(3., 25., 1.25, 35).unwrap(), 4..35);
        for (start, width, scale) in [
            (-1., 30., 1.),
            (35., 1., 1.),
            (4., 0., 1.),
            (0., 34., 1.5),
            (0., 30., f32::NAN),
            (0., f32::INFINITY, 1.),
        ] {
            assert!(pixel_range(start, width, scale, 35).is_err());
        }
    }

    #[test]
    fn live_chart_benchmark_requires_both_ink_and_gap_markers_inside_the_plot() {
        let ui = crate::test_window::headless_window();
        ui.window().set_size(slint::LogicalSize::new(960., 540.));
        ui.invoke_prepare_visual_evidence(1, 2, false, false, true);
        ui.set_benchmark_live_chart(true);
        super::super::populate_chart(&ui).unwrap();
        ui.show().unwrap();
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        ui.invoke_show_live_chart_evidence();
        let image = ui.window().take_snapshot().unwrap();
        observe(&ui, &image, 1).unwrap();
        assert!(observe(&ui, &image, 0).is_err());
        assert!(observe(&ui, &image, 2).is_err());
        for hidden in [ui.get_live_chart_ink(), ui.get_live_chart_gap()] {
            let mut covered = image.clone();
            for pixel in covered.make_mut_slice() {
                if matches(pixel, hidden.color()) {
                    *pixel = Rgba8Pixel::default();
                }
            }
            assert!(observe(&ui, &covered, 1).is_err());
        }
        observe(&ui, &image, 1).unwrap();
        // Keep the labels, samples, last-point marker and gap. Only the
        // actual path is missing. A label-only or dot-only proof must fail.
        let mut row = ui.get_live_trends().row_data(0).unwrap();
        row.commands = Default::default();
        ui.set_live_trends(slint::ModelRc::new(slint::VecModel::from(vec![row])));
        let dots_only = ui.window().take_snapshot().unwrap();
        assert!(
            observe(&ui, &dots_only, 1).is_err(),
            "markers are not a line"
        );
        ui.invoke_prepare_visual_evidence(3, 2, false, false, false);
        assert!(observe(&ui, &image, 1).is_err());
        ui.hide().unwrap();
    }

    #[test]
    fn live_chart_benchmark_rejects_an_empty_or_hidden_plot() {
        let ui = crate::test_window::headless_window();
        ui.window().set_size(slint::LogicalSize::new(960., 540.));
        ui.invoke_prepare_visual_evidence(1, 2, false, false, true);
        ui.show().unwrap();
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        assert!(observe(&ui, &image, 0).is_err());
        ui.hide().unwrap();
        assert!(observe(&ui, &image, 0).is_err());
    }
}
