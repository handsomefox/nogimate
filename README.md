# nogimate

[![CI](https://github.com/handsomefox/nogimate/actions/workflows/ci.yml/badge.svg)](https://github.com/handsomefox/nogimate/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

A small Windows app for the GIGABYTE GAMING A16 (GA63H) that sets the power profile and the battery charge limit, and shows what the laptop is doing. It replaces GiMATE and needs no Gigabyte software.

> [!WARNING]
> Version 0.1.0 has not run on the real laptop. It was tested in a virtual machine against a simulated firmware built from the laptop family's ACPI tables. [Tests for the real laptop](docs/laptop-tests.md) lists what is still open.

## What it does

**Control** holds the choices, next to the numbers they change.

![The Control tab with the Performance profile chosen, the charge limit scale, and the live GPU power](docs/control.png)

- **Power profile.** Quiet, Balanced, or Performance. Performance needs the power adapter. On battery or USB-C power, Balanced stands in for it until you connect the adapter.
- **Charge limit.** Charging stops at 60%, 80%, or 100%.
- **Battery.** Charge, charging speed, time left, and health.
- **Display.** Resolution, refresh rate, and the GPU mode in use (MSHybrid or Discrete). These are read-only.

**Monitor** charts the last five minutes of the GPU's power draw and limit, the temperatures, and the fan speeds.

![The Monitor tab with charts for GPU power, temperatures, and fans](docs/monitor.png)

The pictures come from the Linux build, which makes up its values.

The window reads everything every two seconds while it is on screen, and nothing while it is minimized. It does not wake a sleeping NVIDIA GPU to read it.

## Safety model

**It never changes the refresh rate.** The app only queries the display. No code in it calls a Windows function that changes a display setting.

**It cannot call the two firmware methods that can leave you without a GPU.** `SetNvPowerConfig` can cut the NVIDIA GPU's power, and one of its values stays in CMOS across restarts. `SetPEG2orSG2` changes the GPU mode for the next start. The app has no name for either one, in its code or in the WMI class it registers.

**It reads back every write that has a getter, and shows a mismatch as a failure.** The power limits of a profile have no getter. For those, the app shows when it last applied the profile, and the limit that the NVIDIA driver enforces right now. A value it cannot read shows the reason, never a guess.

**It leaves other computers alone.** If the model is not a GIGABYTE GAMING A16, the app does not touch the firmware.

[How the firmware interface works](docs/firmware.md) explains each method, with its source.

## Reapplying after a start and after sleep

A restart resets the power limits of a profile. When you choose a profile or a charge limit, the app sets up a second copy of itself without a window. That copy applies your choices at sign-in, after the laptop wakes, and when the power source changes. It sleeps in between.

The copy runs from `C:\Program Files\nogimate`, started by a scheduled task named `nogimate` with administrator rights. Only administrators can write to that folder, so another program cannot swap the file that the task runs. To remove the task and the copy, clear **Reapply my profile and charge limit** on the Control tab.

## Install

Download the latest release from the [releases page](https://github.com/handsomefox/nogimate/releases). Unpack `nogimate-<version>-windows-x86_64.zip` and run `nogimate.exe` from the folder inside it. `SHA256SUMS` beside the archive holds its checksum.

The app asks for administrator rights when it starts, because Windows allows firmware calls only with them. If you decline, the window opens with what it can read without them.

The app needs the Microsoft Visual C++ Redistributable for x64, which most Windows installations already have. If Windows reports that `VCRUNTIME140.dll` was not found, install the [latest supported redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist).

Do not run it next to GiMATE. Both write the same settings, and the last one wins.

### Remove an older definition of the firmware interface

Windows needs a description of the firmware's methods, the WMI classes `GB_WMIACPI_Get` and `GB_WMIACPI_Set`. The app registers them when they are missing, and uses the ones GiMATE left behind when they are complete. If the app reports an older definition without a method it needs, delete both classes in PowerShell as an administrator:

```powershell
([wmiclass]'root\wmi:GB_WMIACPI_Get').Delete()
([wmiclass]'root\wmi:GB_WMIACPI_Set').Delete()
```

Then start nogimate again. It registers its own.

### Uninstall

1. Choose **100%** under **Stop charging at**, unless you want to keep the limit.
2. Clear **Reapply my profile and charge limit**.
3. Delete the folder you unpacked.
4. To remove the saved choices too, delete the registry key `HKEY_LOCAL_MACHINE\SOFTWARE\nogimate`.

## Updates

The app checks this repository's GitHub releases for a new version each time it starts. To check less often, or never, open **About** > **Check for updates**. A check is one request to the GitHub API, and it sends nothing about you or your system.

When a new version is out, a chip in the header names it. Click the chip to read the notes of every release since yours, then choose **Download update**, **Skip this version**, or **Not now**. The download must match both the release's `SHA256SUMS` and the SHA-256 that GitHub records for the file. **Restart to update** moves the new `nogimate.exe` into place and reopens the app. The replaced executable stays beside it as `nogimate.exe.old` until the next start. The copy in `Program Files` follows when the new version starts.

## Diagnostics

The app writes logs to `%LOCALAPPDATA%\nogimate\logs\`. The copy without a window writes its own files there, named `nogimate-background`. If something fails, attach the newest log files to your issue.

## Development

The portable logic builds and tests on any OS, including Linux. The window runs there too, with made-up values.

```sh
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

CI runs those three commands on Ubuntu and the last two on Windows. It also runs `cargo audit` and `cargo machete`. Only the release workflow builds release binaries. Both workflows come from [handsomefox/app-workflows](https://github.com/handsomefox/app-workflows), which the other apps share.

To cross-build the Windows x86-64 app from Linux, use `cargo-xwin`:

```sh
cargo xwin build --workspace --release --target x86_64-pc-windows-msvc
```

## Credits

The firmware interface was worked out by reading these projects. No code was copied from them.

- [orpheus497/gigabyte-laptop-wmi](https://github.com/orpheus497/gigabyte-laptop-wmi), a Linux driver that includes the ACPI tables of a GAMING A16 3VH
- [cskn95/lightmate](https://github.com/cskn95/lightmate), for the GAMING A16 Pro
- [choiyoungun/a16-command](https://github.com/choiyoungun/a16-command)
- [Dapi34/GigabyteA16Tuner](https://github.com/Dapi34/GigabyteA16Tuner)

## License

Licensed under the [MIT License](LICENSE). Bundled assets keep their own licenses: the [Inter](https://rsms.me/inter/) typeface under SIL OFL 1.1, and the [Phosphor](https://phosphoricons.com/) icons under MIT.

nogimate is not affiliated with GIGABYTE.
