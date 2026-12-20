use crate::{
    MetricRow, WidgetWindow,
    config::{GraphMetric, Language, Placement, WidgetConfig, WidgetKind},
    desktop_window::DesktopWindow,
    keenetic::{ConnectionConfig, ConnectionState, KeeneticMonitor},
    telemetry::{Sample, Snapshot},
};
use anyhow::Result;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{
    fmt::Write,
    rc::Rc,
    time::{Duration, Instant},
};

pub fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}
fn percent(value: Option<f32>) -> SharedString {
    value.map_or_else(|| "—".into(), |v| format!("{v:.0}%").into())
}
// Traffic samples and saved scale settings are expressed in Mbps.
fn speed_unit(mbps: f32, lang: Language) -> (f32, &'static str) {
    match mbps {
        v if v >= 1000.0 => (1000.0, lang.text("Gbps", "Гбит/с")),
        v if v >= 1.0 => (1.0, lang.text("Mbps", "Мбит/с")),
        v if v >= 0.001 => (0.001, lang.text("kbps", "кбит/с")),
        _ => (0.000001, lang.text("bps", "бит/с")),
    }
}
fn speed(value: Option<f32>, lang: Language) -> SharedString {
    value.map_or_else(
        || "—".into(),
        |v| {
            let (divisor, unit) = speed_unit(v, lang);
            let scaled = v / divisor;
            let precision = if scaled > 0.0 && scaled < 10.0 { 2 } else { 1 };
            format!("{scaled:.precision$} {unit}").into()
        },
    )
}
fn metric(label: &str, value: Option<f32>, detail: &str) -> MetricRow {
    MetricRow {
        label: label.into(),
        value: percent(value),
        detail: detail.into(),
        fraction: value.unwrap_or(0.0) / 100.0,
    }
}

/// A widget owns exactly one window and, when needed, its own router session.
pub struct WidgetInstance {
    window: WidgetWindow,
    desktop: DesktopWindow,
    router: Option<KeeneticMonitor>,
    visible: bool,
    refreshed: Option<Instant>,
    animate_pending: bool,
    pub status: Option<ConnectionState>,
}
impl WidgetInstance {
    pub fn new() -> Result<Self> {
        let window = crate::desktop_window::create_widget_window()?;
        window.set_ui_font(crate::platform::default_font_family().into());
        window
            .window()
            .on_close_requested(|| slint::CloseRequestResponse::KeepWindowShown);
        Ok(Self {
            window,
            desktop: DesktopWindow::default(),
            router: None,
            visible: false,
            refreshed: None,
            animate_pending: false,
            status: None,
        })
    }
    pub fn update(
        &mut self,
        config: &WidgetConfig,
        lang: Language,
        palette: &crate::Palette,
        sample: &Snapshot,
        force: bool,
    ) -> Result<()> {
        let kind = &config.kind;
        if !kind.enabled() {
            if self.visible {
                self.desktop.cancel_drag();
                self.window.hide()?;
                self.visible = false;
            }
            self.router = None;
            self.status = None;
            self.refreshed = None;
            return Ok(());
        }
        if !self.visible
            && matches!(kind, WidgetKind::System(c) if c.disks)
            && sample.history.is_empty()
        {
            // Wait for the first disk enumeration so the initial card already has its full height.
            return Ok(());
        }
        self.window.set_p(palette.clone());
        self.window.set_ru(lang.russian());
        self.window.set_kind(kind.index());
        self.window.set_heading(config.display_name(lang).into());
        match kind {
            WidgetKind::System(c) => {
                if force
                    || self.refreshed.is_none_or(|t| {
                        t.elapsed() >= Duration::from_secs(c.refresh_seconds as u64)
                    })
                {
                    let mut metrics = Vec::new();
                    if c.cpu {
                        metrics.push(metric("CPU", sample.current.cpu, ""));
                    }
                    if c.gpu {
                        metrics.push(metric("GPU", sample.current.gpu, ""));
                    }
                    if c.disks {
                        for disk in &sample.disks {
                            let used = disk.used as f64 / disk.total as f64 * 100.0;
                            let detail = format!(
                                "{:.0}/{:.0} GB",
                                disk.used as f64 / 1e9,
                                disk.total as f64 / 1e9
                            );
                            metrics.push(metric(&disk.name, Some(used as f32), &detail));
                        }
                    }
                    self.window
                        .set_card_height((80 + metrics.len() as i32 * 51).max(108));
                    self.window.set_metrics(model(metrics));
                    self.window.set_condition(
                        lang.text("No metrics available", "Нет доступных показателей")
                            .into(),
                    );
                    self.window.set_subheading(
                        lang.text("CPU · GPU · Storage", "CPU · GPU · Диски").into(),
                    );
                    self.refreshed = Some(Instant::now());
                }
            }
            WidgetKind::Graph(c) => {
                self.window.set_card_height(288);
                self.window.set_subheading(
                    lang.text("Live system activity", "Нагрузка в реальном времени")
                        .into(),
                );
                let (primary, secondary, name, second): (
                    fn(&Sample) -> Option<f32>,
                    Option<fn(&Sample) -> Option<f32>>,
                    &str,
                    &str,
                ) = match c.metric {
                    GraphMetric::Cpu => (|s| s.cpu, None, "CPU", ""),
                    GraphMetric::Gpu => (|s| s.gpu, None, "GPU", ""),
                    GraphMetric::Both => (|s| s.cpu, Some(|s| s.gpu), "CPU", "GPU"),
                    GraphMetric::Disk => (
                        |s| s.disk_activity,
                        None,
                        lang.text("Disk activity", "Активность диска"),
                        "",
                    ),
                };
                let history: Vec<_> = sample
                    .history
                    .iter()
                    .rev()
                    .take(c.history_seconds as usize)
                    .rev()
                    .collect();
                self.window.set_primary_path(path(
                    history.iter().map(|s| primary(s)),
                    c.history_seconds,
                    100.0,
                    false,
                ));
                self.window.set_secondary_path(path(
                    history.iter().map(|s| secondary.and_then(|f| f(s))),
                    c.history_seconds,
                    100.0,
                    false,
                ));
                self.window.set_primary_label(name.into());
                self.window
                    .set_primary_value(percent(primary(&sample.current)));
                self.window.set_secondary_label(second.into());
                self.window
                    .set_secondary_value(percent(secondary.and_then(|f| f(&sample.current))));
                self.set_scale(100.0, c.history_seconds, "%", lang);
                self.window.set_condition(
                    if primary(&sample.current).is_some() {
                        lang.text("Live", "В реальном времени")
                    } else {
                        lang.text("Waiting for measurements", "Ожидание измерений")
                    }
                    .into(),
                );
            }
            WidgetKind::Keenetic(c) => {
                self.window.set_card_height(287);
                self.window.set_subheading(c.interface.as_str().into());
                let connection = ConnectionConfig::from(c);
                if self.router.as_ref().is_none_or(|r| r.config != connection) {
                    self.router = Some(KeeneticMonitor::start(connection));
                    self.status = None;
                }
                let data = self.router.as_ref().unwrap().snapshot();
                let points: Vec<_> = data
                    .history
                    .iter()
                    .rev()
                    .take(c.history_seconds as usize)
                    .rev()
                    .collect();
                let max = points
                    .iter()
                    .filter_map(|s| s.as_ref())
                    .map(|s| s.down.max(s.up))
                    .fold(0.0f32, f32::max);
                let scale = if c.scale_mbps > 0 {
                    c.scale_mbps as f32
                } else {
                    nice_scale(max)
                };
                self.window.set_primary_path(path(
                    points.iter().map(|s| s.map(|t| t.down)),
                    c.history_seconds,
                    scale,
                    true,
                ));
                self.window.set_secondary_path(path(
                    points.iter().map(|s| s.map(|t| t.up)),
                    c.history_seconds,
                    scale,
                    true,
                ));
                self.window
                    .set_primary_label(lang.text("↓ Download", "↓ Загрузка").into());
                self.window
                    .set_primary_value(speed(data.current.map(|s| s.down), lang));
                self.window
                    .set_secondary_label(lang.text("↑ Upload", "↑ Отдача").into());
                self.window
                    .set_secondary_value(speed(data.current.map(|s| s.up), lang));
                let (divisor, unit) = speed_unit(scale, lang);
                self.set_scale(scale / divisor, c.history_seconds, unit, lang);
                self.window
                    .set_condition(connection_label(data.state, lang).into());
                self.status = Some(data.state);
            }
        }
        if !self.visible {
            if self.desktop.prepare(
                self.window.window(),
                &kind.placement(),
                348,
                self.window.get_card_height() + 28,
            )? {
                self.window.show()?;
                self.visible = true;
            }
        } else {
            self.desktop
                .arrange(self.window.window(), &kind.placement())?;
        }
        self.animate_pending = self.visible && self.window.window().has_active_animations();
        Ok(())
    }
    pub fn refresh_animation(&mut self, transparency: i32) {
        if self.visible && (self.animate_pending || self.window.window().has_active_animations()) {
            self.animate_pending = self.window.window().has_active_animations();
            let _ = self.desktop.present(self.window.window(), transparency);
        }
    }
    pub fn is_visible(&self) -> bool {
        self.visible
    }
    pub fn take_placement(&mut self, current: Placement) -> Option<Placement> {
        self.desktop.take_placement(current)
    }
    fn set_scale(&self, max: f32, seconds: i32, unit: &str, lang: Language) {
        self.window.set_scale_labels(model(
            (0..5)
                .map(|i| {
                    let n = max * (4 - i) as f32 / 4.0;
                    if n.fract() == 0.0 {
                        format!("{n:.0}").into()
                    } else {
                        format!("{n:.2}")
                            .trim_end_matches('0')
                            .trim_end_matches('.')
                            .into()
                    }
                })
                .collect(),
        ));
        self.window
            .set_time_label(format!("−{seconds} {}", lang.text("s", "с")).into());
        self.window.set_unit_label(unit.into());
    }
}
impl Drop for WidgetInstance {
    fn drop(&mut self) {
        let _ = self.window.hide();
    }
}

pub fn connection_label(status: ConnectionState, lang: Language) -> &'static str {
    match status {
        ConnectionState::Unconfigured => {
            lang.text("Configure connection in Settings", "Настройте подключение")
        }
        ConnectionState::Connecting => lang.text("Connecting…", "Подключение…"),
        ConnectionState::Connected => lang.text("Connected", "Подключено"),
        ConnectionState::Unreachable => lang.text("Router unavailable", "Роутер недоступен"),
        ConnectionState::AuthFailed => lang.text("Authentication failed", "Ошибка авторизации"),
        ConnectionState::InvalidResponse => lang.text(
            "Invalid interface or response",
            "Неверный интерфейс или ответ",
        ),
    }
}
fn nice_scale(max: f32) -> f32 {
    if max == 0.0 {
        return 0.001;
    }
    for scale in [
        0.000001, 0.000002, 0.000005, 0.00001, 0.00002, 0.00005, 0.0001, 0.0002, 0.0005, 0.001,
        0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0,
        200.0, 500.0, 1000.0, 2500.0, 5000.0, 10000.0, 100000.0,
    ] {
        if max <= scale {
            return scale;
        }
    }
    max
}
fn path(
    values: impl Iterator<Item = Option<f32>>,
    seconds: i32,
    max: f32,
    smooth: bool,
) -> SharedString {
    let values: Vec<_> = values.collect();
    let start = (seconds as usize).saturating_sub(values.len());
    let points: Vec<_> = values
        .into_iter()
        .enumerate()
        .map(|(i, value)| {
            value.map(|value| {
                (
                    280.0 * (start + i) as f32 / (seconds - 1).max(1) as f32,
                    99.0 - value.clamp(0.0, max) / max * 98.0,
                )
            })
        })
        .collect();
    let mut result = String::new();
    // Each run becomes a separate subpath. No line is drawn across missing samples.
    for run in points.split(Option::is_none).filter(|run| !run.is_empty()) {
        let (x, y) = run[0].unwrap();
        let _ = write!(result, "M {x:.2} {y:.2} ");
        for i in 1..run.len() {
            let (x, y) = run[i].unwrap();
            if smooth {
                let (previous_x, previous_y) = run[i - 1].unwrap();
                // Wider horizontal handles ease into peaks and troughs without changing sample values.
                let control = 0.42;
                let dx = (x - previous_x) * control;
                let c1x = previous_x + dx;
                let c1y = previous_y + tangent(run, i - 1) * control;
                let c2x = x - dx;
                let c2y = y - tangent(run, i) * control;
                let _ = write!(
                    result,
                    "C {c1x:.2} {c1y:.2} {c2x:.2} {c2y:.2} {x:.2} {y:.2} "
                );
            } else {
                let _ = write!(result, "L {x:.2} {y:.2} ");
            }
        }
    }
    if result.is_empty() {
        result = "M 0 0".into();
    }
    result.into()
}

/// Shape-preserving cubic Hermite interpolation for equally spaced samples.
/// The harmonic-mean tangent avoids overshooting measured minima and maxima.
fn tangent(points: &[Option<(f32, f32)>], index: usize) -> f32 {
    let y = points[index].unwrap().1;
    let previous = index.checked_sub(1).and_then(|i| points[i]);
    let next = points.get(index + 1).copied().flatten();
    match (previous, next) {
        (Some((_, before)), Some((_, after))) => {
            let left = y - before;
            let right = after - y;
            if left * right > 0.0 {
                2.0 * left * right / (left + right)
            } else {
                0.0
            }
        }
        (Some((_, before)), None) => y - before,
        (None, Some((_, after))) => after - y,
        (None, None) => 0.0,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keenetic_speed_uses_localized_units_for_each_magnitude() {
        for (value, expected) in [
            (0.0, "0.0 bps"),
            (0.000125, "125.0 bps"),
            (0.001, "1.00 kbps"),
            (0.025, "25.0 kbps"),
            (1.0, "1.00 Mbps"),
            (1250.0, "1.25 Gbps"),
        ] {
            assert_eq!(speed(Some(value), Language::English).as_str(), expected);
        }
        assert_eq!(
            speed(Some(0.125), Language::Russian).as_str(),
            "125.0 кбит/с"
        );
        assert_eq!(speed(None, Language::Russian).as_str(), "—");
    }
    #[test]
    fn keenetic_curves_pass_through_samples_without_bridging_gaps() {
        let curve = path(
            [
                Some(0.0),
                Some(100.0),
                Some(0.0),
                None,
                Some(50.0),
                Some(100.0),
            ]
            .into_iter(),
            6,
            100.0,
            true,
        );
        assert_eq!(
            curve.as_str(),
            "M 0.00 99.00 C 23.52 57.84 32.48 1.00 56.00 1.00 C 79.52 1.00 88.48 57.84 112.00 99.00 M 224.00 50.00 C 247.52 29.42 256.48 21.58 280.00 1.00 "
        );
    }
    #[test]
    fn graph_scales_to_the_peak_and_leaves_gaps_for_missing_data() {
        assert_eq!(nice_scale(0.0), 0.001);
        assert_eq!(nice_scale(0.000003), 0.000005);
        assert_eq!(nice_scale(0.017), 0.02);
        assert_eq!(nice_scale(17.0), 20.0);
        assert_eq!(
            path([Some(100.0), None, Some(0.0)].into_iter(), 3, 100.0, false).as_str(),
            "M 0.00 1.00 M 280.00 99.00 "
        );
    }
}
