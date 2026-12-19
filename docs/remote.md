# Commands from other programs

Other programs on the Mac, such as a Stream Deck, can command the devices and Neuron. They send a request to a
local address, and Neuron carries the command out at once:

```text
http://127.0.0.1:47811/device/1532:00e8/profile/2
```

Neuron listens on `127.0.0.1` only, so no other computer can reach it. The address `http://127.0.0.1:47811/`
lists every command: Neuron's own, then those of each connected device, with its profiles and layers named
as in the app. Open it in a browser and copy an address from there.

### Copy an address in Neuron

Select the device, then use the terminal icon beside its name (**API locale · Stream Deck**).
Search for a saved profile or layer name, a command label or part of a URL.
Click **Copier** or move with the arrow keys and press Return to copy the highlighted
URL. Escape closes the list. Opening the list, searching and copying send no requests.
Opening the copied URL executes the command.

The list uses the last device inventory, including the active hardware profile and
keymap for scoped stick commands. Previewing a different slot does not retarget the
commands. After a hardware change, close the list and refresh with ⌘R. Devices without
an addressable command have no terminal icon.

## Stream Deck

Add a **Website** action ("Site Web" in French), paste the address, and tick **GET request in background**
("Demande GET en arrière-plan"). Nothing comes to the front, so the game keeps the focus. Without that option,
the Stream Deck opens the address in the browser.

Why an address rather than a `neuron://` link: opening a link brings the app that handles it to the front,
even a menu bar app that is already running, so the game would lose the focus for a moment. A browser game can
then release the captured mouse, and keys held in the game can drop.

The same addresses work from anything that can request a URL: `curl`, Shortcuts ("Get Contents of URL"),
Raycast, BetterTouchTool.

## Commands

After a safety stop, resume routing from Neuron and confirm the 15-second trial. A remote
`/resume` or `/toggle-pause` returns 503 when it cannot resume routing.

| Address                                | Command                                                                |
| -------------------------------------- | ---------------------------------------------------------------------- |
| `/pause`, `/resume`, `/toggle-pause`   | Pauses Neuron, resumes it, or switches between the two                 |
| `/profile/<id>`                        | Puts a profile in use, named by its file name (see `layers.md`)        |
| `/layer/<id>`                          | Selects a layer in the active profile, as in the menu bar              |
| `/device/<id>/dpi/up`, `down`, `cycle` | Moves a Razer mouse through its DPI stages, over USB                   |
| `/device/<id>/dpi/stage/<n>`           | Selects stage 1–5 from the live DPI table of a supported USB mouse     |
| `/device/<id>/wheel/tactile`           | Switches the live wheel to tactile scrolling                          |
| `/device/<id>/wheel/free-spin`         | Switches the live wheel to free spin                                  |
| `/device/<id>/wheel/toggle`            | Reads the current wheel mode and switches to the other mode           |
| `/device/<id>/profile/<n>`             | Puts profile `n` (from 1) of a Razer device in use, over Bluetooth too |
| `/device/<id>/layer/<n>`               | Moves a Dygma keyboard to its layer `n` (from 1)                       |
| `/device/<id>/layer/<n>/toggle`        | Turns a Dygma keyboard's layer `n` on or off                           |
| `/device/<id>/macro/<n>`               | Makes a Dygma keyboard play its macro `n` (from 1)                     |

For a Basilisk V3 Pro or Naga V3 Pro connected by USB cable or receiver, the index lists
each available stage with its current X and Y values. For example, `/device/razer:MOUSE/dpi/stage/2`
selects the second stage of the profile in use at request time. The mouse must be identified,
the stage must exist and any DPI hold must have ended. This leaves saved profiles unchanged.

For a supported USB mouse in tactile mode (`0`) or free spin (`1`), the catalogue lists three
wheel actions. Each checks the connected mouse and reads the live mode again after a
change. The stored mode is untouched. Wait for the response before switching again.
If a request fails, check the current mode in Neuron before retrying a toggle.

The Naga V3 Pro receiver's [provisional precision reading](../app/desktop/README.md#mouse-wheel-and-power)
(`2`) is read-only. Neuron hides all three wheel URLs and refuses saved wheel commands in
this state. There is no precision URL. A readback of `2` after a change leaves the
change unconfirmed and never triggers a retry. Refresh with **⌘R** after switching
the mode on the mouse.

A device is named as in `device` actions: a Razer device by its serial number (`razer:PM2414H26300793`), which the
page `/` shows, another one by its USB vendor and product ids (`35ef:0012`). A Razer device's ids name it too
(`1532:00e8`) when only one device uses that connection. Native Tartarus stick edits require the serial number.
Device commands work while Neuron is paused. Selecting a Neuron layer requires routing to be active. A
Dygma keyboard's layers are numbered as in Bazecor, and only while the keyboard uses its own layers alone
(`keymap.onlyCustom`): with its built-in layers, the numbers would name others, so Neuron refuses.

### Hold a DPI value or a Defy layer

Search for **Maintenir** in the device list of URLs. Each pair stays together even
when only one URL matches the search. Copy the **Appui** and **Relâchement** URLs
separately, or use [the local catalogue](http://127.0.0.1:47811/). Send the first GET on
key down and the second on key up. Wait for the press response before sending the release,
even for a short tap. Two concurrent requests can arrive in either order. For Stream Deck,
use two separate Website actions or a client that can send both events.

| Action | Press | Release |
| ------ | ----- | ------- |
| Hold 400 DPI | `/device/razer:TESTMOUSE/dpi/hold/400/press` | `/device/razer:TESTMOUSE/dpi/hold/400/release` |
| Hold layer 2 | `/device/35ef:0012/layer/2/hold/press` | `/device/35ef:0012/layer/2/hold/release` |

- Replace the example mouse ID with its serial-based ID. Use the same value in both URLs,
  from 100 to 30,000 in steps of 50. USB and HyperSpeed are supported. Neuron checks the
  serial number before changing the live DPI and leaves stored presets intact.
- Use layers 1 to 10 on a Defy with custom layers only. Neuron requires a single matching
  serial port and checks the port name and USB serial number when available. Keep the same
  keyboard connected throughout. A layer already active before the hold stays active.
- All clients share one remote hold per device. A repeated press keeps the original deadline.
  A different command or mismatched release for that hold returns 503. Repeating a completed
  release is harmless until another press starts. A physical input can still hold the same
  DPI or layer after the remote release.

Neuron attempts a release after 30 seconds, when routing pauses, or when the app quits.
An operation already in progress can delay it. A disconnected device may miss the release.
If restoration fails, reconnect the same device, refresh with ⌘R and send the same release
again before starting another hold. A retry leaves physical presses alone. If Neuron has
already quit, check the device directly. Pending releases are kept in memory only.

### Tartarus V2 Pro

Open [the local catalogue](http://127.0.0.1:47811/) with Neuron running and copy an address for
your keypad. Reload the page after changing profiles or keymaps. The list uses the same eligibility
checks as **Commander un appareil**. The following commands need an identified USB keypad on firmware 1.02.

For example, a Stream Deck button can advance to the next keymap with
`http://127.0.0.1:47811/device/1532:02eb/keymap/next` when one keypad is connected.
Each path below follows `/device/<id>/`. Choose one of the values separated by a vertical bar.

| Path | Effect |
|---|---|
| `profile/previous` or `profile/next` | Step through occupied onboard slots, wrapping at either end |
| `keymap/<n>`, `keymap/previous` or `keymap/next` | Select a reported keymap in the active profile |
| `profile/<p>/keymap/<k>/stick/mode/<analog\|4\|8\|cycle>` | Set or cycle the mode on hybrid profile 1 |
| `profile/<p>/keymap/<k>/stick/orientation/<default\|rotated\|toggle>` | Set or toggle analog orientation |
| `profile/<p>/keymap/<k>/stick/side/<left\|right\|toggle>` | Set or toggle the analog stick assignment |
| `local/route/<neuron\|gamepad\|both\|cycle>` | Change output on this Mac. Gamepad output needs OpenJoystickDriver |
| `local/rotation/<none\|left\|right\|half\|cycle>` | Apply an extra rotation on this Mac |

**A stick URL writes to the keypad.** For example,
`/device/razer:TESTPAD/profile/1/keymap/2/stick/orientation/toggle` requires that exact unit,
profile 1 and keymap 2 to be active already. It never switches to them first. Keymap selection
and native stick edits use the editor's backup and verification steps. Local commands save
preferences for the current onboard profile on this Mac. Analog and directional modes have
separate preferences, with four and eight directions sharing one set.

These commands share a worker with Tartarus bindings and work while routing is paused. Wait for
the response. A busy worker returns 503 without queuing a command. An already selected value
returns 200 without a write. If verification fails or the client times out, check the device
before trying again. A toggle or cycle sent twice can change the setting twice.

## Responses

Neuron answers `ok` with status 200, or says what went wrong:

| Status | Meaning                                                                                                |
| ------ | ------------------------------------------------------------------------------------------------------ |
| 400    | Not an HTTP/1 request, or one whose headers stop before their end                                      |
| 403    | A request Neuron does not take (see Safety)                                                            |
| 404    | An address Neuron does not know, or a Neuron profile or layer that does not exist                      |
| 405    | Anything but `GET`                                                                                     |
| 408    | Headers not received within 2 seconds                                                                  |
| 431    | Headers longer than 8 KiB                                                                              |
| 503    | The device or Neuron could not carry the command out, as for a device that is gone or has no such slot |

Neuron answers up to four requests at once, so one waiting for a slow device does not hold up the others; beyond,
it turns them away. A command for Neuron itself that is not taken within 5 seconds is given up, with 503, and
never carried out later.

## Safety

Requests sent by a web page are refused: any site could otherwise command the devices. So are those a browser
sends ahead of time, while its user types an address. Browsers say where a request comes from and why
(`Sec-Fetch-Site`, `Origin`, `Sec-Purpose`), and a site whose name leads to the Mac still names itself in
`Host`, which every request must give once, as `127.0.0.1:47811` or `localhost:47811`. Any of these headers given
twice is refused. An address typed in the browser's address bar is the user's and works. Programs running on the Mac can
send commands, as they could send keys.

Browsers older than 2023 (Safari before 16.4) do not say where a request comes from: with one of them, a web page
could send a command. The addresses carry no secret, so that they stay short and copyable.
