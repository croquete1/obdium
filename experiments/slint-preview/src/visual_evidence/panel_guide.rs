//! Read the gap marker from the rendered key, outside the chart itself.
use super::{apply_ui_language, verify_viewport, LogicalSize, PreviewWindow, UiLanguage};
use crate::test_window::headless_window;
use slint::{ComponentHandle, Model};

fn show(page: i32, fixture: &str, theme: i32, size: (u32, u32)) -> PreviewWindow {
    let ui = headless_window();
    crate::configure_measurements(&ui);
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    ui.invoke_prepare_visual_evidence(page, theme, true, true, false);
    if page == 5 {
        crate::live_workbench::playback::visual_fixture(&ui, fixture, true).unwrap();
    } else {
        crate::live_workbench::visual_fixture(&ui, fixture).unwrap();
    }
    ui.window()
        .set_size(LogicalSize::new(size.0 as f32, size.1 as f32));
    ui.show().unwrap();
    slint::platform::update_timers_and_animations();
    verify_viewport(&ui).unwrap();
    ui
}

fn assert_side_key(ui: &PreviewWindow, ink: [u8; 4], fourth: [u8; 4]) {
    let image = ui.window().take_snapshot().unwrap();
    let width = image.width() as usize;
    let height = image.height() as usize;
    let pixels = image.as_bytes().as_chunks::<4>().0;
    // Find the fourth numbered series in the area common to both
    // sidebar widths, excluding every curve in the chart viewport.
    let last_source = pixels
        .chunks_exact(width)
        .rposition(|line| line[210..456].contains(&fourth))
        .expect("fourth source in the readings pane");
    // Only the gap marker has a solid eight by three pixel base.
    let has_key = (last_source + 1..height - 2).any(|y| {
        (210..448).any(|x| {
            let at = y * width + x;
            pixels[at] == ink
                && (0..3).all(|row| {
                    let start = at + row * width;
                    pixels[start..start + 8] == [ink; 8]
                })
        })
    });
    assert!(has_key, "missing visible gap key at {width} × {height}");
}

#[test]
fn the_live_grid_explains_missing_measurements_beside_the_four_readings() {
    let ui = show(1, "monitor-export", 1, (1440, 880));
    assert_side_key(&ui, [0x87, 0x55, 0x1d, 255], [0xa4, 0x38, 0x38, 255]);
    ui.hide().unwrap();
}

#[test]
fn a_pending_request_keeps_the_graph_key_and_cancel_action_visible() {
    let ui = show(1, "monitor-session-pending", 2, (960, 540));
    assert_side_key(&ui, [0xf2, 0xbf, 0x75, 255], [0xf2, 0xa5, 0xa4, 255]);
    assert!(ui.get_cancel_available());
    ui.hide().unwrap();
}

#[test]
fn the_timeline_keeps_the_plot_key_below_the_clock_and_all_four_sources() {
    let ui = show(5, "playback-session", 1, (960, 540));
    assert_side_key(&ui, [0x87, 0x55, 0x1d, 255], [0xa4, 0x38, 0x38, 255]);
    let panel = ui.global::<crate::PlaybackPanel>();
    assert_eq!(panel.get_plot().traces.row_count(), 4);
    assert_eq!(panel.get_elapsed(), "00:42,000");
    assert!(!panel.get_playing());
    ui.hide().unwrap();
}
