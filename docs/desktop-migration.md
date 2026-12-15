# Moving from Tauri to the GPUI desktop app

## First launch

1. Save your drafts and quit both apps from the menu bar. Keep a private copy of
   `~/Library/Application Support/com.aplikali.neuron` before switching builds.
   Both apps use this folder and the same bundle identifier. No import is needed.
2. Follow the [launch guide](../app/desktop/README.md#build-and-launch). The new app
   needs Accessibility, Input Monitoring and a free local port (`127.0.0.1:47811`)
   before routing starts. Allow Bluetooth access if you use it.
3. If you haven't confirmed input in the GPUI app yet, choose **Tester pendant 15 s**.
   Check pointer movement, clicks and typing. Confirm only if input works normally.
   Let the trial expire to pause routing if anything is wrong.

## What changed

- Click the menu bar icon to open a menu in place of the old popover. Change profiles or layers and pause
  routing. Closing the window keeps the engine running and preserves drafts.
- Wake or reconnect a device to edit its assignments or select it in **Commander un appareil**.
  The foreground editor scans every 20 seconds. Press ⌘R to refresh sooner.
  **Gérer le profil → Affectations du profil** lets you review and remove assignments
  even when the device is absent.
- To delete an active mouse profile, activate another slot first. Selecting a slot for
  preview leaves the active profile unchanged.

## Checks before retiring the legacy app

Record the build, connection and result for each check. Keep the legacy sources until
the results have been reviewed. The demo and offline tests cannot verify these behaviors.

| Device | Check on a Mac |
| --- | --- |
| Basilisk V3 Pro | On USB and HyperSpeed, enter 2400 DPI and verify the reading. Try a preset step and a DPI hold. Either can restore a preset. On Bluetooth, check profile switching and the absence of direct DPI editing. |
| Naga V3 Pro | Check the matching side view and button mappings for each available plate. Verify that changing the active profile updates the displayed mappings. |
| Tartarus V2 Pro | Assign a Basilisk button to an existing keypad profile, save the Neuron profile and press the button. Verify the slot on the keypad. Check stick directions, diagonals, release and XInput click. |
| Tartarus Pro | Verify fixed key and wheel signals in the Neuron editor. It has no onboard profile selector. |
| Dygma Defy | Check wired and wireless operation, layer switching and the preview of stored macros and superkey gestures. Previewing a sequence must never play it. |

- Test sleep and wake, unplugging and reconnecting, and changing connections where supported.
  Verify device identity and drafts after each change. Check automatic switching on resume,
  pause and quit, including a manual override. Neuron should retry a sleeping Razer device after
  30 seconds. A confirmed missing slot should stop retries for that transition.
- Switch between linked and unlinked apps. Check the manual profile returns, try a Stream Deck
  command and check notices in full screen. Verify login launch if enabled. Check that quitting
  releases held inputs and restores Caps Lock when remapped.
- With the window hidden, record idle CPU and memory and try normal typing and pointing.
  Measure the time from a key press to a visible response with routing active and paused.
  Keep these results separate from [offline measurements](../README.md#offline-routing-latency).

### Onboard writes and configuration recovery

Use only authorized test devices and disposable slots. Follow the
[hardware precautions](../CONTRIBUTING.md#device-safety) for backups and readback.
A [configuration backup](../app/desktop/README.md#configuration-backups) excludes onboard memory.

- Verify a reversible button or key edit on each writable device. On a mouse, check held DPI
  and continuous side scrolling. Leave the primary click untouched.
- On a spare mouse profile, verify creation and deletion. Start on the spare, let Neuron
  switch away automatically, then delete the inactive spare. Pause and verify that Neuron
  never tries to restore the deleted slot. Restore the original switching rules afterwards.
- Test [configuration recovery](../app/desktop/README.md#recover-a-trusted-copy-on-this-mac)
  with disposable data in a separate macOS account. Verify the safety copy and the new input trial.
