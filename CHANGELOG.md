# Changelog

## 0.1.2

- Use the app's Windows manifest, which earlier builds stored under a name that Windows ignores. It lets the app open paths longer than 260 characters on systems that allow them.
- Update the libraries that draw the window, handle dates, and call Windows, along with smaller dependencies.

## 0.1.1

- The fan curve can be read on a laptop that had GiMATE. The app registers its own WMI classes, `Nogimate_Get` and `Nogimate_Set`, and does not use the ones that GiMATE leaves behind.
- The window says that the CPU temperature is the firmware's slow average, which runs minutes behind.

## 0.1.0

The first release, for the GIGABYTE GAMING A16 (GA63H). It was tested against a simulated firmware and has not run on the real laptop. The [laptop tests](https://github.com/handsomefox/nogimate/blob/main/docs/laptop-tests.md) list what is still open.

- Choose the Quiet, Balanced, or Performance power profile, and a charge limit of 60%, 80%, or 100%.
- See the GPU's power draw and the limit in force, the temperatures, the fan speeds, the battery, and the display. The Monitor tab charts the last five minutes.
- The chosen profile and charge limit go back after sign-in, after waking, and when the power source changes.
- Works without any Gigabyte software, and never changes the refresh rate or the GPU mode.
