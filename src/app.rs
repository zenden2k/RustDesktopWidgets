use crate::{
    LogRow, LogWindow, SettingsWindow, WidgetListItem,
    config::{Anchor, Config, ConfigStore, GraphMetric, Language, SystemTheme, Theme, WidgetKind},
    event_log::EventLog,
    keenetic::{self, ConnectionState},
    platform,
    telemetry::Monitor,
    theme,
    tray::{Tray, TrayAction},
    widgets::{self, WidgetInstance, model},
};
use anyhow::Result;
use slint::{ComponentHandle, SharedString};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub struct App {
    config: Config,
    system_theme: SystemTheme,
    store: ConfigStore,
    settings: SettingsWindow,
    log_window: LogWindow,
    tray: Tray,
    monitor: Monitor,
    instances: HashMap<u64, WidgetInstance>,
    log: EventLog,
    filter_ids: Vec<u64>,
    filter: Option<u64>,
    selected: Option<usize>,
    displayed_log_revision: u64,
}
impl App {
    pub fn new(background: bool) -> Result<Rc<RefCell<Self>>> {
        let store = ConfigStore::new()?;
        let (mut config, first_launch, load_error) = match store.load() {
            Ok(Some(c)) => (c, false, None),
            Ok(None) => (Config::default(), true, None),
            Err(e) => (Config::default(), false, Some(e.to_string())),
        };
        config.autostart = platform::autostart_enabled();
        let system_theme = platform::system_theme().unwrap_or_default();
        let migrated_theme = config.migrate_theme(system_theme);
        let settings = SettingsWindow::new()?;
        let log_window = LogWindow::new()?;
        let font = platform::default_font_family();
        settings.set_ui_font(font.into());
        log_window.set_ui_font(font.into());
        let icon = crate::tray::app_icon();
        settings.set_app_icon(icon.clone());
        log_window.set_app_icon(icon);
        let tray = Tray::new(config.language)?;
        let event_log = EventLog::open(store.log_path());
        let mut app = Self {
            selected: (!config.widgets.is_empty()).then_some(0),
            config,
            system_theme,
            store,
            settings,
            log_window,
            tray,
            monitor: Monitor::start(),
            instances: HashMap::new(),
            log: event_log,
            filter_ids: vec![],
            filter: None,
            displayed_log_revision: 0,
        };
        app.log
            .push(0, false, "Application started", "Приложение запущено");
        if let Some(e) = load_error {
            app.log.push(
                0,
                true,
                format!("Could not load configuration: {e}"),
                format!("Не удалось загрузить настройки: {e}"),
            );
        }
        app.sync_settings(true);
        app.reconcile(true);
        if first_launch || migrated_theme {
            if app.store.save(&app.config).is_err() {
                app.error(
                    0,
                    "Could not save settings",
                    "Не удалось сохранить настройки",
                );
            }
            if first_launch && !background {
                app.settings.show()?;
            }
        }
        let app = Rc::new(RefCell::new(app));
        Self::wire(&app);
        Ok(app)
    }
    fn wire(app: &Rc<RefCell<Self>>) {
        let weak = Rc::downgrade(app);
        let settings = app.borrow().settings.clone_strong();
        let log = app.borrow().log_window.clone_strong();
        macro_rules! callback { ($component:ident, $handler:ident, ($($arg:ident),*) $body:expr) => {{ let weak = weak.clone(); $component.$handler(move |$($arg),*| { if let Some(app) = weak.upgrade() { let mut state = app.borrow_mut(); ($body)(&mut state); } }); }} }
        callback!(settings, on_select, (i) |a: &mut App| {
            let selected = a.valid_index(i);
            if a.selected != selected { a.selected = selected; a.sync_settings(true); }
        });
        callback!(settings, on_add, (i) |a: &mut App| {
            a.config.add_widget(i);
            a.selected = Some(a.config.widgets.len() - 1);
            let id = a.config.widgets.last().unwrap().id;
            a.log.push(id, false, "Widget created", "Виджет создан");
            a.changed(true);
        });
        callback!(settings, on_remove, () |a: &mut App| {
            if let Some(index) = a.selected {
                let w = a.config.widgets.remove(index);
                a.log.push(w.id, false, "Widget removed", "Виджет удалён");
                a.selected = if a.config.widgets.is_empty() {
                    None
                } else {
                    Some(index.min(a.config.widgets.len() - 1))
                };
                a.changed(true);
            }
        });
        callback!(settings, on_toggle_widget, (i, value) |a: &mut App| {
            if let Some(i) = a.valid_index(i) {
                a.config.widgets[i].kind.set_enabled(value);
                a.log_enable(a.config.widgets[i].id, value);
                a.changed(false);
            }
        });
        callback!(settings, on_change_int, (key, value) |a: &mut App| {
            a.change_int(key.as_str(), value);
        });
        callback!(settings, on_change_bool, (key, value) |a: &mut App| {
            a.change_bool(key.as_str(), value);
        });
        callback!(
            settings,
            on_router_apply,
            (url, login, password, interface) |a: &mut App| {
                a.apply_router(url, login, password, interface);
            }
        );
        callback!(settings, on_rename_widget, (name) |a: &mut App| {
            if let Some(widget) = a.selected.and_then(|i| a.config.widgets.get_mut(i)) {
                if widget.name != name.as_str() {
                    widget.name = name.to_string();
                    a.changed(false);
                }
            }
        });
        callback!(settings, on_show_log, (i) |a: &mut App| {
            let id = a.valid_index(i).map(|i| a.config.widgets[i].id);
            a.open_log(id);
        });
        callback!(log, on_filter, (i) |a: &mut App| {
            a.filter = a
                .filter_ids
                .get(i as usize)
                .copied()
                .filter(|id| *id != u64::MAX);
            a.sync_log();
        });
        callback!(log, on_clear, () |a: &mut App| {
            a.log.clear(a.filter);
            a.sync_log();
        });
        let hide = settings.as_weak();
        settings.window().on_close_requested(move || {
            if let Some(s) = hide.upgrade() {
                let _ = s.hide();
            }
            slint::CloseRequestResponse::HideWindow
        });
    }
    fn valid_index(&self, i: i32) -> Option<usize> {
        usize::try_from(i)
            .ok()
            .filter(|i| *i < self.config.widgets.len())
    }
    fn selected_kind(&mut self) -> Option<&mut WidgetKind> {
        self.selected
            .and_then(|i| self.config.widgets.get_mut(i))
            .map(|w| &mut w.kind)
    }
    fn selected_id(&self) -> u64 {
        self.selected
            .and_then(|i| self.config.widgets.get(i))
            .map_or(0, |w| w.id)
    }
    fn change_int(&mut self, key: &str, value: i32) {
        match key {
            "language" => {
                self.config.language = if value == 0 {
                    Language::English
                } else {
                    Language::Russian
                }
            }
            "theme-light" | "theme-dark" => {
                if let Some(theme) = Theme::ALL.get(value as usize) {
                    let mode = if key == "theme-light" {
                        SystemTheme::Light
                    } else {
                        SystemTheme::Dark
                    };
                    self.config.themes.set(mode, *theme);
                }
            }
            _ => {
                let id = self.selected_id();
                let Some(kind) = self.selected_kind() else {
                    return;
                };
                match key {
                    "anchor" => {
                        if let Some(anchor) = Anchor::ALL.get(value as usize) {
                            kind.placement_mut().anchor = *anchor;
                        }
                    }
                    "x" => kind.placement_mut().offset_x = value,
                    "y" => kind.placement_mut().offset_y = value,
                    "transparency" => kind.placement_mut().transparency = value,
                    "refresh" => {
                        if let WidgetKind::System(c) = kind {
                            c.refresh_seconds = value;
                        }
                    }
                    "metric" => {
                        if let WidgetKind::Graph(c) = kind {
                            if let Some(metric) = GraphMetric::ALL.get(value as usize) {
                                c.metric = *metric;
                            }
                        }
                    }
                    "history" => match kind {
                        WidgetKind::Graph(c) => c.history_seconds = value,
                        WidgetKind::Keenetic(c) => c.history_seconds = value,
                        _ => {}
                    },
                    "scale" => {
                        if let WidgetKind::Keenetic(c) = kind {
                            c.scale_mbps = value;
                        }
                    }
                    _ => return,
                }
                self.log
                    .push(id, false, "Parameters updated", "Параметры изменены");
            }
        }
        self.changed(false);
    }
    fn change_bool(&mut self, key: &str, value: bool) {
        if key == "autostart" {
            match platform::set_autostart(value) {
                Ok(()) => self.config.autostart = value,
                Err(_) => {
                    self.error(
                        0,
                        "Could not change Windows startup",
                        "Не удалось изменить автозапуск Windows",
                    );
                    self.sync_settings(false);
                    return;
                }
            }
        } else {
            let id = self.selected_id();
            let Some(kind) = self.selected_kind() else {
                return;
            };
            if key == "enabled" {
                kind.set_enabled(value);
                self.log_enable(id, value);
            } else if let WidgetKind::System(c) = kind {
                match key {
                    "cpu" => c.cpu = value,
                    "gpu" => c.gpu = value,
                    "disks" => c.disks = value,
                    _ => return,
                }
                self.log
                    .push(id, false, "Metrics updated", "Показатели изменены");
            }
        }
        self.changed(false);
    }
    fn log_enable(&mut self, id: u64, value: bool) {
        if value {
            self.log.push(id, false, "Widget enabled", "Виджет включён");
        } else {
            self.log
                .push(id, false, "Widget disabled", "Виджет выключен");
        }
    }
    fn apply_router(
        &mut self,
        url: SharedString,
        login: SharedString,
        password: SharedString,
        interface: SharedString,
    ) {
        let id = self.selected_id();
        let Ok(url) = keenetic::validate_url(url.as_str()) else {
            self.error(
                id,
                "Enter a valid HTTP(S) router URL",
                "Введите корректный HTTP(S) адрес роутера",
            );
            return;
        };
        let Ok(encrypted) = platform::protect_password(password.as_str()) else {
            self.error(
                id,
                "Could not protect the password",
                "Не удалось защитить пароль",
            );
            return;
        };
        let Some(WidgetKind::Keenetic(c)) = self.selected_kind() else {
            return;
        };
        c.url = url;
        c.login = login.trim().into();
        c.interface = interface.trim().into();
        c.encrypted_password = encrypted;
        self.log.push(
            id,
            false,
            "Router parameters applied",
            "Параметры роутера применены",
        );
        self.changed(true);
    }
    fn error(&mut self, id: u64, english: &str, russian: &str) {
        self.log.push(id, true, english, russian);
        self.settings.set_status(if self.config.language.russian() {
            russian.into()
        } else {
            english.into()
        });
        self.sync_log();
    }
    fn changed(&mut self, reset_fields: bool) {
        self.config.sanitize();
        self.settings.set_status("".into());
        if self.store.save(&self.config).is_err() {
            self.error(
                0,
                "Could not save settings",
                "Не удалось сохранить настройки",
            );
        }
        self.sync_settings(reset_fields);
        self.reconcile(true);
        self.sync_log();
    }
    fn sync_settings(&mut self, reset_fields: bool) {
        let c = &self.config;
        let lang = c.language;
        let language_changed = self.settings.get_ru() != lang.russian();
        let active_theme = c.themes.get(self.system_theme);
        let p = theme::palette(active_theme);
        self.settings.set_p(p.clone());
        self.settings.set_ru(lang.russian());
        self.settings.set_theme(active_theme.index());
        self.settings.set_light_theme(c.themes.light.index());
        self.settings.set_dark_theme(c.themes.dark.index());
        self.settings
            .set_system_dark(self.system_theme == SystemTheme::Dark);
        self.settings.set_autostart(c.autostart);
        self.log_window.set_p(p);
        self.log_window.set_theme(active_theme.index());
        self.log_window.set_ru(lang.russian());
        self.tray.set_language(lang);
        let rows = c
            .widgets
            .iter()
            .map(|w| {
                let detail = match &w.kind {
                    WidgetKind::Keenetic(k) => k.interface.clone(),
                    _ => lang.text("Desktop widget", "Виджет рабочего стола").into(),
                };
                self.log.names.insert(
                    w.id,
                    (
                        w.display_name(Language::English).to_owned(),
                        w.display_name(Language::Russian).to_owned(),
                    ),
                );
                WidgetListItem {
                    name: w.display_name(lang).into(),
                    detail: detail.into(),
                    enabled: w.kind.enabled(),
                }
            })
            .collect();
        self.settings.set_widgets(model(rows));
        self.settings
            .set_selected(self.selected.map_or(-1, |i| i as i32));
        if let Some(w) = self.selected.and_then(|i| c.widgets.get(i)) {
            let kind = &w.kind;
            let p = kind.placement();
            self.settings.set_kind(kind.index());
            if reset_fields || language_changed && w.name.trim().is_empty() {
                self.settings.set_widget_name(w.display_name(lang).into());
            }
            self.settings.set_enabled(kind.enabled());
            self.settings.set_anchor(p.anchor as i32);
            self.settings.set_offset_x(p.offset_x);
            self.settings.set_offset_y(p.offset_y);
            self.settings.set_transparency(p.transparency);
            match kind {
                WidgetKind::System(v) => {
                    self.settings.set_show_cpu(v.cpu);
                    self.settings.set_show_gpu(v.gpu);
                    self.settings.set_show_disks(v.disks);
                    self.settings.set_refresh(v.refresh_seconds);
                }
                WidgetKind::Graph(v) => {
                    self.settings.set_graph_metric(v.metric as i32);
                    self.settings.set_history(v.history_seconds);
                }
                WidgetKind::Keenetic(v) => {
                    self.settings.set_history(v.history_seconds);
                    self.settings.set_scale(v.scale_mbps);
                    if reset_fields {
                        self.settings.set_router_url(v.url.as_str().into());
                        self.settings.set_router_login(v.login.as_str().into());
                        self.settings
                            .set_router_interface(v.interface.as_str().into());
                        self.settings.set_router_password(
                            platform::unprotect_password(&v.encrypted_password)
                                .unwrap_or_default()
                                .into(),
                        );
                    }
                }
            }
        } else {
            self.settings.set_kind(-1);
        }
    }
    fn reconcile(&mut self, force: bool) {
        let c = &self.config;
        let data = self.monitor.snapshot();
        let palette = theme::palette(c.themes.get(self.system_theme));
        self.instances
            .retain(|id, _| c.widgets.iter().any(|w| w.id == *id));
        for w in &c.widgets {
            if !self.instances.contains_key(&w.id) && w.kind.enabled() {
                match WidgetInstance::new() {
                    Ok(instance) => {
                        self.instances.insert(w.id, instance);
                        self.log
                            .push(w.id, false, "Widget initialized", "Виджет инициализирован");
                    }
                    Err(_) => {
                        self.log.push(
                            w.id,
                            true,
                            "Could not create widget window",
                            "Не удалось создать окно виджета",
                        );
                        continue;
                    }
                }
            }
            let Some(instance) = self.instances.get_mut(&w.id) else {
                continue;
            };
            let previous = instance.status;
            if instance
                .update(w, c.language, &palette, &data, force)
                .is_err()
            {
                self.log.push(
                    w.id,
                    true,
                    "Widget update failed",
                    "Ошибка обновления виджета",
                );
            }
            if let Some(status) = instance.status.filter(|s| Some(*s) != previous) {
                let is_error = matches!(
                    status,
                    ConnectionState::AuthFailed
                        | ConnectionState::Unreachable
                        | ConnectionState::InvalidResponse
                );
                self.log.push(
                    w.id,
                    is_error,
                    widgets::connection_label(status, Language::English),
                    widgets::connection_label(status, Language::Russian),
                );
            }
        }
    }
    fn open_log(&mut self, filter: Option<u64>) {
        self.filter = filter;
        self.sync_log();
        let _ = self.log_window.show();
    }
    fn sync_log(&mut self) {
        self.displayed_log_revision = self.log.revision;
        let lang = self.config.language;
        self.filter_ids = vec![u64::MAX, 0];
        let mut ids: Vec<_> = self.log.names.keys().copied().collect();
        ids.sort_unstable();
        self.filter_ids.extend(ids);
        self.log_window.set_filters(model(
            self.filter_ids
                .iter()
                .map(|id| {
                    if *id == u64::MAX {
                        lang.text("All widgets", "Все виджеты").into()
                    } else {
                        self.log.name(*id, lang).into()
                    }
                })
                .collect(),
        ));
        self.log_window.set_selected(
            self.filter
                .and_then(|id| self.filter_ids.iter().position(|v| *v == id))
                .unwrap_or(0) as i32,
        );
        self.log_window.set_entries(model(
            self.log
                .entries
                .iter()
                .rev()
                .filter(|e| self.filter.is_none_or(|id| e.id == id))
                .map(|e| LogRow {
                    time: e.time.as_str().into(),
                    widget: self.log.name(e.id, lang).into(),
                    level: if e.error { "ERROR" } else { "INFO" }.into(),
                    message: if lang.russian() {
                        e.russian.as_str()
                    } else {
                        e.english.as_str()
                    }
                    .into(),
                })
                .collect(),
        ));
    }
    fn collect_widget_positions(&mut self) {
        let mut changed = false;
        for widget in &mut self.config.widgets {
            let Some(instance) = self.instances.get_mut(&widget.id) else {
                continue;
            };
            if let Some(placement) = instance.take_placement(widget.kind.placement()) {
                if placement != widget.kind.placement() {
                    *widget.kind.placement_mut() = placement;
                    self.log
                        .push(widget.id, false, "Widget moved", "Виджет перемещён");
                    changed = true;
                }
            }
        }
        if changed {
            self.changed(false);
        }
    }
    pub fn tick(&mut self) {
        self.collect_widget_positions();
        let changed = platform::system_theme().is_some_and(|mode| {
            if self.system_theme == mode {
                return false;
            }
            self.system_theme = mode;
            true
        });
        if changed {
            self.sync_settings(false);
        }
        self.reconcile(changed);
        if self.log_window.window().is_visible() && self.displayed_log_revision != self.log.revision
        {
            self.sync_log();
        }
    }
    pub fn tray_tick(&mut self) {
        self.collect_widget_positions();
        if self.config.widgets.iter().any(|w| {
            w.kind.enabled()
                && self
                    .instances
                    .get(&w.id)
                    .is_some_and(|instance| !instance.is_visible())
        }) {
            self.reconcile(false);
        }
        for widget in &self.config.widgets {
            if let Some(instance) = self.instances.get_mut(&widget.id) {
                instance.refresh_animation(widget.kind.placement().transparency);
            }
        }
        for action in self.tray.actions() {
            match action {
                TrayAction::Settings => {
                    let _ = self.settings.show();
                }
                TrayAction::Log => self.open_log(None),
                TrayAction::Quit => {
                    let _ = slint::quit_event_loop();
                }
            }
        }
    }
}
