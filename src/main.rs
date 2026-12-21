#![windows_subsystem = "windows"]
mod app;
mod config;
mod desktop_window;
mod event_log;
mod keenetic;
mod layered_surface;
mod localization;
mod performance;
mod platform;
mod telemetry;
mod theme;
mod tray;
mod widgets;

slint::include_modules!();

const APP_NAME: &str = "Rust Desktop Widgets";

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
    fn bundled_language_switch_updates_existing_and_new_windows() {
        use crate::localization::Language;

        i_slint_backend_testing::init_no_event_loop();
        let settings = SettingsWindow::new().unwrap();
        slint::select_bundled_translation(Language::Russian.locale()).unwrap();
        let log = LogWindow::new().unwrap();

        for language in [Language::Russian, Language::English, Language::Russian] {
            slint::select_bundled_translation(language.locale()).unwrap();
            settings.set_language(language.index());
            assert!(
                ElementHandle::find_by_accessible_label(&settings, language.text("Widgets"))
                    .next()
                    .is_some()
            );
            assert!(
                ElementHandle::find_by_accessible_label(&log, language.text("Full text"))
                    .next()
                    .is_some()
            );
            assert_eq!(Language::English.text("Event log"), "Event log");
            assert_eq!(Language::Russian.text("Event log"), "Журнал событий");
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn log_switches_between_selectable_cards_and_full_text() {
        use slint::{LogicalPosition, platform::WindowEvent};

        set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        })))
        .unwrap();
        let log = LogWindow::new().unwrap();
        log.set_p(theme::palette(config::Theme::Ocean));
        log.set_entries(widgets::model(vec![LogRow {
            time: "2026-12-20 12:00:00".into(),
            widget: "Test widget".into(),
            level: "ERROR".into(),
            message: "Проверяем выделение текста".into(),
        }]));
        let full_text = "2026-12-20 12:00:00  ERROR  Test widget\nПроверяем выделение текста";
        log.set_log_text(full_text.into());
        log.window().set_size(LogicalSize::new(800.0, 560.0));
        log.show().unwrap();
        let record = ElementHandle::find_by_element_type_name(&log, "StyledText")
            .next()
            .unwrap();
        let position = record.absolute_position();
        let start = LogicalPosition::new(position.x + 2.0, position.y + 6.0);
        let end = LogicalPosition::new(position.x + 130.0, position.y + 6.0);
        let snapshot = log.window().take_snapshot().unwrap();
        assert!(
            snapshot
                .as_slice()
                .iter()
                .any(|pixel| { (pixel.r, pixel.g, pixel.b) == (0xef, 0x77, 0x70) })
        );
        log.window().dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button: PointerEventButton::Left,
        });
        log.window()
            .dispatch_event(WindowEvent::PointerMoved { position: end });
        log.window().dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button: PointerEventButton::Left,
        });
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        assert!(log.get_has_selection());

        slint::select_bundled_translation("en").unwrap();
        ElementHandle::find_by_accessible_label(&log, "Full text")
            .next()
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
        let text_view = ElementHandle::find_by_element_type_name(&log, "TextEdit")
            .next()
            .unwrap();
        assert_eq!(text_view.accessible_value().as_deref(), Some(full_text));
        let size = text_view.size();
        assert!(size.width > 600.0 && size.height > 300.0, "{size:?}");
        assert!(!log.get_has_selection());

        let position = text_view.absolute_position();
        let start = LogicalPosition::new(position.x + 14.0, position.y + 18.0);
        let end = LogicalPosition::new(position.x + 130.0, position.y + 18.0);
        log.window().dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button: PointerEventButton::Left,
        });
        log.window()
            .dispatch_event(WindowEvent::PointerMoved { position: end });
        log.window().dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button: PointerEventButton::Left,
        });
        assert!(log.get_has_selection());

        ElementHandle::find_by_accessible_label(&log, "Cards")
            .next()
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
        assert!(
            ElementHandle::find_by_accessible_label(&log, "Full text")
                .next()
                .is_some()
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn log_scrollbars_follow_every_palette_and_allow_scrolling() {
        use slint::{LogicalPosition, platform::WindowEvent};

        set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        })))
        .unwrap();
        let log = LogWindow::new().unwrap();
        slint::select_bundled_translation("en").unwrap();
        log.set_entries(widgets::model(
            (0..2000)
                .map(|index| LogRow {
                    time: "12:00:00".into(),
                    widget: "Test widget".into(),
                    level: "INFO".into(),
                    message: format!("Event {index}").into(),
                })
                .collect(),
        ));
        log.set_log_text("12:00:00  INFO  Test widget\nEvent\n\n".repeat(2000).into());
        log.window().set_size(LogicalSize::new(800.0, 560.0));
        log.show().unwrap();

        let assert_palette = |theme| {
            let palette = theme::palette(theme);
            log.set_theme(theme.index());
            log.set_p(palette.clone());
            let snapshot = log.window().take_snapshot().unwrap();
            let width = snapshot.width() as usize;
            let pixels = snapshot.as_slice();
            for color in [palette.track, palette.scrollbar_thumb] {
                assert!(
                    pixels.chunks_exact(width).skip(90).take(450).any(|row| {
                        row[width - 48..width - 10].iter().any(|pixel| {
                            (pixel.r, pixel.g, pixel.b)
                                == (color.red(), color.green(), color.blue())
                        })
                    }),
                    "Missing scrollbar color {color:?} for {theme:?}"
                );
            }
        };

        for theme in config::Theme::ALL {
            assert_palette(theme);
        }

        let visible_indices = || {
            let cards: Vec<_> = ElementHandle::find_by_element_type_name(&log, "LogCard")
                .map(|card| card.accessible_item_index().unwrap())
                .collect();
            assert!(!cards.is_empty() && cards.len() < 20, "{cards:?}");
            cards
        };
        assert_eq!(visible_indices()[0], 0);
        let first = ElementHandle::find_by_element_type_name(&log, "StyledText")
            .next()
            .unwrap();
        let position = first.absolute_position();
        let start = LogicalPosition::new(position.x + 2.0, position.y + 6.0);
        let end = LogicalPosition::new(position.x + 110.0, position.y + 6.0);
        log.window().dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button: PointerEventButton::Left,
        });
        log.window()
            .dispatch_event(WindowEvent::PointerMoved { position: end });
        log.window().dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button: PointerEventButton::Left,
        });
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        assert!(log.get_has_selection());
        log.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(position.x + 30.0, position.y + 20.0),
            delta_x: 0.0,
            delta_y: -160.0,
        });
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
        assert!(visible_indices()[0] > 0);
        assert!(!log.get_has_selection());

        let bar = ElementHandle::find_by_element_type_name(&log, "ThemedScrollBar")
            .find(|bar| bar.size().width == 14.0 && bar.absolute_position().x > 760.0)
            .unwrap();
        let bar_position = bar.absolute_position();
        let bottom = LogicalPosition::new(
            bar_position.x + 7.0,
            bar_position.y + bar.size().height - 5.0,
        );
        log.window().dispatch_event(WindowEvent::PointerPressed {
            position: bottom,
            button: PointerEventButton::Left,
        });
        log.window().dispatch_event(WindowEvent::PointerReleased {
            position: bottom,
            button: PointerEventButton::Left,
        });
        assert_eq!(visible_indices().last(), Some(&1999));

        log.window().dispatch_event(WindowEvent::PointerPressed {
            position: bottom,
            button: PointerEventButton::Left,
        });
        let middle = LogicalPosition::new(bottom.x, bar_position.y + bar.size().height / 2.0);
        log.window()
            .dispatch_event(WindowEvent::PointerMoved { position: middle });
        log.window().dispatch_event(WindowEvent::PointerReleased {
            position: middle,
            button: PointerEventButton::Left,
        });
        let indices = visible_indices();
        assert!(indices[0] > 0 && *indices.last().unwrap() < 1999);

        ElementHandle::find_by_accessible_label(&log, "Full text")
            .next()
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
        for theme in config::Theme::ALL {
            assert_palette(theme);
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn log_reclaims_scrollbar_space_when_content_fits() {
        i_slint_backend_testing::init_no_event_loop();
        let log = LogWindow::new().unwrap();
        slint::select_bundled_translation("en").unwrap();
        log.set_p(theme::palette(config::Theme::Light));
        log.window().set_size(LogicalSize::new(800.0, 560.0));
        let set_entries = |log: &LogWindow, count| {
            log.set_entries(widgets::model(
                (0..count)
                    .map(|index| LogRow {
                        time: "12:00:00".into(),
                        widget: "Test widget".into(),
                        level: "INFO".into(),
                        message: format!("Event {index}").into(),
                    })
                    .collect(),
            ));
            log.set_log_text("Event\n".repeat(count).into());
        };
        log.set_filters(widgets::model(vec![
            "All widgets".into(),
            "Test widget".into(),
        ]));
        log.set_selected(1);
        set_entries(&log, 1);
        let weak = log.as_weak();
        log.on_filter(move |index| {
            if let Some(log) = weak.upgrade() {
                set_entries(&log, if index == 0 { 2000 } else { 1 });
            }
        });
        log.show().unwrap();

        let select_filter = |label| {
            ElementHandle::find_by_element_type_name(&log, "ComboBox")
                .next()
                .unwrap()
                .mock_single_click(PointerEventButton::Left);
            ElementHandle::find_by_accessible_label(&log, label)
                .next()
                .unwrap()
                .mock_single_click(PointerEventButton::Left);
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        };

        let card_width = || {
            ElementHandle::find_by_element_type_name(&log, "LogCard")
                .next()
                .unwrap()
                .size()
                .width
        };
        let full_card_width = 800.0 - 2.0 * (18.0 + 8.0);
        assert_eq!(card_width(), full_card_width);
        select_filter("All widgets");
        assert_eq!(log.get_selected(), 0);
        assert_eq!(card_width(), full_card_width - 14.0);
        assert!(ElementHandle::find_by_element_type_name(&log, "LogCard").count() < 20);
        select_filter("Test widget");
        assert_eq!(log.get_selected(), 1);
        assert_eq!(card_width(), full_card_width);

        ElementHandle::find_by_accessible_label(&log, "Full text")
            .next()
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
        let input_width = || {
            ElementHandle::find_by_element_type_name(&log, "TextInput")
                .next()
                .unwrap()
                .size()
                .width
        };
        let full_input_width = 800.0 - 2.0 * (18.0 + 12.0);
        assert_eq!(input_width(), full_input_width);
        select_filter("All widgets");
        assert_eq!(input_width(), full_input_width - 14.0);
        select_filter("Test widget");
        assert_eq!(input_width(), full_input_width);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn log_filter_can_select_an_item_after_scrolling_the_popup() {
        set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        })))
        .unwrap();
        let log = LogWindow::new().unwrap();
        slint::select_bundled_translation("en").unwrap();
        let palette = theme::palette(config::Theme::Ocean);
        log.set_p(palette.clone());
        log.set_filters(widgets::model(
            (0..12)
                .map(|index| format!("Filter {index}").into())
                .collect(),
        ));
        log.set_selected(0);
        log.window().set_size(LogicalSize::new(800.0, 560.0));
        log.show().unwrap();
        let selection = std::rc::Rc::new(std::cell::Cell::new(-1));
        let selected = selection.clone();
        log.on_filter(move |index| selected.set(index));

        let combo = ElementHandle::find_by_element_type_name(&log, "ComboBox")
            .next()
            .unwrap();
        combo.mock_single_click(PointerEventButton::Left);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        assert_eq!(combo.accessible_expanded(), Some(true));
        let scrolling_item_width = ElementHandle::find_by_accessible_label(&log, "Filter 1")
            .next()
            .unwrap()
            .size()
            .width;
        let bar = ElementHandle::find_by_element_type_name(&log, "ThemedScrollBar")
            .find(|bar| bar.size().width == 14.0 && bar.size().height == 248.0)
            .unwrap();
        let snapshot = log.window().take_snapshot().unwrap();
        let track = palette.track;
        let bar_x = (combo.absolute_position().x + bar.absolute_position().x + 7.0) as usize;
        let bar_y = (combo.absolute_position().y + bar.absolute_position().y) as usize;
        assert!(
            snapshot
                .as_slice()
                .chunks_exact(snapshot.width() as usize)
                .skip(bar_y)
                .take(bar.size().height as usize)
                .any(|row| (row[bar_x].r, row[bar_x].g, row[bar_x].b)
                    == (track.red(), track.green(), track.blue()))
        );
        ElementHandle::find_by_accessible_label(&log, "Filter 0")
            .next()
            .unwrap()
            .scroll(0.0, -1000.0);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
        ElementHandle::find_by_accessible_label(&log, "Filter 11")
            .next()
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
        assert_eq!(selection.get(), 11);
        assert_eq!(combo.accessible_expanded(), Some(false));

        log.set_filters(widgets::model(vec!["First".into(), "Second".into()]));
        log.set_selected(0);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        combo.mock_single_click(PointerEventButton::Left);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        assert_eq!(
            ElementHandle::find_by_accessible_label(&log, "Second")
                .next()
                .unwrap()
                .size()
                .width,
            scrolling_item_width + 14.0
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn add_widget_button_centers_icon_and_label_and_uses_palette_accent() {
        set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        })))
        .unwrap();
        let settings = SettingsWindow::new().unwrap();
        slint::select_bundled_translation("en").unwrap();
        settings.set_p(theme::palette(config::Theme::Light));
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
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));

        for (language, label) in [
            ("en", "Add widget"),
            ("ru", "Добавить виджет"),
            ("en", "Add widget"),
        ] {
            slint::select_bundled_translation(language).unwrap();
            for theme in config::Theme::ALL {
                let palette = theme::palette(theme);
                settings.set_p(palette.clone());
                i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
                let button = ElementHandle::find_by_accessible_label(&settings, label)
                    .next()
                    .unwrap();
                let text = button
                    .query_descendants()
                    .match_id("Action::action-label")
                    .find_first()
                    .unwrap();
                let icon = button
                    .query_descendants()
                    .match_id("Action::action-icon")
                    .find_first()
                    .unwrap();
                let position = button.absolute_position();
                let size = button.size();
                let text_position = text.absolute_position();
                let text_size = text.size();
                let icon_position = icon.absolute_position();
                let center = position.x + size.width / 2.0;
                let content_center = (icon_position.x + text_position.x + text_size.width) / 2.0;
                assert!((center - content_center).abs() <= 1.0);
                assert!((text_position.x - icon_position.x - icon.size().width - 7.0).abs() <= 1.0);
                assert!(
                    (position.y + size.height / 2.0 - text_position.y - text_size.height / 2.0)
                        .abs()
                        <= 1.0
                );

                let snapshot = settings.window().take_snapshot().unwrap();
                let accent = palette.accent;
                let icon_area = position.x as usize + 1..text_position.x as usize;
                let icon_rows: Vec<_> = snapshot
                    .as_slice()
                    .chunks_exact(snapshot.width() as usize)
                    .enumerate()
                    .skip(position.y as usize + 1)
                    .take(size.height as usize - 2)
                    .filter(|(_, row)| {
                        row[icon_area.clone()].iter().any(|pixel| {
                            (pixel.r, pixel.g, pixel.b)
                                == (accent.red(), accent.green(), accent.blue())
                        })
                    })
                    .map(|(y, _)| y)
                    .collect();
                assert!(
                    !icon_rows.is_empty(),
                    "Missing plus icon color for {theme:?}"
                );
                let icon_center =
                    (*icon_rows.first().unwrap() as f32 + *icon_rows.last().unwrap() as f32 + 1.0)
                        / 2.0;
                assert!(
                    (icon_center - (position.y + size.height / 2.0)).abs() <= 1.0,
                    "Plus icon is not vertically centered for {theme:?}"
                );
            }
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn add_widget_menu_activates_each_type() {
        i_slint_backend_testing::init_no_event_loop();
        let settings = SettingsWindow::new().unwrap();
        slint::select_bundled_translation("en").unwrap();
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
            let button = action("Add widget");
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
        slint::select_bundled_translation("en").unwrap();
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
    fn settings_reclaim_scrollbar_space_when_content_fits() {
        i_slint_backend_testing::init_no_event_loop();
        let settings = SettingsWindow::new().unwrap();
        slint::select_bundled_translation("en").unwrap();
        settings.set_p(theme::palette(config::Theme::Light));
        settings.set_selected(0);
        settings.set_kind(2);
        let set_widgets = |count| {
            settings.set_widgets(widgets::model(
                (0..count)
                    .map(|index| WidgetListItem {
                        name: format!("Widget {index}").into(),
                        detail: "Details".into(),
                        enabled: true,
                    })
                    .collect(),
            ));
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        };
        set_widgets(1);
        settings.window().set_size(LogicalSize::new(920.0, 620.0));
        settings.show().unwrap();
        ElementHandle::find_by_element_type_name(&settings, "Action")
            .find(|element| {
                element
                    .accessible_label()
                    .is_some_and(|label| label == "Widgets")
            })
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));

        let log_button_right = || {
            let button = ElementHandle::find_by_accessible_label(&settings, "Log")
                .next()
                .unwrap();
            button.absolute_position().x + button.size().width
        };
        let full_right = log_button_right();
        set_widgets(12);
        assert_eq!(log_button_right(), full_right - 14.0);
        set_widgets(1);
        assert_eq!(log_button_right(), full_right);

        let field_width = || {
            ElementHandle::find_by_element_type_name(&settings, "LineEdit")
                .next()
                .unwrap()
                .size()
                .width
        };
        let narrow_width = field_width();
        settings.window().set_size(LogicalSize::new(920.0, 1100.0));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        assert_eq!(field_width(), narrow_width + 14.0);
        settings.window().set_size(LogicalSize::new(920.0, 620.0));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        assert_eq!(field_width(), narrow_width);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn settings_reset_parameter_scroll_when_widget_changes() {
        use slint::{LogicalPosition, platform::WindowEvent};

        i_slint_backend_testing::init_no_event_loop();
        let settings = SettingsWindow::new().unwrap();
        slint::select_bundled_translation("en").unwrap();
        settings.set_p(theme::palette(config::Theme::Light));
        settings.set_selected(0);
        settings.set_selected_id("1".into());
        settings.set_kind(2);
        settings.window().set_size(LogicalSize::new(920.0, 620.0));
        settings.show().unwrap();
        ElementHandle::find_by_element_type_name(&settings, "Action")
            .find(|element| {
                element
                    .accessible_label()
                    .is_some_and(|label| label == "Widgets")
            })
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        let name_field = ElementHandle::find_by_element_type_name(&settings, "LineEdit")
            .next()
            .unwrap();
        let field_position = || {
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
            name_field.absolute_position()
        };
        let initial = field_position();
        let scroll = || {
            settings.window().dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(initial.x + 10.0, initial.y + 45.0),
                delta_x: 0.0,
                delta_y: -160.0,
            });
            assert!(field_position().y < initial.y);
        };

        scroll();
        let scrolled_y = field_position().y;
        settings.set_selected_id("1".into());
        settings.set_widget_name("Renamed".into());
        assert_eq!(field_position().y, scrolled_y);

        settings.set_selected(1);
        settings.set_selected_id("2".into());
        assert_eq!(field_position().y, initial.y);

        scroll();
        settings.set_selected_id("3".into()); // Removal can replace a widget at the same index.
        assert_eq!(field_position().y, initial.y);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn transparency_field_follows_selected_widget_after_editing() {
        i_slint_backend_testing::init_no_event_loop();
        let settings = SettingsWindow::new().unwrap();
        slint::select_bundled_translation("en").unwrap();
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
