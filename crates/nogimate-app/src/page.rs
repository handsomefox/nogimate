//! The two tabs. Control holds the choices and the numbers they change.
//! Monitor draws the last five minutes.

use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind, pos2, vec2,
};
use nogimate_core::readings::{
    Battery, Display, Gpu, GpuMode, GpuReadings, format_duration, format_watt_hours, format_watts,
};
use nogimate_core::{ChargeLimit, Outcome, PowerSource, Profile};
use nogimate_platform::{Background, ConnectError};

use crate::chart::{Chart, History, Metric, Series};
use crate::status::{self, Clock, Line, ProfileStatus, Tone};
use crate::theme;
use crate::worker::{Command, FirmwareReadings, Snapshot};

/// `CTMP` held one value for two minutes on a sibling model while the CPU's
/// own sensor moved by 20 degrees.
const CPU_TEMPERATURE_NOTE: &str =
    "The CPU temperature is the firmware's slow average. It runs minutes behind.";
/// The height of the charge and power bars.
const BAR: f32 = 34.0;
/// The first column's part of the width, the same in both rows.
const SPLIT: f32 = 0.58;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Control,
    Monitor,
}

/// A tab's name in the header, underlined while the tab is open.
pub(crate) fn tab(ui: &mut egui::Ui, tab: Tab, selected: bool) -> egui::Response {
    let label = match tab {
        Tab::Control => "Control",
        Tab::Monitor => "Monitor",
    };
    let font = FontId::new(theme::FONT_HEADING, theme::bold());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(0.0, 10.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), selected, label)
    });
    let color = if selected || response.hovered() || response.has_focus() {
        theme::TEXT
    } else {
        theme::MUTED
    };
    ui.painter().galley(rect.min, galley, color);
    if selected || response.has_focus() {
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(2.0, color));
    }
    response
}

/// Draws the Control tab. Returns the choice the user made in this frame.
pub(crate) fn control(ui: &mut egui::Ui, snapshot: &Snapshot, enabled: bool) -> Option<Command> {
    let clock = Clock::system();
    let profile = profile(ui, snapshot, enabled, &clock);
    ui.add_space(theme::SPACE_LG);
    let (charge_limit, ()) = columns(
        ui,
        SPLIT,
        |ui| battery(ui, snapshot, enabled, &clock),
        |ui| now(ui, snapshot),
    );
    ui.add_space(theme::SPACE_LG);
    let ((), background) = columns(
        ui,
        SPLIT,
        |ui| display(ui, snapshot),
        |ui| start_up(ui, snapshot, enabled),
    );
    ui.add_space(theme::SPACE_MD);
    profile.or(charge_limit).or(background)
}

/// Draws the Monitor tab, down to `bottom` when the window is tall enough.
pub(crate) fn monitor(ui: &mut egui::Ui, snapshot: &Snapshot, history: &History, bottom: f32) {
    let readings = Readings::new(snapshot);
    let gap = theme::SPACE_LG;
    let height = ((bottom - ui.cursor().top() - gap) / 3.0 - gap).clamp(120.0, 320.0);
    let series = |metric, label, color| Series {
        metric,
        label,
        color,
        filled: false,
    };
    let charts = [
        (
            "GPU power",
            [
                Series {
                    filled: true,
                    ..series(Metric::GpuDraw, "Draw", theme::GPU)
                },
                series(Metric::GpuLimit, "Limit", theme::TEXT),
            ],
            [readings.gpu_draw, readings.gpu_limit],
            (0, 25_000, format_watts as fn(u32) -> String),
        ),
        (
            "Temperatures",
            [
                series(Metric::CpuTemperature, "CPU", theme::CPU),
                series(Metric::GpuTemperature, "GPU", theme::GPU),
            ],
            [readings.cpu_temperature, readings.gpu_temperature],
            (20, 20, celsius),
        ),
        (
            "Fans",
            [
                series(Metric::CpuFan, "CPU", theme::CPU),
                series(Metric::GpuFan, "GPU", theme::GPU),
            ],
            [readings.cpu_fan, readings.gpu_fan],
            (0, 1_000, fan_text),
        ),
    ];
    for (title, series, values, (bottom, step, format)) in charts {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(190.0, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(190.0);
                    heading(ui, title);
                    for (series, value) in series.iter().zip(&values) {
                        value_row(ui, series.label, series.color, value);
                    }
                    if series[0].metric == Metric::CpuTemperature && values[0].is_ok() {
                        ui.add_space(theme::SPACE_XS);
                        small(ui, CPU_TEMPERATURE_NOTE);
                    }
                },
            );
            let empty = match &values {
                [Err(reason), Err(_)] => reason.as_str(),
                _ => "",
            };
            let chart = Chart {
                series: &series,
                bottom,
                step,
                format,
                height,
            };
            history.show(ui, &chart, Instant::now(), empty);
        });
        ui.add_space(gap);
    }
}

/// The live values as text, or why there is none.
struct Readings {
    gpu_draw: Result<String, String>,
    gpu_limit: Result<String, String>,
    cpu_temperature: Result<String, String>,
    gpu_temperature: Result<String, String>,
    cpu_fan: Result<String, String>,
    gpu_fan: Result<String, String>,
}

impl Readings {
    fn new(snapshot: &Snapshot) -> Self {
        let gpu = |value: fn(&GpuReadings) -> Result<String, String>| match &snapshot.gpu {
            Gpu::Awake(readings) => value(readings),
            Gpu::Asleep => Err("Asleep".to_owned()),
            Gpu::Absent => Err("No NVIDIA GPU".to_owned()),
            Gpu::Unreadable(error) => Err(error.clone()),
        };
        let firmware = |value: fn(&FirmwareReadings) -> Result<String, String>| {
            // A banner already says why the firmware is out of reach.
            snapshot
                .firmware
                .as_ref()
                .map_or_else(|_| Err("No access".to_owned()), value)
        };
        Self {
            gpu_draw: gpu(|gpu| reading(gpu.power_draw.as_ref(), format_watts)),
            gpu_limit: gpu(|gpu| reading(gpu.power_limit.as_ref(), format_watts)),
            cpu_temperature: firmware(|firmware| {
                reading(firmware.cpu_temperature.as_ref(), celsius)
            }),
            gpu_temperature: gpu(|gpu| reading(gpu.temperature.as_ref(), celsius)),
            cpu_fan: firmware(|firmware| reading(firmware.cpu_fan.as_ref(), fan_text)),
            gpu_fan: firmware(|firmware| reading(firmware.gpu_fan.as_ref(), fan_text)),
        }
    }
}

/// Two columns with a gap. `share` is the first one's part of the width.
fn columns<A, B>(
    ui: &mut egui::Ui,
    share: f32,
    first: impl FnOnce(&mut egui::Ui) -> A,
    second: impl FnOnce(&mut egui::Ui) -> B,
) -> (A, B) {
    let width = ui.available_width() - theme::SPACE_LG;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_LG;
        let a = ui
            .allocate_ui_with_layout(
                vec2(width * share, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = theme::SPACE_SM;
                    ui.set_width(width * share);
                    first(ui)
                },
            )
            .inner;
        let b = ui
            .allocate_ui_with_layout(
                vec2(width * (1.0 - share), 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = theme::SPACE_SM;
                    ui.set_width(width * (1.0 - share));
                    second(ui)
                },
            )
            .inner;
        (a, b)
    })
    .inner
}

/// Where the power comes from, for the header.
pub(crate) fn power(snapshot: &Snapshot) -> &'static str {
    match (source(snapshot), snapshot.external_power) {
        (Some(PowerSource::Adapter), _) => "On the power adapter",
        (Some(PowerSource::UsbC), _) => "On USB-C power",
        (Some(PowerSource::Battery), _) | (None, Some(false)) => "On battery",
        (None, Some(true)) => "Plugged in",
        (None, None) => "Power source unknown",
    }
}

fn source(snapshot: &Snapshot) -> Option<PowerSource> {
    let firmware = snapshot.firmware.as_ref().ok()?;
    firmware.source.as_ref().ok().copied()
}

/// Says why the firmware cannot be used. Returns whether the user asked to
/// restart with administrator rights.
pub(crate) fn connection(ui: &mut egui::Ui, snapshot: &Snapshot) -> bool {
    let Err(error) = &snapshot.firmware else {
        return false;
    };
    banner(ui, theme::WARNING, &error.to_string());
    if *error != ConnectError::NotElevated {
        return false;
    }
    let clicked = ui.button("Restart as administrator").clicked();
    ui.add_space(theme::SPACE_MD);
    clicked
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .family(theme::bold())
            .size(theme::FONT_HEADING),
    );
    ui.add_space(theme::SPACE_XS);
}

fn profile(
    ui: &mut egui::Ui,
    snapshot: &Snapshot,
    enabled: bool,
    clock: &Clock,
) -> Option<Command> {
    let source = source(snapshot);
    let mut command = None;
    egui::Frame::new()
        .fill(theme::SUNKEN)
        .corner_radius(theme::RADIUS_MD)
        .inner_margin(5)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.columns(Profile::ALL.len(), |columns| {
                for (ui, profile) in columns.iter_mut().zip(Profile::ALL) {
                    let allowed = source.is_none_or(|source| profile.allowed_on(source));
                    let selected = snapshot.settings.profile == Some(profile);
                    if profile_button(ui, profile, selected, enabled && allowed).clicked() {
                        command = Some(Command::SetProfile(profile));
                    }
                }
            });
        });
    if let Ok(firmware) = &snapshot.firmware {
        ui.add_space(theme::SPACE_SM);
        let lines = status::profile(
            &ProfileStatus {
                chosen: snapshot.settings.profile,
                record: snapshot.records.profile.as_ref(),
                fan_mode: &firmware.fan_mode,
                source,
                started_at: snapshot.started_at,
            },
            clock,
        );
        draw_lines(ui, &lines);
        if let Err(error) = &firmware.source {
            draw_lines(
                ui,
                &[(Tone::Danger, format!("Power source unknown: {error}"))],
            );
        }
    }
    command
}

const fn description(profile: Profile) -> &'static str {
    match profile {
        Profile::Quiet => "Quiet fans, no GPU boost",
        Profile::Balanced => "Standard fans, some GPU boost",
        Profile::Performance => "Highest limits, needs the adapter",
    }
}

fn profile_button(
    ui: &mut egui::Ui,
    profile: Profile,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let size = vec2(ui.available_width(), 58.0);
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::RadioButton,
                ui.is_enabled(),
                selected,
                profile.label(),
            )
        });
        let color = theme::profile(profile);
        let fill = if response.is_pointer_button_down_on() {
            theme::PRESSED
        } else if selected {
            theme::RAISED
        } else if response.hovered() {
            theme::RAISED.gamma_multiply(0.6)
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, theme::RADIUS_SM, fill);
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                theme::RADIUS_SM,
                Stroke::new(2.0, theme::TEXT),
                StrokeKind::Inside,
            );
        }
        // The profile's color, brightest on the chosen one.
        let mark = egui::Rect::from_min_size(rect.min + vec2(12.0, 14.0), vec2(4.0, 30.0));
        let strength = if selected { 1.0 } else { 0.45 };
        painter.rect_filled(mark, 2, color.gamma_multiply(strength));
        let left = rect.left() + 28.0;
        painter.text(
            pos2(left, rect.top() + 11.0),
            Align2::LEFT_TOP,
            profile.label(),
            FontId::new(theme::FONT_HEADING, theme::bold()),
            theme::TEXT,
        );
        painter.text(
            pos2(left, rect.bottom() - 11.0),
            Align2::LEFT_BOTTOM,
            description(profile),
            FontId::proportional(theme::FONT_SMALL),
            theme::MUTED,
        );
        response
    })
    .inner
}

/// The color of the profile in effect. A profile from before the last restart
/// or one that failed has no claim to it.
fn accent(snapshot: &Snapshot) -> Color32 {
    snapshot
        .records
        .profile
        .as_ref()
        .filter(|record| {
            record.outcome == Outcome::Applied && !record.is_from_earlier_start(snapshot.started_at)
        })
        .map_or(theme::NEUTRAL, |record| theme::profile(record.applied))
}

/// The numbers a choice changes, so its effect shows next to it.
fn now(ui: &mut egui::Ui, snapshot: &Snapshot) {
    heading(ui, "GPU power");
    let readings = Readings::new(snapshot);
    match &snapshot.gpu {
        Gpu::Awake(gpu) => {
            power_scale(ui, gpu, accent(snapshot));
            let limit = match &readings.gpu_limit {
                Ok(limit) => format!("The driver's limit is {limit} right now."),
                Err(error) => format!("Limit not readable: {error}"),
            };
            ui.label(RichText::new(limit).color(theme::MUTED))
                .on_hover_text(format!(
                    "Read from the {}. Dynamic Boost moves it while the GPU works. The \
                     firmware cannot report the limits of a profile.",
                    gpu.name
                ));
        }
        Gpu::Asleep => note(ui, "The GPU is asleep, and reading it would wake it."),
        Gpu::Absent => note(ui, "Windows lists no NVIDIA GPU."),
        Gpu::Unreadable(error) => draw_lines(
            ui,
            &[(Tone::Danger, format!("The driver did not answer: {error}"))],
        ),
    }
    ui.add_space(theme::SPACE_MD);
    egui::Grid::new("now")
        .num_columns(3)
        .striped(false)
        .min_col_width(70.0)
        .spacing(vec2(18.0, 6.0))
        .show(ui, |ui| {
            ui.label("");
            for column in ["Temperature", "Fan"] {
                ui.label(RichText::new(column).color(theme::MUTED));
            }
            ui.end_row();
            for (label, temperature, fan) in [
                ("CPU", &readings.cpu_temperature, &readings.cpu_fan),
                ("GPU", &readings.gpu_temperature, &readings.gpu_fan),
            ] {
                ui.label(RichText::new(label).color(theme::MUTED));
                value_text(ui, temperature);
                value_text(ui, fan);
                ui.end_row();
            }
        });
    if readings.cpu_temperature.is_ok() {
        ui.add_space(theme::SPACE_XS);
        small(ui, CPU_TEMPERATURE_NOTE);
    }
}

/// The GPU's draw as a bar that ends at its limit, in the color of the profile
/// that set the limit.
#[expect(
    clippy::cast_precision_loss,
    reason = "milliwatts of a laptop fit an f32 exactly"
)]
fn power_scale(ui: &mut egui::Ui, gpu: &GpuReadings, color: Color32) {
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(bar, theme::RADIUS_SM, theme::SUNKEN);
    if let (Ok(draw), Ok(limit)) = (&gpu.power_draw, &gpu.power_limit)
        && *limit > 0
    {
        let mut filled = bar;
        let share = (*draw as f32 / *limit as f32).min(1.0);
        filled.set_width(bar.width() * share);
        painter.rect_filled(filled, theme::RADIUS_SM, color.gamma_multiply(0.55));
    }
    let text = match &gpu.power_draw {
        Ok(draw) => format_watts(*draw),
        Err(error) => format!("Not readable: {error}"),
    };
    bar_text(ui, bar, &text);
}

fn bar_text(ui: &egui::Ui, bar: egui::Rect, text: &str) {
    ui.painter().text(
        bar.left_center() + vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        FontId::new(theme::FONT_HEADING, theme::bold()),
        theme::TEXT,
    );
}

fn small(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .color(theme::MUTED)
            .size(theme::FONT_SMALL),
    );
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::MUTED));
}

fn battery(
    ui: &mut egui::Ui,
    snapshot: &Snapshot,
    enabled: bool,
    clock: &Clock,
) -> Option<Command> {
    heading(ui, "Battery");
    let state = snapshot
        .firmware
        .as_ref()
        .ok()
        .map(|firmware| &firmware.charge);
    let percent = snapshot
        .battery
        .as_ref()
        .ok()
        .and_then(|battery| battery.percent);
    let stop = match state {
        Some(Ok(state)) => ChargeLimit::ALL
            .into_iter()
            .find(|limit| state.matches(*limit)),
        _ => None,
    };
    let command = charge_scale(ui, percent, stop, enabled);
    if let Some(state) = state {
        let lines = status::charge_limit(
            snapshot.settings.charge_limit,
            snapshot.records.charge_limit.as_ref(),
            state,
            clock,
        );
        draw_lines(ui, &lines);
    }
    ui.add_space(theme::SPACE_SM);
    match &snapshot.battery {
        Ok(battery) => {
            info_row(ui, "Power flow", &battery_power_text(battery));
            info_row(
                ui,
                "Time left",
                &time_left_text(battery, snapshot.external_power),
            );
            info_row(ui, "Health", &health_text(battery));
        }
        Err(error) => draw_lines(ui, &[(Tone::Danger, error.clone())]),
    }
    command
}

/// The charge as a bar, with the charge limits as stops on the same scale.
fn charge_scale(
    ui: &mut egui::Ui,
    percent: Option<u8>,
    stop: Option<ChargeLimit>,
    enabled: bool,
) -> Option<Command> {
    const STOP: egui::Vec2 = vec2(58.0, 26.0);
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), BAR + 8.0 + STOP.y),
        Sense::hover(),
    );
    // The last stop sits centered under the end of the scale.
    let width = rect.width() - STOP.x / 2.0;
    let bar = egui::Rect::from_min_size(rect.min, vec2(width, BAR));
    let x = |percent: u8| bar.left() + width * f32::from(percent.min(100)) / 100.0;
    let painter = ui.painter();
    painter.rect_filled(bar, theme::RADIUS_SM, theme::SUNKEN);
    if let Some(percent) = percent {
        let mut filled = bar;
        filled.set_right(x(percent));
        painter.rect_filled(filled, theme::RADIUS_SM, theme::PRESSED);
    }
    painter.text(
        pos2(bar.left(), rect.bottom() - STOP.y / 2.0),
        Align2::LEFT_CENTER,
        "Stop charging at",
        FontId::proportional(theme::FONT_BODY),
        theme::MUTED,
    );
    let charge = percent.map_or_else(
        || "Charge unknown".to_owned(),
        |percent| format!("{percent}%"),
    );
    bar_text(ui, bar, &charge);
    let mut command = None;
    for limit in ChargeLimit::ALL {
        let selected = stop == Some(limit);
        let x = x(limit.percent());
        let color = if selected { theme::TEXT } else { theme::BORDER };
        ui.painter()
            .vline(x, bar.top()..=bar.bottom() + 8.0, Stroke::new(2.0, color));
        let place = egui::Rect::from_min_size(pos2(x - STOP.x / 2.0, bar.bottom() + 8.0), STOP);
        let mut text = RichText::new(format!("{}%", limit.percent()));
        if selected {
            text = text.family(theme::bold()).color(theme::BACKGROUND);
        }
        let mut button = egui::Button::new(text).wrap_mode(egui::TextWrapMode::Extend);
        if selected {
            button = button.fill(theme::TEXT);
        }
        let response = ui
            .add_enabled_ui(enabled, |ui| ui.put(place, button.selected(selected)))
            .inner;
        if response.clicked() {
            command = Some(Command::SetChargeLimit(limit));
        }
    }
    command
}

fn display(ui: &mut egui::Ui, snapshot: &Snapshot) {
    heading(ui, "Display");
    let displays = match &snapshot.displays {
        Ok(displays) => displays.as_slice(),
        Err(error) => {
            draw_lines(ui, &[(Tone::Danger, error.clone())]);
            &[]
        }
    };
    for display in displays {
        let label = if display.internal {
            "Laptop panel"
        } else {
            "External"
        };
        info_row(ui, label, &display_text(display));
        if let Some(rate) = display.faster_rate() {
            draw_lines(
                ui,
                &[(
                    Tone::Warning,
                    format!(
                        "This display can run at {rate} Hz. nogimate never changes the refresh \
                         rate. Windows display settings do."
                    ),
                )],
            );
        }
    }
    let in_use = GpuMode::in_use(displays);
    info_row(ui, "GPU mode", mode_text(in_use));
    if let Ok(firmware) = &snapshot.firmware {
        let next = match &firmware.next_gpu_mode {
            Ok(value) => next_mode_line(in_use, *value),
            Err(error) => Some((
                Tone::Danger,
                format!("The mode for the next start is not readable: {error}"),
            )),
        };
        if let Some(line) = next {
            draw_lines(ui, &[line]);
        }
    }
}

fn reading<E: ToString>(
    value: Result<&u32, &E>,
    format: impl Fn(u32) -> String,
) -> Result<String, String> {
    value.map(|value| format(*value)).map_err(E::to_string)
}

fn celsius(degrees: u32) -> String {
    format!("{degrees} °C")
}

fn fan_text(rpm: u32) -> String {
    if rpm == 0 {
        "Stopped".to_owned()
    } else {
        format!("{rpm} RPM")
    }
}

/// A live value with its label, and the color of its line in a chart.
fn value_row(ui: &mut egui::Ui, label: &str, color: Color32, value: &Result<String, String>) {
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(vec2(12.0, 4.0), Sense::hover());
        ui.painter().rect_filled(mark, 2, color);
        ui.allocate_ui_with_layout(
            vec2(36.0, theme::FONT_VALUE),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(36.0);
                ui.label(RichText::new(label).color(theme::MUTED));
            },
        );
        value_text(ui, value);
    });
}

fn value_text(ui: &mut egui::Ui, value: &Result<String, String>) {
    match value {
        Ok(value) => ui.label(
            RichText::new(value)
                .family(theme::bold())
                .size(theme::FONT_VALUE),
        ),
        Err(reason) => ui.label(RichText::new(reason).color(theme::MUTED)),
    };
}

fn start_up(ui: &mut egui::Ui, snapshot: &Snapshot, enabled: bool) -> Option<Command> {
    heading(ui, "After start-up and sleep");
    let mut on = snapshot.settings.background;
    let changed = ui
        .add_enabled(
            enabled && snapshot.firmware.is_ok(),
            egui::Checkbox::new(&mut on, "Reapply my profile and charge limit"),
        )
        .changed();
    let line = match (&snapshot.background, snapshot.settings.has_choice()) {
        (Background::Running, _) => (
            Tone::Muted,
            "A copy without a window is running. It starts at sign-in.".to_owned(),
        ),
        (Background::Stopped, _) => (
            Tone::Warning,
            "Set up, but not running. It starts at the next sign-in.".to_owned(),
        ),
        (Background::Off, false) if snapshot.settings.background => (
            Tone::Muted,
            "Sets itself up when you choose a profile or a charge limit.".to_owned(),
        ),
        (Background::Off, _) if snapshot.settings.background => (
            Tone::Warning,
            "Not set up. Turn this off and on again to retry.".to_owned(),
        ),
        (Background::Off, _) => (
            Tone::Muted,
            "Off. A restart resets the power limits of your profile.".to_owned(),
        ),
        (Background::Unknown(error), _) => (Tone::Danger, error.clone()),
    };
    draw_lines(ui, &[line]);
    changed.then_some(Command::SetBackground(on))
}

/// Says which GPU mode the firmware has set for the next start, when that is
/// news.
fn next_mode_line(in_use: Option<GpuMode>, value: u32) -> Option<Line> {
    match GpuMode::from_firmware(value) {
        None => Some((
            Tone::Warning,
            format!("The firmware holds a GPU mode nogimate does not know ({value})."),
        )),
        next if next == in_use => None,
        Some(next) => Some((
            Tone::Muted,
            format!(
                "The firmware is set to {} for the next start.",
                next.label()
            ),
        )),
    }
}

/// The power flowing into or out of the battery.
fn battery_power_text(battery: &Battery) -> String {
    match battery.rate {
        Some(0) => "Not charging or discharging".to_owned(),
        Some(rate) => {
            let direction = if rate > 0 { "Charging at" } else { "Using" };
            format!("{direction} {}", format_watts(rate.unsigned_abs()))
        }
        None if battery.charging => "Charging, speed not reported".to_owned(),
        None => "Not reported by the battery".to_owned(),
    }
}

fn time_left_text(battery: &Battery, external: Option<bool>) -> String {
    match (battery.seconds_left, external) {
        (Some(seconds), _) => format!("{} (Windows' estimate)", format_duration(seconds)),
        (None, Some(true)) => "Plugged in".to_owned(),
        (None, _) => "Windows has no estimate yet".to_owned(),
    }
}

fn health_text(battery: &Battery) -> String {
    match (
        battery.health(),
        battery.full_capacity,
        battery.design_capacity,
    ) {
        (Some(health), Some(full), Some(design)) => format!(
            "{health}% ({} of {} when new)",
            format_watt_hours(full),
            format_watt_hours(design)
        ),
        _ => "Not reported by the battery".to_owned(),
    }
}

fn display_text(display: &Display) -> String {
    let rate = display.refresh_hz.map_or_else(
        || "refresh rate unknown".to_owned(),
        |rate| format!("{rate:.0} Hz"),
    );
    format!("{} × {}, {rate}", display.width, display.height)
}

const fn mode_text(mode: Option<GpuMode>) -> &'static str {
    match mode {
        Some(GpuMode::MsHybrid) => "MSHybrid, panel on the AMD GPU",
        Some(GpuMode::Discrete) => "Discrete, panel on the NVIDIA GPU",
        None => "Unknown, no AMD or NVIDIA panel",
    }
}

pub(crate) fn banner(ui: &mut egui::Ui, color: Color32, text: &str) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
        .corner_radius(theme::RADIUS_MD)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(text).color(color));
        });
    ui.add_space(theme::SPACE_MD);
}

/// Draws a labelled read-only field: a fixed-width muted label and its value.
fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(110.0, theme::FONT_BODY),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(110.0);
                ui.label(RichText::new(label).color(theme::MUTED));
            },
        );
        ui.label(value);
    });
}

pub(crate) fn draw_lines(ui: &mut egui::Ui, lines: &[Line]) {
    for (tone, text) in lines {
        let color = match tone {
            Tone::Plain => theme::TEXT,
            Tone::Muted => theme::MUTED,
            Tone::Warning => theme::WARNING,
            Tone::Danger => theme::DANGER,
        };
        ui.label(RichText::new(text).color(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_are_not_filled_in() {
        let battery = Battery::default();
        assert_eq!(battery_power_text(&battery), "Not reported by the battery");
        assert_eq!(health_text(&battery), "Not reported by the battery");
        assert_eq!(
            time_left_text(&battery, Some(false)),
            "Windows has no estimate yet"
        );
        assert_eq!(time_left_text(&battery, Some(true)), "Plugged in");
    }

    #[test]
    fn battery_power_shows_its_direction() {
        let text = |rate| {
            battery_power_text(&Battery {
                rate: Some(rate),
                ..Battery::default()
            })
        };
        assert_eq!(text(45_200), "Charging at 45.2 W");
        assert_eq!(text(-18_000), "Using 18.0 W");
        assert_eq!(text(0), "Not charging or discharging");
    }

    #[test]
    fn the_next_gpu_mode_shows_only_when_it_differs() {
        let hybrid = Some(GpuMode::MsHybrid);
        assert_eq!(next_mode_line(hybrid, 0), None);
        assert_eq!(next_mode_line(hybrid, 2), None);
        let (tone, text) = next_mode_line(hybrid, 1).expect("differs");
        assert_eq!(tone, Tone::Muted);
        assert!(text.contains("Discrete"));
        let (tone, _) = next_mode_line(hybrid, 0x81).expect("unknown");
        assert_eq!(tone, Tone::Warning);
    }
}
