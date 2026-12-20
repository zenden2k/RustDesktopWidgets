use crate::config::Language;
use anyhow::Result;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

pub enum TrayAction {
    Settings,
    Log,
    Quit,
}
pub struct Tray {
    _icon: TrayIcon,
    settings: MenuItem,
    log: MenuItem,
    quit: MenuItem,
}
impl Tray {
    pub fn new(lang: Language) -> Result<Self> {
        let menu = Menu::new();
        let settings = MenuItem::new("Settings", true, None);
        let log = MenuItem::new("Log", true, None);
        let quit = MenuItem::new("Quit", true, None);
        menu.append_items(&[&settings, &log, &PredefinedMenuItem::separator(), &quit])?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("Desktop Widgets")
            .with_icon(make_icon()?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()?;
        let tray = Self {
            _icon: icon,
            settings,
            log,
            quit,
        };
        tray.set_language(lang);
        Ok(tray)
    }
    pub fn set_language(&self, lang: Language) {
        self.settings.set_text(lang.text("Settings", "Настройки"));
        self.log.set_text(lang.text("Event log", "Журнал событий"));
        self.quit.set_text(lang.text("Quit", "Выход"));
    }
    pub fn actions(&self) -> Vec<TrayAction> {
        MenuEvent::receiver()
            .try_iter()
            .filter_map(|e| {
                if &e.id == self.settings.id() {
                    Some(TrayAction::Settings)
                } else if &e.id == self.log.id() {
                    Some(TrayAction::Log)
                } else if &e.id == self.quit.id() {
                    Some(TrayAction::Quit)
                } else {
                    None
                }
            })
            .collect()
    }
}
fn icon_pixels() -> Vec<u8> {
    let mut pixels = vec![0u8; 32 * 32 * 4];
    for y in 0..32usize {
        for x in 0..32usize {
            let inside = (3..29).contains(&x)
                && (3..29).contains(&y)
                && (x.abs_diff(16) < 11 || y.abs_diff(16) < 11);
            if !inside {
                continue;
            }
            let bar = ((7..12).contains(&x) && (17..25).contains(&y))
                || ((14..19).contains(&x) && (12..25).contains(&y))
                || ((21..26).contains(&x) && (7..25).contains(&y));
            let i = (y * 32 + x) * 4;
            pixels[i..i + 4].copy_from_slice(if bar {
                &[242, 249, 255, 255]
            } else {
                &[43, 99, 183, 255]
            });
        }
    }
    pixels
}

pub fn app_icon() -> slint::Image {
    slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
        &icon_pixels(),
        32,
        32,
    ))
}
fn make_icon() -> Result<Icon> {
    Ok(Icon::from_rgba(icon_pixels(), 32, 32)?)
}
