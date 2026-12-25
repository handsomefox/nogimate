//! The charts on the Monitor tab: what the laptop reported over the last five
//! minutes. Each chart holds one unit, so it needs only one scale.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use nogimate_core::readings::Gpu;

use crate::theme;
use crate::worker::Snapshot;

const SPAN: Duration = Duration::from_secs(300);
/// Samples further apart than this are not joined. The window was minimized,
/// or the GPU was asleep, and nobody measured what happened in between.
const MAX_GAP: Duration = Duration::from_secs(7);
/// Room above and below the scale, so a line at its end stays whole.
const PADDING: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Metric {
    /// In milliwatts, like the limit.
    GpuDraw,
    GpuLimit,
    CpuTemperature,
    GpuTemperature,
    CpuFan,
    GpuFan,
}

/// One value for each [`Metric`], in the order of its variants. A value that
/// could not be read is missing.
type Values = [Option<u32>; 6];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sample {
    at: Instant,
    values: Values,
}

impl Sample {
    const fn get(&self, metric: Metric) -> Option<u32> {
        self.values[metric as usize]
    }
}

#[derive(Debug, Default)]
pub(crate) struct History {
    samples: VecDeque<Sample>,
}

/// A line in a chart.
pub(crate) struct Series {
    pub(crate) metric: Metric,
    pub(crate) label: &'static str,
    pub(crate) color: Color32,
    /// Whether to fill the area under the line.
    pub(crate) filled: bool,
}

pub(crate) struct Chart<'a> {
    pub(crate) series: &'a [Series],
    /// The value at the bottom of the scale.
    pub(crate) bottom: u32,
    /// The top of the scale is a multiple of this.
    pub(crate) step: u32,
    pub(crate) format: fn(u32) -> String,
    pub(crate) height: f32,
}

impl History {
    pub(crate) fn record(&mut self, snapshot: &Snapshot, at: Instant) {
        let firmware = snapshot.firmware.as_ref().ok();
        let gpu = match &snapshot.gpu {
            Gpu::Awake(readings) => Some(readings),
            _ => None,
        };
        self.push(
            at,
            [
                gpu.and_then(|gpu| gpu.power_draw.as_ref().ok().copied()),
                gpu.and_then(|gpu| gpu.power_limit.as_ref().ok().copied()),
                firmware.and_then(|firmware| firmware.cpu_temperature.as_ref().ok().copied()),
                gpu.and_then(|gpu| gpu.temperature.as_ref().ok().copied()),
                firmware.and_then(|firmware| firmware.cpu_fan.as_ref().ok().copied()),
                firmware.and_then(|firmware| firmware.gpu_fan.as_ref().ok().copied()),
            ],
        );
    }

    fn push(&mut self, at: Instant, values: Values) {
        while self
            .samples
            .front()
            .is_some_and(|sample| at.saturating_duration_since(sample.at) > SPAN + MAX_GAP)
        {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample { at, values });
    }

    /// Runs of neighboring samples that all have the value.
    fn runs(&self, metric: Metric) -> Vec<Vec<(Instant, u32)>> {
        let mut runs: Vec<Vec<(Instant, u32)>> = Vec::new();
        let mut previous: Option<Instant> = None;
        for sample in &self.samples {
            let Some(value) = sample.get(metric) else {
                previous = None;
                continue;
            };
            let joined =
                previous.is_some_and(|at| sample.at.saturating_duration_since(at) <= MAX_GAP);
            match runs.last_mut() {
                Some(run) if joined => run.push((sample.at, value)),
                _ => runs.push(vec![(sample.at, value)]),
            }
            previous = Some(sample.at);
        }
        runs
    }

    /// The top of a chart's scale: the next step above everything on it.
    fn top(&self, chart: &Chart<'_>) -> u32 {
        let highest = self
            .samples
            .iter()
            .flat_map(|sample| {
                chart
                    .series
                    .iter()
                    .filter_map(|series| sample.get(series.metric))
            })
            .max()
            .unwrap_or(0)
            .max(chart.bottom);
        (highest / chart.step + 1) * chart.step
    }

    /// Draws a chart. `empty` is what to say when there is nothing to read now.
    pub(crate) fn show(&self, ui: &mut egui::Ui, chart: &Chart<'_>, now: Instant, empty: &str) {
        let size = vec2(ui.available_width(), chart.height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, theme::RADIUS_SM, theme::SUNKEN);
        let scale = Scale {
            plot: rect.shrink2(vec2(0.0, PADDING)),
            now,
            bottom: chart.bottom,
            top: self.top(chart),
        };
        for series in chart.series {
            for run in self.runs(series.metric) {
                let line: Vec<Pos2> = run
                    .iter()
                    .map(|(at, value)| pos2(scale.x(*at), scale.y(*value)))
                    .collect();
                if series.filled {
                    painter.add(area(&line, rect.bottom(), series.color));
                }
                painter.add(Shape::line(line, Stroke::new(2.0, series.color)));
            }
        }
        let label = |place: Pos2, anchor: Align2, text: String| {
            let font = FontId::proportional(theme::FONT_SMALL);
            painter.text(place, anchor, text, font, theme::MUTED);
        };
        let (left, right) = (rect.left() + 10.0, rect.right() - 10.0);
        let low = rect.bottom() - 5.0;
        label(
            pos2(left, rect.top() + 5.0),
            Align2::LEFT_TOP,
            (chart.format)(scale.top),
        );
        label(pos2(left, low), Align2::LEFT_BOTTOM, "5 min ago".to_owned());
        label(pos2(right, low), Align2::RIGHT_BOTTOM, "now".to_owned());
        if !empty.is_empty() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                empty,
                FontId::proportional(theme::FONT_BODY),
                theme::MUTED,
            );
        }
        if let Some(pointer) = response.hover_pos()
            && let Some(sample) = self.nearest(&scale, pointer.x)
        {
            let x = scale.x(sample.at);
            painter.vline(x, rect.y_range(), Stroke::new(1.0, theme::MUTED));
            for series in chart.series {
                if let Some(value) = sample.get(series.metric) {
                    let ring = Stroke::new(2.0, theme::SUNKEN);
                    painter.circle(pos2(x, scale.y(value)), 5.0, series.color, ring);
                }
            }
            let age = now.saturating_duration_since(sample.at).as_secs();
            response.on_hover_ui_at_pointer(|ui| {
                ui.label(format!("{age} s ago"));
                for series in chart.series {
                    let value = sample
                        .get(series.metric)
                        .map_or_else(|| "not read".to_owned(), chart.format);
                    ui.label(format!("{} {value}", series.label));
                }
            });
        }
    }

    fn nearest(&self, scale: &Scale, x: f32) -> Option<Sample> {
        self.samples
            .iter()
            .filter(|sample| scale.x(sample.at) >= scale.plot.left())
            .min_by(|a, b| {
                let distance = |sample: &Sample| (scale.x(sample.at) - x).abs();
                distance(a).total_cmp(&distance(b))
            })
            .copied()
    }
}

struct Scale {
    plot: Rect,
    now: Instant,
    bottom: u32,
    top: u32,
}

impl Scale {
    fn x(&self, at: Instant) -> f32 {
        let age = self.now.saturating_duration_since(at).as_secs_f32();
        self.plot.right() - age / SPAN.as_secs_f32() * self.plot.width()
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "milliwatts, degrees, and RPM of a laptop fit an f32 exactly"
    )]
    fn y(&self, value: u32) -> f32 {
        let above = value.saturating_sub(self.bottom) as f32;
        let range = (self.top - self.bottom) as f32;
        self.plot.bottom() - above / range * self.plot.height()
    }
}

/// Fills between a line and the baseline as one mesh, so neighboring pieces
/// leave no seam.
fn area(line: &[Pos2], bottom: f32, color: Color32) -> Shape {
    let mut mesh = egui::Mesh::default();
    let fill = color.gamma_multiply(0.22);
    for (index, point) in (0_u32..).step_by(2).zip(line) {
        mesh.colored_vertex(*point, fill);
        mesh.colored_vertex(pos2(point.x, bottom), fill);
        if index > 0 {
            mesh.add_triangle(index - 2, index - 1, index);
            mesh.add_triangle(index - 1, index, index + 1);
        }
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    const POWER: Chart<'static> = Chart {
        series: &[
            Series {
                metric: Metric::GpuDraw,
                label: "Draw",
                color: Color32::WHITE,
                filled: true,
            },
            Series {
                metric: Metric::GpuLimit,
                label: "Limit",
                color: Color32::WHITE,
                filled: false,
            },
        ],
        bottom: 0,
        step: 25_000,
        format: |value| value.to_string(),
        height: 100.0,
    };

    fn power(draw: Option<u32>, limit: Option<u32>) -> Values {
        [draw, limit, None, None, None, None]
    }

    #[test]
    fn gaps_stay_open() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let limit = Some(85_000);
        let mut history = History::default();
        history.push(at(0), power(Some(10_000), limit));
        history.push(at(2), power(Some(20_000), limit));
        history.push(at(4), power(None, None));
        history.push(at(6), power(Some(30_000), limit));
        history.push(at(8), power(None, limit));
        history.push(at(60), power(Some(40_000), limit));
        let lengths = |metric| {
            let runs = history.runs(metric);
            runs.iter().map(Vec::len).collect::<Vec<_>>()
        };
        assert_eq!(lengths(Metric::GpuDraw), [2, 1, 1]);
        assert_eq!(lengths(Metric::GpuLimit), [2, 2, 1]);
        assert_eq!(history.top(&POWER), 100_000);
    }

    #[test]
    fn old_samples_go_away() {
        let start = Instant::now();
        let mut history = History::default();
        history.push(start, power(Some(90_000), None));
        history.push(start + SPAN * 2, power(None, None));
        assert_eq!(history.samples.len(), 1);
        assert_eq!(history.top(&POWER), 25_000);
    }
}
