//! Render only the selected typed traces. This platform lives on one export
//! thread, creates no native window and installs no event-loop proxy.
use super::{ChartOptions, Snapshot};
use crate::live_workbench::plot;
use crate::{localize_measurement, MonitorSheet, ReadingState, WatchPanel};
use slint::platform::{software_renderer::MinimalSoftwareWindow, Platform, WindowAdapter};
use slint::{ComponentHandle, Model, ModelRc, PhysicalSize, VecModel};
use std::rc::Rc;

struct ChartSurface;

impl Platform for ChartSurface {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(Default::default()))
    }
}

const WIDTH: u32 = 1560;

pub(super) fn encode(input: &Snapshot, options: ChartOptions) -> Option<Vec<u8>> {
    let count = input.lanes.len();
    if !input.visible_only
        || count == 0
        || count > input.view.per_page()
        || count != options.labels.len()
    {
        return None;
    }
    slint::platform::set_platform(Box::new(ChartSurface)).ok()?;
    let sheet = MonitorSheet::new().ok()?;
    slint::select_bundled_translation(options.language.locale()).ok()?;
    // Snapshot already restricted the lanes. Keep the visual key while
    // projecting the same time range using only the selected evidence.
    sheet.set_first_line(input.view.isolated.max(1) as i32);
    let mut view = input.view;
    view.isolated = 0;
    // The sheet prints all lanes and the interval table. It has no
    // interactive detail overlay, so skip that additional projection.
    view.interval_row = 0;
    // Build the printed coverage and plot from the same bounded window.
    // Missing positions are not sensor values and never enter the mean.
    let windows = input
        .lanes
        .iter()
        .map(|lane| plot::window(&input.history, lane, options.units, view.limit()))
        .collect::<Vec<_>>();
    let peaks = windows
        .iter()
        .map(|window| window.as_deref().and_then(plot::export_changes))
        .collect::<Vec<_>>();
    let (mut rows, span) =
        plot::project_windows(&input.lanes, windows, &view, input.now, false, None);
    if (view.mode == 1 && view.cursor != 0 && span.cursor_time.is_empty())
        || (view.pinned_at.is_some() && span.time_pin.time.is_empty())
        || rows.iter().any(|r| r.status == ReadingState::Invalid)
        || !rows.iter().any(|r| r.count > 0)
    {
        return None;
    }
    for ((row, (title, source)), peak) in rows.iter_mut().zip(options.labels).zip(peaks) {
        let mut slots = vec![true; (row.count + row.gaps) as usize];
        for index in row.missing_positions.iter() {
            *slots.get_mut(index as usize)? = false;
        }
        if slots.iter().filter(|valid| **valid).count() != row.count as usize {
            return None;
        }
        if let Some((peak, levels)) = peak {
            if levels.len() + 1 != slots.len() {
                return None;
            }
            row.export_levels = ModelRc::new(VecModel::from(levels));
            if slots.get(peak.index..=peak.index + 1)? != [true, true] {
                return None;
            }
            plot::export_peak(row, peak);
        }
        row.export_slots = ModelRc::new(VecModel::from(slots));
        row.title = title.into();
        row.source = source.into();
    }
    let panel = sheet.global::<WatchPanel>();
    let index = options.language.index();
    panel.on_number(move |text| localize_measurement(text, index));
    panel.set_synthetic(input.simulated);
    panel.set_stacked(input.view.stacked() && count > 1);
    panel.set_common_ticks(super::super::presentation::common_ticks(&rows));
    panel.set_traces(ModelRc::new(VecModel::from(rows)));
    panel.set_mode(input.view.mode);
    panel.set_span(span.span.into());
    panel.set_time_ticks(span.ticks);
    panel.set_time_pin(span.time_pin);
    panel.set_cursor_time(span.cursor_time);
    panel.set_cursor_x(span.cursor_x);
    panel.set_window_index(input.view.window as i32);
    panel.set_cursor(input.view.cursor as i32);
    panel.set_inspecting(input.view.inspecting());
    sheet.set_requested(
        input
            .selected_utc
            .trim_end_matches('Z')
            .replace('T', " ")
            .into(),
    );
    let height = if input.view.mode == 1 {
        570 + count as u32 * 28
    } else if count == 2 {
        454
    } else {
        // A single series can use the entire sheet without compressing
        // the vertical differences into one half-height row.
        714
    };
    let table_height = if panel.get_time_pin().show_table {
        14 + (count as u32 + 1) * 32
    } else {
        0
    };
    // Reserve the summary below the existing sheet, preserving the chart geometry.
    let height = height + table_height + sheet.get_summary_height() as u32;
    sheet.window().set_size(PhysicalSize::new(WIDTH, height));
    sheet.show().ok()?;
    let pixels = sheet.window().take_snapshot();
    sheet.hide().ok()?;
    let pixels = pixels.ok()?;
    if pixels.width() != WIDTH || pixels.height() != height {
        return None;
    }
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, WIDTH, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .add_text_chunk("Software".into(), "OBDium Slint".into())
        .ok()?;
    encoder
        .add_text_chunk("Origin".into(), input.origin().into())
        .ok()?;
    encoder
        .add_text_chunk("SelectedUTC".into(), input.selected_utc.clone())
        .ok()?;
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(pixels.as_bytes()).ok()?;
    writer.finish().ok()?;
    Some(output)
}
