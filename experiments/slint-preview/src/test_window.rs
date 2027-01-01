//! Slint input and rendering helpers shared by the UI and session tests.
use crate::PreviewWindow;
use slint::platform::{
    software_renderer::MinimalSoftwareWindow, Platform, WindowAdapter, WindowEvent,
};
use slint::ComponentHandle;
use std::rc::Rc;

struct Headless;

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(Default::default()))
    }
}

pub(crate) fn headless_window() -> PreviewWindow {
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    PreviewWindow::new().unwrap()
}

/// Keep unrelated UI animations on the same frame during pixel comparisons.
/// Input dispatch and rendering still use the regular software window.
pub(crate) fn fixed_frame_window() -> PreviewWindow {
    struct FixedFrame;
    impl Platform for FixedFrame {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Headless.create_window_adapter()
        }

        fn duration_since_start(&self) -> std::time::Duration {
            std::time::Duration::ZERO
        }
    }
    slint::platform::set_platform(Box::new(FixedFrame)).unwrap();
    PreviewWindow::new().unwrap()
}

pub(crate) fn click_at(ui: &PreviewWindow, x: f32, y: f32) {
    use slint::platform::PointerEventButton;
    let position = slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    slint::platform::update_timers_and_animations();
}

pub(crate) fn press_key(ui: &PreviewWindow, text: slint::SharedString) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    slint::platform::update_timers_and_animations();
}
