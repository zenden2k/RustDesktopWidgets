#![windows_subsystem = "windows"]
mod app;
mod config;
mod desktop_window;
mod event_log;
mod keenetic;
mod layered_surface;
mod performance;
mod platform;
mod telemetry;
mod theme;
mod tray;
mod widgets;

slint::include_modules!();

fn main() {
    if let Err(error) = run() {
        platform::show_error(&format!("{error:#}"));
    }
}
fn run() -> anyhow::Result<()> {
    let Some(_instance) = platform::InstanceGuard::acquire()? else {
        return Ok(());
    };
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(desktop_window::window_attributes)
        .select()?;
    let background = std::env::args().any(|arg| arg == "--background");
    let app = app::App::new(background)?;
    let timer = slint::Timer::default();
    let menu_timer = slint::Timer::default();
    let state = app.clone();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_secs(1),
        move || state.borrow_mut().tick(),
    );
    let state = app.clone();
    menu_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        move || state.borrow_mut().tray_tick(),
    );
    slint::run_event_loop_until_quit()?;
    Ok(())
}
#[cfg(test)]
mod ui_tests {
    use super::*;
    use i_slint_backend_testing::{ElementHandle, TestingBackend, TestingBackendOptions};
    use slint::{
        ComponentHandle, LogicalSize,
        platform::{PlatformError, PointerEventButton, set_platform},
    };
    #[cfg(debug_assertions)]
    #[test]
    fn add_widget_menu_activates_each_type() {
        i_slint_backend_testing::init_no_event_loop();
        let settings = SettingsWindow::new().unwrap();
        settings.set_ru(false);
        settings.set_p(theme::palette(config::Theme::Light));
        settings.window().set_size(LogicalSize::new(920.0, 700.0));
        settings.show().unwrap();
        let created = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let events = created.clone();
        settings.on_add(move |index| events.borrow_mut().push(index));
        let action = |label: &str| {
            ElementHandle::find_by_element_type_name(&settings, "Action")
                .find(|element| {
                    element
                        .accessible_label()
                        .is_some_and(|value| value == label)
                })
                .unwrap()
        };
        action("Widgets").mock_single_click(PointerEventButton::Left);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        for index in 0..3 {
            let button = action("Add widget  ▾");
            button.mock_single_click(PointerEventButton::Left);
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
            let items: Vec<_> =
                ElementHandle::find_by_element_type_name(&settings, "MenuItem").collect();
            assert_eq!(items.len(), 3);
            items[index].mock_single_click(PointerEventButton::Left);
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        }
        assert_eq!(*created.borrow(), vec![0, 1, 2]);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn choosing_each_system_theme_profile_emits_its_own_setting() {
        i_slint_backend_testing::init_no_event_loop();
        let settings = SettingsWindow::new().unwrap();
        settings.set_ru(false);
        settings.set_p(theme::palette(config::Theme::Light));
        settings.set_light_theme(config::Theme::Light.index());
        settings.set_dark_theme(config::Theme::Dark.index());
        settings.window().set_size(LogicalSize::new(860.0, 620.0));
        settings.show().unwrap();
        let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let events = changes.clone();
        settings
            .on_change_int(move |key, value| events.borrow_mut().push((key.to_string(), value)));
        for (label, key, expected) in [
            ("Light Windows theme: Ocean", "theme-light", 2),
            ("Dark Windows theme: Lavender", "theme-dark", 3),
        ] {
            let choice = ElementHandle::find_by_accessible_label(&settings, label)
                .next()
                .unwrap();
            let position = choice.absolute_position();
            let size = choice.size();
            assert!(position.y + size.height <= 620.0);
            choice.mock_single_click(PointerEventButton::Left);
            assert_eq!(changes.borrow().last(), Some(&(key.to_owned(), expected)));
        }
        assert_eq!(changes.borrow().len(), 2);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn transparency_field_follows_selected_widget_after_editing() {
        i_slint_backend_testing::init_no_event_loop();
        let settings = SettingsWindow::new().unwrap();
        settings.set_ru(false);
        settings.set_p(theme::palette(config::Theme::Light));
        settings.set_selected(0);
        settings.set_kind(0);
        settings.set_transparency(20);
        settings.window().set_size(LogicalSize::new(920.0, 700.0));
        settings.show().unwrap();
        ElementHandle::find_by_element_type_name(&settings, "Action")
            .find(|element| {
                element
                    .accessible_label()
                    .is_some_and(|label| label == "Widgets")
            })
            .unwrap()
            .mock_single_click(PointerEventButton::Left);

        let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let events = changes.clone();
        let weak = settings.as_weak();
        settings.on_change_int(move |key, value| {
            events.borrow_mut().push((key.to_string(), value));
            if key == "transparency" {
                weak.unwrap().set_transparency(value);
            }
        });
        let field = || {
            ElementHandle::find_by_element_type_name(&settings, "SpinBox")
                .find(|element| element.accessible_value_maximum() == Some(100.0))
                .unwrap()
        };
        let assert_value = |expected: &str| {
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
            assert_eq!(field().accessible_value().unwrap().as_str(), expected);
        };

        assert_value("20");
        field().set_accessible_value("35");
        assert_value("35");

        settings.set_selected(1);
        settings.set_transparency(70);
        assert_value("70");
        field().set_accessible_value("80");
        assert_value("80");

        settings.set_selected(0);
        settings.set_transparency(35);
        assert_value("35");
        assert_eq!(
            *changes.borrow(),
            vec![
                ("transparency".to_owned(), 35),
                ("transparency".to_owned(), 80)
            ]
        );
    }

    #[test]
    fn widget_outline_is_one_physical_pixel_on_all_four_sides() -> Result<(), PlatformError> {
        set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        })))
        .unwrap();
        let widget = WidgetWindow::new()?;
        widget.set_p(theme::palette(config::Theme::Light));
        widget.set_kind(2);
        widget.set_card_height(292);
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            widget
                .window()
                .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                    scale_factor: scale,
                });
            widget.window().set_size(slint::PhysicalSize::new(
                (348.0 * scale).round() as u32,
                (320.0 * scale).round() as u32,
            ));
            // The testing backend sets the buffer size without applying its scale factor.
            widget
                .window()
                .dispatch_event(slint::platform::WindowEvent::Resized {
                    size: LogicalSize::new(348.0, 320.0),
                });
            let snapshot = widget.window().take_snapshot()?;
            let (w, h) = (snapshot.width() as usize, snapshot.height() as usize);
            let margin = (14.0 * scale).round() as usize;
            let alpha = |x: usize, y: usize| snapshot.as_slice()[y * w + x].a;
            // The gradient ring is translucent; the next physical pixel is the opaque panel.
            let pairs = [
                (alpha(margin, h / 2), alpha(margin + 1, h / 2)),
                (alpha(w - margin - 1, h / 2), alpha(w - margin - 2, h / 2)),
                (alpha(w / 2, margin), alpha(w / 2, margin + 1)),
                (alpha(w / 2, h - margin - 1), alpha(w / 2, h - margin - 2)),
            ];
            assert!(
                pairs
                    .iter()
                    .all(|(edge, inside)| *edge > 0 && *edge < 255 && *inside == 255),
                "scale {scale}: {pairs:?}"
            );
        }
        Ok(())
    }
    #[test]
    fn rendered_widget_has_transparent_corners_and_soft_edges() -> Result<(), PlatformError> {
        set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        })))
        .unwrap();
        let widget = WidgetWindow::new()?;
        widget.set_p(theme::palette(config::Theme::Ocean));
        widget.set_kind(2);
        widget.set_card_height(292);
        widget.window().set_size(LogicalSize::new(348.0, 320.0));
        let snapshot = widget.window().take_snapshot()?;
        let pixels = snapshot.as_slice();
        assert_eq!(pixels[0].a, 0);
        assert!(pixels.iter().any(|pixel| pixel.a > 0 && pixel.a < 255));
        assert_eq!(
            pixels[(snapshot.height() / 2 * snapshot.width() + snapshot.width() / 2) as usize].a,
            255
        );
        Ok(())
    }
}
