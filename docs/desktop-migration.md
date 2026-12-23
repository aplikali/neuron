# Moving from Tauri to the GPUI desktop app

The GPUI app is now the only desktop build. The last revision with both apps is
[`d24650a`](https://github.com/aplikali/neuron/tree/d24650a7fa8b8deb3f6f3e6a430d7394951b1ffe/app).
Git history preserves the source code. Keep a separate backup of your configuration.

## First launch

**Run only one version of Neuron at a time.** Keep Tauri closed while GPUI runs,
including during recovery. Tauri can start even when GPUI holds the local port,
so both apps could intercept the same input. Check your login items for an older copy.

1. Save your drafts and quit both apps from the menu bar. Keep a private copy of
   `~/Library/Application Support/com.aplikali.neuron` outside that folder before switching builds.
   Both apps use this folder and the same bundle identifier. No import is needed.
2. Follow the [launch guide](../app/desktop/README.md#build-and-launch). The new app
   needs Accessibility, Input Monitoring and a free local port (`127.0.0.1:47811`)
   before routing starts. If access still fails after a signing change, check that
   macOS permissions apply to the new bundle. Allow Bluetooth access if you use it.
3. If you haven't confirmed input in the GPUI app yet, choose **Tester pendant 15 s**.
   Check pointer movement, clicks and typing. Confirm only if input works normally.
   Let the trial expire to pause routing if anything is wrong.

### Returning to a saved copy of Tauri

Quit GPUI with **Quitter Neuron**. Move the current configuration folder to a separate
private location to preserve recent edits and backups. Copy your trusted pre-migration
folder back to its original path. Check its scripts and automatic profile choices before
opening Tauri. The old app can start routing without the GPUI input trial.

## What changed

- The menu bar icon now opens a menu where you can change profiles or layers and pause
  routing. **Appareils** shows the last known device status and battery percentages.
  Opening the menu does not start a scan. Open the editor and press ⌘R for fresh readings.
  The old panel also highlighted the lowest battery at 15% or less and showed a charging
  icon. The native menu omits both indicators and the per-layer activation hints.
  Closing the window keeps the engine running and preserves drafts.
- Profiles, [shortcuts and scripts](../app/desktop/README.md#global-shortcuts) use the
  same configuration folder. The [local API](remote.md) still listens on port 47811.
- To make a Razer button detectable, select it in **Neuron** and prepare its signal
  (for example **Préparer F17**). Review the [native draft](../app/desktop/README.md#editing-onboard-memory)
  and confirm **Écrire sur l’appareil** before assigning the signal in Neuron.
- Wake or reconnect a device to edit its assignments or select it in **Commander un appareil**.
  The foreground editor scans every 20 seconds. Press ⌘R to refresh sooner.
  **Gérer le profil → Affectations du profil** lets you review and remove assignments
  even when the device is absent.
- To delete an active mouse profile, activate another slot first. Selecting a slot for
  preview leaves the active profile unchanged.

## Hardware verification checklist

Record the build, connection and result for each check. The demo and offline tests
cannot verify these behaviors.
Use a test Neuron profile and follow the [hardware precautions](../CONTRIBUTING.md#device-safety).
Before changing a device, note its active profile or layer and sensitivity. Restore those
settings after each check. Leave the primary click untouched.

| Device | Check on a Mac |
| --- | --- |
| Basilisk V3 Pro | On USB and HyperSpeed, enter 2400 DPI and verify the reading. Try a preset step, then reapply 2400 and try a DPI hold. Either action may restore a preset value. Record both readings. On Bluetooth, check profile switching and the absence of direct DPI editing. |
| Naga V3 Pro | Check the matching side view and button mappings for each available plate. Verify that changing the active profile updates the displayed mappings. |
| Tartarus V2 Pro | Assign a Basilisk side button to another existing keypad profile, save the Neuron profile and press the button. Verify the new slot and switch back to the original. Check the active keymap and indicator colors, including keymap 8 with all lights off. Keep **Disposition** open, change keymaps on the keypad and click **Actualiser**. Switch back, press ⌘R in the panel and verify that a native draft stays on its original keymap. With a safe stick binding active, open **Disposition → En direct**. Move slowly inside the deadzone and check that percentages change before a direction lights up. Confirm positive X to the right and positive Y upward after calibration, then check diagonals and return to center. Click three times and verify three presses and releases. Actions remain active. Reopen the panel and verify both counters reset. |
| Tartarus Pro | Verify fixed key and wheel signals in the Neuron editor. It has no onboard profile selector. |
| Tartarus V2 Pro analog stick | Compare onboard slots with **Disposition → Comparer les profils**. Check that the active slot stays unchanged. On already configured left and right profiles, refresh and check forward motion, diagonals and click. With no additional turn, pushing toward the cable and then right should give Up and Right on Default, Left and Up on Rotated. Compare the mouse dial and **En direct**. Verify that emulation on the other stick and triggers does not fire the binding. Return to the original slot. |
| Tartarus V2 Pro local directions | Note the current settings in **Régler dans Neuron**. Bind Up to W and Right to D in a test profile. With diagonals enabled, ↗ should hold both keys. Assign E to ↗ and check that only E fires. Disable diagonals and verify that the same movement gives W or D alone. Check the click and release at center. Try a quarter turn and a higher dead zone. Restore the original values and check that another onboard slot kept its own settings. |
| Dygma Defy | Check wired and wireless operation, layer switching and the preview of stored macros and superkey gestures. Previewing a sequence must never play it. |

- Test sleep and wake, unplugging and reconnecting, and changing connections where supported.
  Verify device identity and drafts after each change. Check automatic switching on resume,
  pause and quit, including a manual override. Neuron should retry a sleeping Razer device after
  30 seconds. A confirmed missing slot should stop retries for that transition.
- Switch between linked and unlinked apps. Check the manual profile returns, try a Stream Deck
  command and check notices in full screen. Verify login launch if enabled. Check that quitting
  releases held inputs and restores Caps Lock when remapped. Force quit Neuron with Caps Lock
  remapped, open it again, then quit: Caps Lock should work as usual.
- With the window hidden, record idle CPU and memory and try normal typing and pointing.
  Measure the time from a key press to a visible response with routing active and paused.
  Keep these results separate from [offline measurements](../README.md#offline-routing-latency).

### Onboard writes and configuration recovery

Use only authorized test devices and disposable slots. Back up onboard data before writing
and read it back after each write to verify the result.
A [configuration backup](../app/desktop/README.md#configuration-backups) excludes onboard memory.

- Verify a reversible button or key edit on each writable device. On a mouse, check held DPI
  and continuous side scrolling. Restore the original assignments when done.
- On a Tartarus V2 Pro running firmware 1.02, note the active profile, keymap, lights and
  mode. In **Disposition**, preview a different keymap, cancel, then confirm and check
  the lights and keys. Return to the original keymap. On hybrid slot 1, test each stick
  mode with actual motion and clicks. In eight-way mode with a plain Standard key already
  assigned to the center, preview a different key, confirm and verify it after a refresh.
  Restore the original click before changing modes. Check the original mode and other slots.
- On a spare mouse profile, verify creation and deletion. Start on the spare, let Neuron
  switch away automatically, then delete the inactive spare. Pause and verify that Neuron
  never tries to restore the deleted slot. Restore the original switching rules afterwards.
- Test [configuration recovery](../app/desktop/README.md#recover-a-trusted-copy-on-this-mac)
  with disposable data in a separate macOS account. Verify the safety copy and the new input trial.
