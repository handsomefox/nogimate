# The firmware interface

This page describes the ACPI-WMI methods that nogimate uses, and the ones it leaves out on purpose. The source is the DSDT of a GAMING A16 3VH in [orpheus497/gigabyte-laptop-wmi](https://github.com/orpheus497/gigabyte-laptop-wmi). That dump is from BIOS FB03. [Tests for the real laptop](laptop-tests.md) lists what is confirmed on FB0C.

## Classes and methods

The firmware has one WMI device, `PNP0C14` with the UID `DCK`. It has two method blocks:

| Class | GUID | DSDT method | Job |
| --- | --- | --- | --- |
| `Nogimate_Get` | `ABBC0F6F-8EA1-11D1-00A0-C90629100000` | `WMBC` | Read |
| `Nogimate_Set` | `ABBC0F75-8EA1-11D1-00A0-C90629100000` | `WMBD` | Write |

The firmware publishes the GUIDs but not the class definitions, so Windows needs those from somewhere else. nogimate registers [`firmware.mof`](../crates/nogimate-core/src/firmware.mof) when either class is missing or lacks a method.

GiMATE registers `GB_WMIACPI_Get` and `GB_WMIACPI_Set` for the same GUIDs. nogimate does not use them. They lack the getter `0x57`, and GiMATE's uninstaller can delete them at any time. Both sets of classes work side by side.

`WMBC` returns its argument for an id it does not know. A getter that is not implemented can therefore look like it worked.

## Methods that nogimate uses

| Id | EC field | Meaning |
| --- | --- | --- |
| `0x57` | `CRAF` | Quiet fan curve, 0 or 1 |
| `0x64` | `BCPS` | Charge policy: 4 stops at the percentage, 0 charges to full |
| `0x65` | `BCPC` | Charge stop percentage |
| `0x67` | step fan bit | Step fan mode, 0 in every profile |
| `0x6A` | `ADJF` | Fixed fan speed, 0 in every profile |
| `0x71` | `FANB` | Unrestricted fan curve, 0 or 1 |
| `0xA2` | `ACST` | USB-C charging: the EC's power source masked with 4. Read-only |
| `0xE1` | `CTMP` | Slow average of the CPU temperature in °C. Read-only |
| `0xE4`, `0xE5` | `RPM1`, `RPM2` | CPU and GPU fan speed in RPM. Read-only |
| `0xE6` | CMOS `0xD0` | GPU mode for the next start. nogimate only reads it |
| `0xED` | several | Power limits of a profile. Write-only |

The WMI name of `0x57` is `SetNvThermalTarget`, but the DSDT only sets the fan bit `CRAF`. GiMATE's class does not declare its getter, although `WMBC` implements one.

## What a profile writes

A profile is five writes, in this order:

| Method | Quiet | Balanced | Performance |
| --- | --- | --- | --- |
| `0xED` power limits | 0 | 1 | 2 |
| `0x6A` fixed fan | 0 | 0 | 0 |
| `0x67` step fan | 0 | 0 | 0 |
| `0x71` unrestricted fan curve | 0 | 0 | 1 |
| `0x57` quiet fan curve | 1 | 0 | 0 |

`0xED` sets the limits of both processors. The GPU's go through NVIDIA's platform controller, `NPCF`, and the CPU's go to the EC through `ECPT`:

| Limit | Quiet | Balanced | Performance |
| --- | --- | --- | --- |
| GPU power over its base (`ACBT`, in 1/8 W) | 0 W | 5 W | 20 W |
| Dynamic Boost (`AMAT`, in 1/8 W) | 0 W | 15 W | 15 W |

The `NPCF` values are variables in the ACPI namespace, so a restart resets them. The DSDT does not check for the power adapter in `0xED`. nogimate does.

## The charge limit

The percentage is written first, then the policy. When the policy turns on, the EC takes the percentage it holds at that moment, and a wrong order leaves it at 0. For 100%, the percentage is 100 and the policy is 0.

The projects disagree on the policy value. GigabyteA16Tuner writes 1. The other three write 4. `BCPS` is 4 bits wide, so both fit. The DSDT stores the value without a check, so a successful read-back proves that the EC holds the limit, not that it obeys it.

## Methods that nogimate leaves out

**`0x51`, `SetNvPowerConfig`.** The values 0 and 1 only move `ACBT`, which `0xED` already sets. The value 3 writes 1 to CMOS `0xC7` and ejects the NVIDIA GPU. At every later start, the firmware then powers the GPU off until something writes the value 4.

**`0xE6` as a setter, `SetPEG2orSG2`.** It changes the GPU mode for the next start.

**`0xE2`, `getGpuTemp1`.** It returns the EC field `SKTC`, not the GPU's temperature. nogimate asks the NVIDIA driver instead.

## The CPU temperature runs minutes behind

`CTMP` is not a live reading. The Linux project loaded every core of a GAMING A16 5TH for two minutes. `CTMP` stayed at 66 °C for all 120 samples, while the CPU's own sensor went from 78 to 86 and down to 65 °C. The 3VH shows the same flat line. The fans still follow the real load, because the EC does not use this value for them. Windows has no documented way to read the CPU's own sensor without a kernel driver.

## The GPU mode in use

`0xE6` reads the mode that the firmware applies at the next start. To find the mode in use, nogimate asks Windows which GPU drives the laptop's panel. AMD means MSHybrid and NVIDIA means Discrete. If the two answers differ, the window shows both.

## Sleep and changes of power source

The DSDT has no S3 state, so the laptop sleeps with Modern Standby. Its `_PSR` method sets the CPU's limits again each time the adapter is connected or disconnected. For that reason, nogimate reapplies the choices after a wake and after a change of power source.
