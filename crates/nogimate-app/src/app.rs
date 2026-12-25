//! The window: its state, its header, and the dialogs over the page.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossbeam_channel::TryRecvError;
use eframe::egui::{self, RichText};
use nogimate_platform::{self as platform, Machine};

use crate::chart::History;
use crate::page::{self, Tab, banner};
use crate::theme;
use crate::worker::{Command, Event, Snapshot, Worker};

/// How often the readings update while the window is on screen. A minimized
/// window draws no frames, so it reads nothing.
const REFRESH: Duration = Duration::from_secs(2);
/// The storage key for [`NogimateApp::update_settings`].
const UPDATE_SETTINGS_KEY: &str = "app_updates";

/// What the worker is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Idle,
    Refreshing,
    /// Applying a change. The choices stay disabled until it ends.
    Applying,
    /// The thread is gone.
    Stopped,
}

pub(crate) struct NogimateApp {
    worker: Worker,
    work: Work,
    machine: Machine,
    snapshot: Option<Box<Snapshot>>,
    history: History,
    tab: Tab,
    /// When the last refresh was asked for.
    requested: Option<Instant>,
    /// Why the last command failed, where no status line says it.
    error: Option<String>,
    logs_dir: Option<PathBuf>,
    /// Keeps this the only window.
    instance: Option<app_instance::Guard>,
    updater: app_update::Updater,
    update_settings: app_update::Settings,
    update_open: bool,
    about_open: bool,
}

impl NogimateApp {
    pub(crate) fn new(
        cc: &eframe::CreationContext<'_>,
        logs_dir: Option<PathBuf>,
        instance: Option<app_instance::Guard>,
    ) -> Self {
        theme::apply(&cc.egui_ctx);
        let update_settings = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, UPDATE_SETTINGS_KEY))
            .unwrap_or_default();
        let machine = platform::machine();
        tracing::info!(?machine, "running on");
        Self {
            worker: Worker::spawn(cc.egui_ctx.clone()),
            work: Work::Idle,
            machine,
            snapshot: None,
            history: History::default(),
            tab: Tab::Control,
            requested: None,
            error: None,
            logs_dir,
            instance,
            updater: app_update::Updater::new(crate::APP_INFO, {
                let ctx = cc.egui_ctx.clone();
                move || ctx.request_repaint()
            }),
            update_settings,
            update_open: false,
            about_open: false,
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        loop {
            match self.worker.try_recv() {
                Ok(Event::Snapshot(snapshot)) => {
                    self.history.record(&snapshot, Instant::now());
                    self.snapshot = Some(snapshot);
                    if self.work == Work::Refreshing {
                        self.work = Work::Idle;
                    }
                }
                Ok(Event::Done(result)) => {
                    self.work = Work::Idle;
                    self.error = result.err().map(|error| sentence(&error));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // A panic, which the log records. The readings on screen
                    // no longer update, so do not leave them up.
                    self.work = Work::Stopped;
                    self.snapshot = None;
                    break;
                }
            }
        }
        let due = self.requested.is_none_or(|at| at.elapsed() >= REFRESH);
        if due && self.work == Work::Idle && self.worker.send(Command::Refresh) {
            self.work = Work::Refreshing;
            self.requested = Some(Instant::now());
        }
        ctx.request_repaint_after(REFRESH);
    }

    fn run(&mut self, command: Command) {
        self.error = None;
        if self.worker.send(command) {
            self.work = Work::Applying;
        }
    }

    fn draw_header(&mut self, root: &mut egui::Ui) {
        egui::Panel::top("header")
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BACKGROUND)
                    .inner_margin(egui::Margin {
                        left: 24,
                        right: 24,
                        top: 18,
                        bottom: 10,
                    }),
            )
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(self.machine.name())
                                .family(theme::bold())
                                .size(theme::FONT_TITLE),
                        );
                        let power = self.snapshot.as_ref().map(|snapshot| page::power(snapshot));
                        ui.label(RichText::new(power.unwrap_or_default()).color(theme::MUTED));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("About").clicked() {
                            self.about_open = true;
                        }
                        if crate::update::chip(ui, &self.updater, &self.update_settings) {
                            self.update_open = true;
                        }
                    });
                });
                ui.add_space(theme::SPACE_MD);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 20.0;
                    for tab in [Tab::Control, Tab::Monitor] {
                        if page::tab(ui, tab, self.tab == tab).clicked() {
                            self.tab = tab;
                        }
                    }
                });
            });
    }

    fn draw_page(&mut self, root: &mut egui::Ui) {
        let mut command = None;
        let mut elevate = false;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BACKGROUND)
                    .inner_margin(egui::Margin::symmetric(24, 0)),
            )
            .show(root, |ui| {
                let bottom = ui.max_rect().bottom();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if platform::SIMULATED {
                            banner(
                                ui,
                                theme::WARNING,
                                "Not running on Windows. Every value here is made up.",
                            );
                        }
                        if let Some(error) = &self.error {
                            banner(ui, theme::DANGER, error);
                        }
                        let Some(snapshot) = &self.snapshot else {
                            if self.work == Work::Stopped {
                                banner(
                                    ui,
                                    theme::DANGER,
                                    "The background worker stopped. The log has the details. \
                                     Restart nogimate to continue.",
                                );
                            } else {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Reading the laptop…");
                                });
                            }
                            return;
                        };
                        elevate = page::connection(ui, snapshot);
                        let enabled = snapshot.firmware.is_ok() && self.work != Work::Applying;
                        match self.tab {
                            Tab::Control => command = page::control(ui, snapshot, enabled),
                            Tab::Monitor => page::monitor(ui, snapshot, &self.history, bottom),
                        }
                    });
            });
        if let Some(command) = command {
            self.run(command);
        }
        if elevate && crate::hand_over(&mut self.instance, root.ctx()) {
            root.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn draw_about(&mut self, ctx: &egui::Context) {
        let mut open = self.about_open;
        egui::Window::new("About nogimate")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(
                    RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION")))
                        .color(theme::MUTED),
                );
                ui.hyperlink("https://github.com/handsomefox/nogimate");
                ui.add_space(theme::SPACE_SM);
                if ui
                    .button("Check for updates")
                    .on_hover_text(
                        "Check GitHub for a new version now, and choose how often to check",
                    )
                    .clicked()
                {
                    // The updater leaves a running check or download alone.
                    self.updater.check_now();
                    self.update_open = true;
                }
                ui.add_space(theme::SPACE_MD);
                if let Some(directory) = &self.logs_dir {
                    ui.label(RichText::new("Diagnostics log").family(theme::bold()));
                    ui.label(RichText::new(directory.display().to_string()).color(theme::MUTED));
                    if ui.button("Open logs folder").clicked()
                        && let Err(error) = app_folders::open(directory)
                    {
                        self.error = Some(format!("Could not open the logs folder: {error}"));
                    }
                    ui.add_space(theme::SPACE_MD);
                }
                ui.label(
                    RichText::new(
                        "Not affiliated with GIGABYTE. Bundled fonts keep their own licenses: \
                         Inter (SIL OFL 1.1) and Phosphor (MIT).",
                    )
                    .color(theme::MUTED),
                );
            });
        self.about_open = open;
    }
}

impl eframe::App for NogimateApp {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.poll(&ctx);
        self.updater.poll(&mut self.update_settings);
        self.draw_header(root);
        self.draw_page(root);
        self.draw_about(&ctx);
        crate::update::window(
            &ctx,
            &mut self.update_open,
            &mut self.updater,
            &mut self.update_settings,
            self.work == Work::Applying,
        );
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, UPDATE_SETTINGS_KEY, &self.update_settings);
    }
}

/// Starts an error from the worker with a capital letter.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}
