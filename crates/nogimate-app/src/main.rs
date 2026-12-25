//! nogimate: power profiles, the battery charge limit, and live readings for
//! the GIGABYTE GAMING A16, without GiMATE. This binary hosts the egui window
//! and, started with `--background`, the copy that reapplies the choices. The
//! Windows integration lives in `nogimate-platform` and the portable logic in
//! `nogimate-core`.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod apply;
mod background;
mod chart;
mod page;
mod status;
mod theme;
mod update;
mod worker;

use eframe::egui;

fn main() -> eframe::Result {
    let in_background = std::env::args_os().any(|argument| argument == "--background");
    // The two copies run at the same time, so each writes its own log.
    let log = if in_background {
        "nogimate-background"
    } else {
        nogimate_core::APP_SLUG
    };
    let logs_dir = app_diagnostics::init(nogimate_platform::logs_dir().as_deref(), log, "info");
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        in_background,
        "nogimate starting"
    );
    if in_background {
        background::run();
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(nogimate_core::APP_TITLE)
            .with_inner_size([920.0, 780.0])
            .with_min_inner_size([720.0, 520.0])
            .with_icon(app_icon()),
        ..Default::default()
    };
    // The window owns the guard, so an updated copy started below finds the
    // lock free.
    let result = {
        let Some(instance) = enter() else {
            return Ok(());
        };

        eframe::run_native(
            nogimate_core::APP_TITLE,
            options,
            Box::new(|cc| {
                if let Some(guard) = &instance {
                    bring_forward_on_activate(guard, &cc.egui_ctx);
                }
                Ok(Box::new(app::NogimateApp::new(cc, logs_dir, instance)))
            }),
        )
    };
    // eframe saves the app's state before `run_native` returns, so the
    // updated copy starts from everything this one knew.
    if let Err(error) = app_update::restart_if_requested() {
        tracing::error!(%error, "could not start the updated app");
    }
    result
}

/// Where this app's releases are published.
const APP_INFO: app_update::AppInfo = app_update::AppInfo {
    name: nogimate_core::APP_TITLE,
    owner: "handsomefox",
    repo: "nogimate",
    bin: "nogimate",
    version: env!("CARGO_PKG_VERSION"),
};

/// Takes the single-instance lock, with administrator rights unless the user
/// declined them. `None` means another copy has the window or takes over.
#[expect(
    clippy::option_option,
    reason = "exiting and running unguarded are different answers"
)]
fn enter() -> Option<Option<app_instance::Guard>> {
    if !nogimate_platform::is_elevated() {
        // Finds out whether a window is open, and frees the lock right away
        // for the copy with administrator rights.
        acquire()?;
        if start_elevated() {
            return None;
        }
    }
    acquire()
}

/// Takes the single-instance lock. A second launch brings the first copy's
/// window forward instead of opening another. The outer `None` means another copy has the
/// window and was asked to come forward. The inner one means the lock failed,
/// and the app runs without it rather than refuse to start.
#[expect(
    clippy::option_option,
    reason = "exiting and running unguarded are different answers"
)]
fn acquire() -> Option<Option<app_instance::Guard>> {
    match app_instance::acquire(APP_INFO.bin) {
        Ok(app_instance::Instance::Primary(guard)) => Some(Some(guard)),
        Ok(app_instance::Instance::Secondary) => {
            tracing::info!("another copy is running; asked it to come forward");
            None
        }
        Err(error) => {
            tracing::warn!(%error, "running without the single-instance lock");
            Some(None)
        }
    }
}

/// Starts this executable again with administrator rights, which every
/// firmware call needs. Returns false when the user declined the prompt; the
/// window then opens with what it can read without them.
fn start_elevated() -> bool {
    let started = std::env::current_exe()
        .map_err(app_elevation::Error::from)
        .and_then(|executable| app_elevation::Command::new(executable).spawn());
    match started {
        Ok(child) => {
            tracing::info!(
                id = child.id(),
                "continuing in a copy with administrator rights"
            );
            true
        }
        Err(app_elevation::Error::Cancelled) => {
            tracing::info!("the administrator prompt was declined");
            false
        }
        Err(error) => {
            tracing::error!(%error, "could not start with administrator rights");
            false
        }
    }
}

/// Moves an open window to a copy with administrator rights. That copy needs
/// the lock, so the window gives it up first and takes it back when the user
/// declines. Returns whether the window should close.
pub(crate) fn hand_over(instance: &mut Option<app_instance::Guard>, ctx: &egui::Context) -> bool {
    *instance = None;
    if start_elevated() {
        return true;
    }
    *instance = acquire().flatten();
    if let Some(guard) = instance {
        bring_forward_on_activate(guard, ctx);
    }
    false
}

/// Restores and focuses the window whenever another launch signals.
fn bring_forward_on_activate(guard: &app_instance::Guard, ctx: &egui::Context) {
    let ctx = ctx.clone();
    let watching = guard.on_activate(move || {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    });
    if let Err(error) = watching {
        tracing::warn!(%error, "a second launch will not bring this window forward");
    }
}

fn app_icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.png");
    match image::load_from_memory(bytes) {
        Ok(decoded) => {
            let rgba = decoded.into_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        }
        Err(err) => {
            tracing::warn!("failed to decode window icon: {err}");
            egui::IconData::default()
        }
    }
}
