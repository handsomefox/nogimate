# Repository guidelines

The [README](README.md) covers what the app does, its safety model, and the build and check commands. [The firmware interface](docs/firmware.md) covers what each firmware method does and where that is known from. This page covers the rules for changing the app.

## Where code goes

The workspace is layered so that everything portable stays testable on Linux:

- `nogimate-core` holds the firmware methods, what a profile writes, the charge limit, the reapply rules, and a simulated firmware for tests. It reaches the firmware only through the `Firmware` trait.
- `nogimate-platform` wraps Windows: WMI, the NVIDIA driver, power events, displays, the registry, and the scheduled task. Off Windows, `simulated.rs` stands in for all of it.
- `nogimate-app` is the egui desktop binary, and the only crate that may depend on egui. `--background` starts it without a window.
- The shared crates come from [handsomefox/app-internals](https://github.com/handsomefox/app-internals), pinned to a tag: `app-update` updates the app from its GitHub releases, `app-update-ui` draws the update dialog's content, `app-diagnostics` writes the log files, `app-folders` finds `%LOCALAPPDATA%`, `app-elevation` starts the copy with administrator rights, and `app-instance` keeps one window open. That repository's `AGENTS.md` covers changing them. `nogimate-app/src/update.rs` holds this app's chip, its window, and the `Look` that themes the dialog.

## Do not add the firmware methods that are left out

`SetNvPowerConfig` (`0x51`) and the setter `SetPEG2orSG2` (`0xE6`) stay out of the `Setter` enum and out of `firmware.mof`. The first can power the NVIDIA GPU off at every start. The second changes the GPU mode. Adding either one needs the owner's approval first.

Nothing in the app may change a display setting. `display.rs` only queries.

## Trust the DSDT over other projects

Before you add or change a firmware call, read its case in `WMBC` and `WMBD`, not only another tool's code. The tools disagree with each other, and method names do not always say what a method does. Write what you find in `docs/firmware.md`, with the EC field.

`Machine::is_supported` decides where the app may write. Extend it only to a model whose DSDT you have read.

## Never show a guess

- Read back every write that has a getter with `write_checked`, and keep the failure in the record that the window shows.
- A value that could not be read stays an error or `None` up to the screen, with its reason. Do not substitute 0 or the last value.
- What the app only remembers writing, such as the power half of a profile, must read as remembered: "last applied at".
- A gap between samples stays a gap in the charts.

## Two copies write to the firmware

The window and the background copy both react to power events. Every write happens under `FirmwareLock`, and `already_done` lets the second copy skip its turn. Keep both when you add a trigger.

The scheduled task runs with administrator rights and no prompt. It must only ever run the copy in `Program Files`, never the downloaded file. Files that an elevated step reads go there too, as the MOF file in `register_schema` does.

## Tests

Unit tests live beside their implementations in `#[cfg(test)]` modules. `SimFirmware` behaves like the DSDT, including the failures, so cover the rejection path as well.

CI cannot reach WMI, the scheduled task, or power events. Exercise those by hand on Windows. A virtual machine can run all of them if its ACPI tables include a `PNP0C14` device with the DSDT's `_WDG`, `WMBC`, and `WMBD`. What only the laptop can show is in [Tests for the real laptop](docs/laptop-tests.md). For an app update, run a debug build with `APP_UPDATE_PRETEND_VERSION` set to an older version.

## CI and releases

`.github/workflows/ci.yml` and `release.yml` only call the shared workflows in [handsomefox/app-workflows](https://github.com/handsomefox/app-workflows), pinned by commit. The checks, the release steps, and the CI tool pins live there, and its `AGENTS.md` covers changing them. Dependabot moves the pin when that repository releases.

CI runs actionlint and `zizmor --persona pedantic` on every push. Run both before you push a workflow change.
