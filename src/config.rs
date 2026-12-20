use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    English,
    #[default]
    Russian,
}

impl Language {
    pub fn russian(self) -> bool {
        self == Self::Russian
    }
    pub fn text(self, en: &'static str, ru: &'static str) -> &'static str {
        if self.russian() { ru } else { en }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Ocean,
    Lavender,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::Dark, Self::Light, Self::Ocean, Self::Lavender];
    pub fn index(self) -> i32 {
        self as i32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemTheme {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemePreferences {
    pub light: Theme,
    pub dark: Theme,
}
impl Default for ThemePreferences {
    fn default() -> Self {
        Self {
            light: Theme::Light,
            dark: Theme::Dark,
        }
    }
}
impl ThemePreferences {
    pub fn get(self, system: SystemTheme) -> Theme {
        match system {
            SystemTheme::Light => self.light,
            SystemTheme::Dark => self.dark,
        }
    }
    pub fn set(&mut self, system: SystemTheme, theme: Theme) {
        match system {
            SystemTheme::Light => self.light = theme,
            SystemTheme::Dark => self.dark = theme,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

impl Anchor {
    pub const ALL: [Self; 4] = [
        Self::TopRight,
        Self::TopLeft,
        Self::BottomRight,
        Self::BottomLeft,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub anchor: Anchor,
    pub offset_x: i32,
    pub offset_y: i32,
    pub transparency: i32,
    pub monitor: Option<String>,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            anchor: Anchor::TopRight,
            offset_x: 24,
            offset_y: 24,
            transparency: 0,
            monitor: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemWidgetConfig {
    pub enabled: bool,
    pub placement: Placement,
    pub cpu: bool,
    pub gpu: bool,
    pub disks: bool,
    pub refresh_seconds: i32,
}

impl Default for SystemWidgetConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            placement: Placement::default(),
            cpu: true,
            gpu: true,
            disks: true,
            refresh_seconds: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphMetric {
    Cpu,
    Gpu,
    #[default]
    Both,
    Disk,
}

impl GraphMetric {
    pub const ALL: [Self; 4] = [Self::Cpu, Self::Gpu, Self::Both, Self::Disk];
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphWidgetConfig {
    pub enabled: bool,
    pub placement: Placement,
    pub metric: GraphMetric,
    pub history_seconds: i32,
}

impl Default for GraphWidgetConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            placement: Placement {
                anchor: Anchor::TopLeft,
                ..Default::default()
            },
            metric: GraphMetric::Both,
            history_seconds: 60,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeeneticConfig {
    pub enabled: bool,
    pub placement: Placement,
    pub url: String,
    pub login: String,
    pub encrypted_password: Vec<u8>,
    pub interface: String,
    pub history_seconds: i32,
    pub scale_mbps: i32,
}

impl Default for KeeneticConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            placement: Placement {
                anchor: Anchor::BottomRight,
                ..Default::default()
            },
            url: "http://192.168.1.1".into(),
            login: "admin".into(),
            encrypted_password: vec![],
            interface: "ISP".into(),
            history_seconds: 60,
            scale_mbps: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "parameters", rename_all = "snake_case")]
pub enum WidgetKind {
    System(SystemWidgetConfig),
    Graph(GraphWidgetConfig),
    Keenetic(KeeneticConfig),
}

impl WidgetKind {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Graph(GraphWidgetConfig {
                enabled: true,
                ..Default::default()
            }),
            2 => Self::Keenetic(KeeneticConfig::default()),
            _ => Self::System(SystemWidgetConfig::default()),
        }
    }
    pub fn index(&self) -> i32 {
        match self {
            Self::System(_) => 0,
            Self::Graph(_) => 1,
            Self::Keenetic(_) => 2,
        }
    }
    pub fn title(&self, lang: Language) -> &'static str {
        match self {
            Self::System(_) => lang.text("System status", "Состояние системы"),
            Self::Graph(_) => lang.text("System load", "График нагрузки"),
            Self::Keenetic(_) => "Keenetic",
        }
    }
    pub fn enabled(&self) -> bool {
        match self {
            Self::System(c) => c.enabled,
            Self::Graph(c) => c.enabled,
            Self::Keenetic(c) => c.enabled,
        }
    }
    pub fn set_enabled(&mut self, value: bool) {
        match self {
            Self::System(c) => c.enabled = value,
            Self::Graph(c) => c.enabled = value,
            Self::Keenetic(c) => c.enabled = value,
        }
    }
    pub fn placement(&self) -> Placement {
        match self {
            Self::System(c) => c.placement.clone(),
            Self::Graph(c) => c.placement.clone(),
            Self::Keenetic(c) => c.placement.clone(),
        }
    }
    pub fn placement_mut(&mut self) -> &mut Placement {
        match self {
            Self::System(c) => &mut c.placement,
            Self::Graph(c) => &mut c.placement,
            Self::Keenetic(c) => &mut c.placement,
        }
    }
    fn sanitize(&mut self) {
        let p = self.placement_mut();
        p.offset_x = p.offset_x.clamp(0, 16000);
        p.offset_y = p.offset_y.clamp(0, 16000);
        p.transparency = p.transparency.clamp(0, 100);
        match self {
            Self::System(c) => c.refresh_seconds = c.refresh_seconds.clamp(1, 10),
            Self::Graph(c) => c.history_seconds = c.history_seconds.clamp(15, 120),
            Self::Keenetic(c) => {
                c.history_seconds = c.history_seconds.clamp(15, 120);
                c.scale_mbps = c.scale_mbps.clamp(0, 100000);
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WidgetConfig {
    pub id: u64,
    #[serde(default)]
    pub name: String,
    pub kind: WidgetKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: Language,
    pub themes: ThemePreferences,
    #[serde(rename = "theme", skip_serializing)]
    legacy_theme: Option<Theme>,
    pub autostart: bool,
    pub widgets: Vec<WidgetConfig>,
    pub next_id: u64,
}

impl WidgetConfig {
    fn new(id: u64, kind: WidgetKind, language: Language) -> Self {
        let name = format!("{} #{id}", kind.title(language));
        Self { id, name, kind }
    }
    pub fn display_name(&self, language: Language) -> &str {
        if self.name.trim().is_empty() {
            self.kind.title(language)
        } else {
            self.name.as_str()
        }
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            language: Language::default(),
            themes: ThemePreferences::default(),
            legacy_theme: None,
            autostart: false,
            widgets: vec![WidgetConfig::new(
                1,
                WidgetKind::from_index(0),
                Language::default(),
            )],
            next_id: 2,
        }
    }
}

impl Config {
    pub fn migrate_theme(&mut self, system: SystemTheme) -> bool {
        let Some(theme) = self.legacy_theme.take() else {
            return false;
        };
        self.themes.set(system, theme);
        true
    }
    pub fn sanitize(&mut self) {
        let mut ids = std::collections::HashSet::new();
        self.next_id = self.next_id.max(
            self.widgets
                .iter()
                .map(|w| w.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        );
        for w in &mut self.widgets {
            if !ids.insert(w.id) {
                w.id = self.next_id;
                self.next_id += 1;
            }
            w.kind.sanitize();
        }
    }
    pub fn add_widget(&mut self, index: i32) {
        let mut kind = WidgetKind::from_index(index);
        let same_kind = self
            .widgets
            .iter()
            .filter(|w| w.kind.index() == index)
            .count();
        kind.placement_mut().offset_x += (same_kind as i32 * 336).min(3000);

        self.widgets
            .push(WidgetConfig::new(self.next_id, kind, self.language));
        self.next_id += 1;
    }
}
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new() -> Result<Self> {
        let app_data = std::env::var_os("APPDATA").context("APPDATA is not defined")?;
        Ok(Self {
            path: PathBuf::from(app_data)
                .join("DesktopWidgets")
                .join("settings.json"),
        })
    }

    pub fn log_path(&self) -> PathBuf {
        self.path.with_file_name("events.jsonl")
    }
    pub fn load(&self) -> Result<Option<Config>> {
        let content = match fs::read(&self.path) {
            Ok(content) => content,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        let mut config: Config =
            serde_json::from_slice(&content).context("Invalid settings.json")?;
        config.sanitize();
        Ok(Some(config))
    }

    pub fn save(&self, config: &Config) -> Result<()> {
        fs::create_dir_all(self.path.parent().context("missing settings directory")?)?;
        let temp = self.path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec_pretty(config)?)?;
        fs::rename(&temp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn light_and_dark_profiles_are_independent_and_persisted() {
        let mut config = Config::default();
        assert_eq!(config.themes.get(SystemTheme::Light), Theme::Light);
        assert_eq!(config.themes.get(SystemTheme::Dark), Theme::Dark);
        config.themes.set(SystemTheme::Light, Theme::Lavender);
        config.themes.set(SystemTheme::Dark, Theme::Ocean);
        let restored: Config =
            serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(restored.themes.get(SystemTheme::Light), Theme::Lavender);
        assert_eq!(restored.themes.get(SystemTheme::Dark), Theme::Ocean);
    }
    #[test]
    fn old_single_theme_is_preserved_in_the_current_windows_mode() {
        let mut config: Config = serde_json::from_str(r#"{"theme":"ocean"}"#).unwrap();
        assert!(config.migrate_theme(SystemTheme::Dark));
        assert_eq!(config.themes.get(SystemTheme::Dark), Theme::Ocean);
        assert_eq!(config.themes.get(SystemTheme::Light), Theme::Light);
        let serialized = serde_json::to_vec(&config).unwrap();
        let mut restored: Config = serde_json::from_slice(&serialized).unwrap();
        assert!(!restored.migrate_theme(SystemTheme::Light));
        assert_eq!(restored.themes, config.themes);
    }
    #[test]
    fn settings_file_is_created_on_first_launch_and_reused_on_next() {
        let folder = std::env::temp_dir().join(format!(
            "desktop-widgets-startup-test-{}",
            std::process::id()
        ));
        let store = ConfigStore {
            path: folder.join("settings.json"),
        };
        let _ = fs::remove_file(&store.path);
        assert!(store.load().unwrap().is_none());
        let mut initial = Config::default();
        assert_eq!(initial.widgets.len(), 1);
        assert!(matches!(initial.widgets[0].kind, WidgetKind::System(_)));
        assert!(initial.widgets[0].kind.enabled());
        assert_eq!(initial.widgets[0].id, 1);
        assert_eq!(initial.next_id, 2);
        store.save(&initial).unwrap();
        assert_eq!(store.load().unwrap().unwrap().widgets.len(), 1);
        initial.add_widget(2);
        store.save(&initial).unwrap();
        assert_eq!(store.load().unwrap().unwrap().widgets.len(), 2);
        fs::remove_file(store.path).unwrap();
        fs::remove_dir(folder).unwrap();
    }
    #[test]
    fn instances_remain_independent_after_serialization() {
        let mut config = Config::default();
        config.add_widget(2);
        config.add_widget(2);
        let new_id = config.widgets.last().unwrap().id;
        assert_eq!(
            config.widgets.last().unwrap().name,
            format!("Keenetic #{new_id}")
        );
        let WidgetKind::Keenetic(router) = &mut config.widgets.last_mut().unwrap().kind else {
            panic!()
        };
        router.interface = "Wireguard0".into();
        router.placement.transparency = 37;
        config.widgets.last_mut().unwrap().name = "VPN".into();
        let serialized = serde_json::to_string(&config).unwrap();
        let restored: Config = serde_json::from_str(&serialized).unwrap();
        let WidgetKind::Keenetic(original) = &restored.widgets[1].kind else {
            panic!()
        };
        let WidgetKind::Keenetic(duplicate) = &restored.widgets[2].kind else {
            panic!()
        };
        assert_eq!(original.interface, "ISP");
        assert_eq!(original.placement.transparency, 0);
        assert_eq!(duplicate.interface, "Wireguard0");
        assert_eq!(restored.widgets[2].display_name(Language::English), "VPN");
        assert_eq!(duplicate.placement.transparency, 37);
        assert_eq!(restored.widgets[2].id, new_id);
        assert!(restored.next_id > new_id);
    }
    #[test]
    fn name_is_shared_by_every_widget_type() {
        let mut config = Config::default();
        config.language = Language::English;
        config.add_widget(1);
        config.add_widget(2);
        assert_eq!(
            config.widgets[0].display_name(Language::Russian),
            "Состояние системы #1"
        );
        assert_eq!(
            config.widgets[1].display_name(Language::English),
            "System load #2"
        );
        for (i, widget) in config.widgets.iter_mut().enumerate() {
            widget.name = format!("Widget {i}");
        }
        let restored: Config =
            serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        for (i, widget) in restored.widgets.iter().enumerate() {
            assert_eq!(
                widget.display_name(Language::Russian),
                format!("Widget {i}")
            );
        }
    }
    #[test]
    fn legacy_placement_gets_default_transparency() {
        let p: Placement =
            serde_json::from_str(r#"{"anchor":"top_left","offset_x":12,"offset_y":24}"#).unwrap();
        assert_eq!(p.transparency, 0);
        assert_eq!(p.anchor, Anchor::TopLeft);
    }
}
