# Tests for the real laptop

nogimate was tested against a simulated firmware in a virtual machine. These points need the laptop itself. Uninstall GiMATE before you start.

Version 0.1.0 confirmed these on a GAMING A16 3VH (GA63VH) with BIOS FB0C:

- The app recognizes the laptop, and the firmware calls work.
- The firmware reports the barrel adapter as an adapter, so Performance is available.
- Every write that was read back held: the charge limit, and the fan switches of Balanced and Performance except `0x57`.
- The app finds Discrete mode from the GPU that drives the panel, and the panel runs at 165 Hz.

## First start

1. Run `nogimate.exe` and accept the administrator prompt. The header names the laptop, and no yellow banner shows. If the app says that this is not a GAMING A16, the model strings differ from what it expects. The newest log has them on the line that starts with `running on`.
2. Compare the GPU temperature and the fan speeds with a tool you trust, such as HWiNFO. The CPU temperature runs minutes behind.
3. Restart Windows and open the app again. The firmware values still show.

## Power profiles, on the adapter

4. Choose **Performance**. If it is disabled, the firmware reports the barrel adapter as USB-C power.
5. Put a steady load on the GPU, and watch the limit on the Monitor tab for 30 seconds in each profile. Dynamic Boost moves the limit, so compare the lowest values. Expect about 5 W more in Balanced than in Quiet, and about 15 W more again in Performance.
6. Listen to the fans in each profile. The line **Fan curve in the firmware** must match your choice.

## Unplugging and sleep

7. With Performance chosen, unplug the adapter. After about 5 seconds, the window says that Balanced stands in. Plug it in again, and Performance returns.
8. Connect a USB-C charger instead of the adapter. The header says **On USB-C power**, and Performance is disabled.
9. Close the window and let the laptop sleep for 10 minutes. After you wake it, open the app. The profile line says **after waking**.
10. Repeat step 9 with hibernation, and with **Shut down** followed by a normal start. Windows does not document whether its resume notification arrives after Modern Standby.
11. After each of these, compare the GPU limit under load with step 5.

## Charge limit

12. Below 60% charge, choose **60%** and leave the adapter connected. Charging must stop at about 60%. This is the test for the policy value 4.
13. Repeat with **80%**.
14. Shut down with the limit on, and charge the laptop while it is off. Check whether the limit held.
15. Choose **100%**. Charging continues to full.

## GPU and display

16. On battery, close every program that uses the NVIDIA GPU and leave the window open. Within a few minutes, the app must say that the GPU is asleep. If it never does, open Windows **Settings** > **System** > **Display** > **Graphics** and set nogimate to the power-saving GPU. Then test again.
17. Compare **GPU mode** with the mode you set in the BIOS or in GiMATE.
18. Use the laptop for a few days. The refresh rate must stay at 165 Hz.
