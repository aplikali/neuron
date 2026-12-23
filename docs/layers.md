# Layers

Neuron profiles add a shared set of layers over each device's own configuration. Each native profile
and layer decides what events the hardware sends. Neuron handles an event according to its device, signal
and current Neuron layer. Holding a layer on a mouse can therefore change the actions of a keyboard.

Code: `crates/neuron-core/src/input.rs` and `device_model.rs` (devices and their inputs), `profile.rs` (the
configuration) and `layer_engine.rs` (the runtime). On macOS, `crates/neuron-io/src/input` intercepts the events,
finds the device behind each one and posts what the engine decides; device models shipped with Neuron are in
`crates/neuron-devices/models`.

## Inputs and signals

- **Device:** identified by a stable `DeviceId` chosen by the I/O layer. A Razer device is named by its serial
  number (`razer:PM2414H26300793`), so that a mouse keeps its bindings whether it is on its cable, its receiver
  or Bluetooth, and two identical mice each have their own. Another device, or a Razer one Neuron has not read a
  serial number from yet, is named by its connection, its USB vendor and product ids (`1532:00e8`); once Neuron
  reads the serial number, what the configuration said of the connection goes to the unit. Two identical
  Razer devices over USB share a connection: Neuron reaches each at its address, the connection and the USB
  port it is plugged into (`1532:00ab@02144140`, from macOS's `LocationID`), and takes its events for the unit
  last met there. A wireless mouse asleep is taken for the one last seen on its receiver, at that port first
  (`units` in `settings.json`).
- **Physical control**. A key, button or wheel direction has an ID in the drawing and, where applicable,
  a position in the onboard keymap. These identify what to edit on the device.
- **Signal**. The system receives a key position (`key:f13`), mouse button (`button:4`) or wheel direction
  (`wheel:up`). The key name refers to a HID usage. A firmware-only function such as switching DPI sends
  no assignable signal. The editor excludes chords and unsupported key codes. A chord can still contain
  individual events that already have bindings. On the Tartarus V2 Pro, the four stick directions use
  `stick:up`, `stick:right`, `stick:down` and `stick:left`. The optional diagonal inputs are
  `stick:up_left`, `stick:up_right`, `stick:down_left` and `stick:down_right`. Neuron maps the selected XInput
  thumb button to `stick:click` when the active onboard profile sends it.
  Neuron opens the read-only stick transport only for profiles with stick bindings.
  Both interfaces use the live stick mode for calibration. By default diagonals press two directions. Disconnect
  releases held directions and click.
- **Assignment**. Within each Neuron layer the key is the pair of device ID and signal. Every control
  that emits the same signal on that device uses the same assignment, including across onboard profiles.
  The same signal from a different device has an independent assignment.

For example, the wheel click of one Basilisk can send `key:f13` in profile 1 Standard and `key:f14` in
profile 2 Hypershift. Gaming can map these to R and M. If Forward also sends F13, it also produces R.
Neuron needs no knowledge of the mouse's Hypershift state. A preview in the editor only chooses which
signals to display and edit. To hold a shared Neuron layer, assign a distinct signal to a physical
control and bind that signal to a Neuron `hold` action.

### Tartarus V2 Pro stick reports

The [local stick controls](../app/desktop/README.md#tartarus-v2-pro-stick) apply an optional
turn after calibration and, for analog input, a radial dead zone. A diagonal activates the two adjacent
direction bindings by default. On a higher layer, `"stick:up_right": {"type":"combine_directions"}`
restores this pair even if a lower layer assigns a dedicated action to that corner. The pair
uses the current layer's axes and keeps any shared direction held when crossing sectors.
Omitting the entry inherits the closest definition. Other diagonal actions replace both
directions, including `disabled`, which suppresses them. Neuron
checks for the binding on the layer that will remain after releasing any previous stick
motion on that device. The click stays independent. The binding is held until the sector
changes or the stick centers. A diagonal must be present on at least one motion source
to trigger its own action. In analog mode users can restrict motion to one cardinal direction at a
time, which bypasses all four diagonal bindings.
Neuron resolves the USB location, physical unit and active onboard slot from the latest
scan. Local settings are stored under `stick_tuning` by unit and slot in `settings.json`.
The optional analog `route` and digital `dpad_route` each default to `neuron`.
The two digital modes share `dpad_turn` (default `none`). Both `gamepad` and `both` leave
USB interface 0 and the stick's HID motion to OpenJoystickDriver (OJD). On a Mac
with the Tartarus V2 Pro, OJD 0.8.0 reported exclusive raw USB ownership. Its
virtual Xbox controller delivered the physical axes and click to GameController
and HardwareTester without the optional Xbox extension.

For `both`, Neuron watches the single 1532:02EB session using the signed app's
`ojd --json controller watch` command. The v1alpha6 sample has signed 16-bit axes
with Y down. Neuron reverses Y once and feeds the selected pair and thumb click
through its XInput decoder. The virtual gamepad goes directly from OJD to the game.
The [0.8.0 CLI](https://gitlab.com/xte/openjoystickdriver/OpenJoystickDriver/-/blob/0.8.0/Sources/OpenJoystickDriverCLI/Commands/Controller/ControllerWatchCommand.swift)
samples approximately every 16 ms, so very brief taps can be missed on the Neuron path.
Losing the keypad, receiving invalid data or losing the stream releases held actions.
Refresh to reconnect. No second virtual controller or global CLI installation is needed.

In four-way and eight-way mode Neuron reads the [XInput D-pad bits](https://learn.microsoft.com/en-us/windows/win32/api/xinput/ns-xinput-xinput_gamepad)
in the low nibble of byte 2 or their OJD `hat` equivalents. HID motion and emulated
thumb axes do not contribute. The keypad handles sector boundaries. In four-way mode
the maintainer observed one direction at a time. In eight-way mode with the orientation
set to Rotated, a clockwise sweep from the cable produced `West`, `NorthWest`, `North`,
`NorthEast`, `East`, `SouthEast`, `South`, `SouthWest`, `West`, then `Neutral` in OJD.
Neuron applies only the extra local D-pad turn. Invalid combinations fall back to neutral.
A detected mode change ends the previous gesture even if the old channel goes silent.

The analog mapper keeps both channels on the same settings through a held gesture. Release occurs
five percentage points below the activation threshold. When restricted to one direction,
the first source to report motion controls the gesture until both HID and XInput center.
This prevents a stale report from triggering a second press during release.
In pure analog mode the controller reports oriented axes. Neuron only adds the requested
local turn, including when the mode read succeeded but the separate orientation read failed.
Only an unknown mode keeps the historical 90° calibration
before applying that turn. The mouse preview starts with a physical movement, so it
simulates the known firmware orientation before applying the same local turn.

On firmware 1.02, HID report 11 carried motion (elements `FB` and `FC`) on two onboard profiles.
On slot 2, three stick clicks also produced three XInput press/release pairs. In reports
starting with `00 14`, mask `80` in byte 2 (zero-based) switched on and off while the XInput
axes stayed centered. On slot 1, pressing the stick produced no XInput reports.
On the Standard layer, `02/8D` returned an empty action for record `DB` on both slots.

Quit Neuron first to avoid concurrent scans. With one Tartarus V2 Pro connected, compare slots
1 and 2 without switching profiles or reading keystrokes. The first and last commands read
the active slot. Discard the comparison if it changed.

```sh
cargo run --locked -p neuron-io --example razerget -- 1532:02eb \
  05:84:01 02:8d:50:01,db,00 02:8d:50:02,db,00 \
  02:b6:50:01 02:b6:50:02 02:b9:50:01 02:b9:50:02 02:b1:50:01 02:b1:50:02 05:84:01
```

The following observations apply to firmware 1.02. Except for B7, the first byte of these
replies echoes the onboard profile slot. Slot zero reads the live state.

| GET | Observation |
| --- | --- |
| `02/B2` | Count followed by keymap numbers, observed as `08 01 02 03 04 05 06 07 08`. |
| `02/B5` | Request a profile and keymap. Both numbers are echoed. The label starts at argument offset 20. |
| `02/B6` | Selected keymap. Both the live copy and active slot 1 followed the physical selector through 1, 2, 4, 5, 1 and 8. Intermediate selections were skipped. |
| `02/B7` | Editing keymap. A size-one request with argument `00` returned a single keymap number, with no profile prefix. |
| `02/B9` | Observed stick modes: `00` analog, `01` four directions, `02` eight directions. This byte does not establish the center button assignment. |
| `02/C4` | Analog stick assignment. Observed `00` right and `01` left. |
| `02/C5` | Analog orientation. Observed `00` default and `01` rotated. |

For B6, B9, C4 and C5 the request size was `50` hex. Byte 5 of each 90-byte reply declared `02`
bytes of payload. For example, with all lights off B6 returned `00 08` live and `01 08`
on the active profile. With orange and green lit the pair was `00 04` and `01 04`, while
inactive slot 2 still returned `02 01`. The editor reads B9 live. The stored B9 on slot 1 can
follow the editing keymap even when another keymap is active.

The initial comparison showed keymap 1 on both slots. Synapse showed four directions and a
disabled click on the profile without XInput clicks. The analog profile sent clicks. After a
Synapse reset the first slot changed from `01` to `00` in B9 and clicks worked again. The reset
also changed other assignments. B1 still showed zeros after the slot, so the sequence
`04 00 12 1F 20 21` on the second slot is not required for clicks. After selecting eight
directions in Synapse on a profile labeled Profile4, both the live B9 and **hardware slot 1**
returned `02`, while slot 4 returned `00`. Confirm the actual slot from the device.

To compare analog settings, quit Neuron and connect a single keypad. Check that the active
slot and live keymap match at both ends of this read-only sequence. Only interpret C4 and C5
when the corresponding B9 is zero. The example prints at least four argument bytes, including
padding. Use only the echoed slot and the following value for these four GETs.

```sh
cargo run --locked -p neuron-io --example razerget -- 1532:02eb \
  05:84:01 02:b6:50:00 02:b9:50:00 02:c4:50:00 02:c5:50:00 \
  02:b9:50:01 02:c4:50:01 02:c5:50:01 02:b9:50:04 02:c4:50:04 02:c5:50:04 \
  02:b6:50:00 05:84:01
```

In the analog comparison, slots 1 and 4 both reported keymap 1. The C4/C5 pair was
`00/00` on slot 1 (right, default) and `01/01` on slot 4 (left, rotated). Changing just
the orientation of Profile4 to default in Synapse produced `01/00` on slot 4. Slot 1
separately reported eight directions after reconnection. With hardware slot 4 active, the
live pair matched slot 4. A 20-second check recorded six press/release pairs on the left
thumb button, positive left X for forward motion, no right input and no HID motion.
This confirms differences between slots. See the [single-slot checks](#single-slot-checks-on-firmware-102)
below for a comparison across keymaps.

In the observed USB reports the [XInput](https://learn.microsoft.com/en-us/windows/win32/api/xinput/ns-xinput-xinput_gamepad)
left button uses mask `40` in byte 2 with axes at offsets 6 and 8. The right button uses
`80` with axes at 10 and 12. Neuron selects one pair per USB location after a scan and
defaults to right when the live analog assignment is unavailable. It ignores triggers and
the other stick so controller emulation on those channels stays separate.
[Razer's rotated layout](https://www.razer.com/blog/new-razer-tartarus-v2-pro-thumbstick-options-guided-by-your-feedback)
maps physical up to left and right to up. A later test used the cable as the physical
reference. With no local turn, pushing toward the cable in pure analog mode showed
Left on Default and Down on Rotated in the old monitor. Both were a quarter turn
counterclockwise from the diagram. The earlier positive-X sample alone does not
establish a common reference for all modes.

The [indicator chart](https://dl.razerzone.com/master-guides/RazerSynapse4/TARTARUSV2PRO-00000747-en.pdf#page=7)
uses orange, green, blue, orange + green, orange + blue, green + blue, all on and all off in
that order. Changing the live keymap also changed key records read for an inactive slot even
though that slot's B6 stayed at 1. The desktop editor therefore restricts native key edits to
the active profile and requires B6 and B7 to agree before reading actuation points, immediately
before writing a key and after readback. These checks cannot
make the USB sequence atomic. Do not switch profiles or keymaps during a save.

#### Synapse 4 observations on the Tartarus V2 Pro

On 2026-12-16 the maintainer compared USBPcap summaries for reversible changes on
interface 3. Synapse showed Profile4 twice in **On-board Memory**. Its tooltip described
the first slot as hybrid storage for the last profile used. The fourth slot also held
Profile4. This explains why many requests targeted 1 and 4 in this session. It does
not establish a permanent link between those slots. Slot 0 in the GETs above is still
the live reading.

The following are class `02` requests in the filtered summaries. Numbers are hexadecimal.
`p` is the observed destination, `k` the keymap. These observations describe what Synapse
sent, not a procedure for writing to the keypad.

| Action in Synapse | Requests observed in order |
| --- | --- |
| Rotate and revert, keymaps 1 and 2 | For each of `p=01` then `04`, `37 [k]` followed by `45 [p, value]`. Rotated was `01`, default `00`. |
| Switch sides and revert, keymap 2 | Same pattern with `44 [p, value]`. Left was `01`, right `00`. |
| Four directions, eight directions, then pure analog on keymap 2 | Each time, `38 [flag]`, `36 [01, 02]`, `39 [01, mode]`, `36 [04, 02]`. The flag/mode pairs were `01/01`, `01/02`, `00/00`. No `39 [04, …]` appeared. |
| Select keymap 1 then 2, both right/default | For each selection, the pair `36 [01, k]`, `36 [04, k]` appeared twice. Synapse then repeated the side and orientation requests above with value `00`, each preceded by `37 [k]`. No `38` or `39` appeared. |

In a separate capture, Synapse showed F1 through F8 clockwise from up and F9 on the
center button. On interface 3, after selecting eight directions with `39 [01, 02]`,
Synapse sent `37 [01]` then `0D [01, DB, 00, 02, 02, 00, 42, 00, 00, 00]` (size
`0A`). This is the Standard F9 assignment on slot 1, keymap 1. The device acknowledged
it. The class 02 summary showed no matching records for F1 through F8. Do not assign
adjacent record numbers to the directions or infer that the XInput click uses this
record in analog mode.

In a Windows test with those assignments, the tester received F1, F3, F5, F7 and
the center click (F9) with Synapse running. After quitting Synapse only F9 arrived.
With digits 1–8 assigned clockwise and 9 at the center, the even digits were also
absent in Notepad. These observations leave the cause of the missing diagonals open.
Neuron resolves all eight directions locally from movement reports. It does not need
a keyboard event from the keypad for each direction.

The maintainer checked the one-byte arguments in Wireshark. In particular `37` followed
the chosen keymap before an edit. Whether it also changes the live selector is unknown.
Replies sometimes reported busy before OK without another submission. An OK does not
prove that a setting persisted, that a single destination suffices, or that changing
keymaps leaves other settings intact.

With Neuron closed and one keypad connected, compare the live analog settings with the
stored readings of the active slot. This example only reads through the device service.
The stored `02/C4` and `02/C5` queries specify a profile without a keymap. Matching values
cannot tell us which keymap was read. The live scan and stored readings are sequential.
A mismatch suppresses the preview, even if the difference came from a change between reads.

```sh
cargo run --locked -p neuron-io --example tartarus_stick
```

The preview formats a proposed side change and a proposed rotation separately. It never
sends either pair, mirrors another slot or selects a keymap. The example has no write
option. The [desktop editor](../app/desktop#tartarus-v2-pro-stick) has a separate, explicit
confirmation for each setting. It verifies the serial number on the selected USB port
and limits writes to firmware 1.02. Side and orientation require pure analog mode.
The service backs up the active keymap and checks both live and stored readings before
and after each setting change. It sends each write at most once, even when the response times
out. These checks cannot make physical selector changes atomic.

#### Standard center click on firmware 1.02

After moving the keypad from Windows to macOS, slot 1 and the live copy both reported
keymap 1, mode 02 and F9. The editing context was 1. The `02/8D` replies declared **seven**
bytes, `[p, DB, 00, 02, 02, 00, 42]`. B1 contained only zeros after the slot. A 20-second
count restricted to F1–F9 on this keypad saw two F9 presses and no F1–F8. This does
not establish how the directional assignments are stored or implemented by Synapse.

The desktop editor requires the same plain keyboard key on the live and stored Standard
records. It backs up both layers, targets the current editing context, rechecks the old
key and sends one ten-byte record. On slot 1, keymap 1, eight-way mode, F9 → F10 → F9
was verified using the device service. Only Standard DB differed between backups. All
62 records, actuation responses, mode and selectors matched the original after restoration.
The intermediate F10 was verified by readback, not by a physical press.

#### Single-slot checks on firmware 1.02

On 2026-12-16, with Neuron closed, two manual tests targeted hybrid slot 1 on keymap 2
in pure analog mode. Each edit used the observed keymap context (`02/37 [02]`) and a
single destination. Neither test sent a profile change, a keymap selection (`02/36`)
or a second edit to slot 4.

| Test | Live and slot 1 | Slots 2, 3 and 4 |
| --- | --- | --- |
| Side (`02/44`) | Right → left → right | Stayed right |
| Orientation (`02/45`) | Default → rotated → default | Stayed at default |

Keymaps 2 and 3 both started at default orientation. After unplugging and reconnecting
the keypad, keymap 2 still reported rotated. Switching to keymap 3 with the physical
selector showed default. Returning to keymap 2 showed rotated again. The live and
slot 1 readings agreed at every step. This establishes separate orientations for
these two keymaps. Side assignment and input mode still need their own checks
across keymaps and power cycles.

Two reads confirmed each changed value before reversal. After each round trip the five
stick readings and the 62 records for slot 1 on keymap 2 matched their backups. These
included both layers, the center record and analog actuation data where available.
This checks configuration readback only. It does not test physical motion or clicks.

Two additional authorized round trips on the same unit used the device service with
Neuron closed. In these tests the editing context was already suitable for the mode changes. The live
and slot 1 selectors and stick readings agreed after each step.

| Change on hybrid slot 1 | Class 02 requests, in order | Observed result |
| --- | --- | --- |
| Select a keymap | `36 [01, 03]`, then `36 [01, 02]` | B6 changed from 2 to 3 and back to 2. |
| Change mode on keymap 2 | `39 [01, 01]`, `39 [01, 02]`, `39 [01, 00]` | B9 changed from analog to four directions, eight directions and back to analog. |

The editor omits Synapse's unscoped `38` flag, duplicate writes and extra destination.
It sends `36` only for an explicit keymap selection. It limits `39` to slot 1 because
the captures never showed another destination for that command. Slots 2 through 4
continued to report analog, right and default. After each round trip the backup of
slot 1, keymap 2 matched the original byte for byte, including all 62 key records.
Those mode tests alone did not reveal which keymap would receive a change after
switching away from keymap 2.

#### Active and editing keymaps on firmware 1.02

After a failed mode edit on hybrid slot 1, live and stored B6 both indicated keymap 7.
B7 still returned 2. Live B9 indicated pure analog and stored B9 indicated four directions.
With the maintainer's approval, targeting 7 with `37 [07]` made B7 return 7 and both
modes agree on analog. A single `39 [01, 01]` then selected four directions on 7.
Targeting 7 again and sending `39 [01, 00]` restored analog.

On the authorized return to keymap 2, `36 [01, 02]` changed B6 while the first live B9
still showed analog. After `37 [02]`, live and stored B9 both showed four directions.
Neuron now verifies both B6 selectors before targeting the new keymap and only then
compares its live and stored settings. The earlier reading alone cannot distinguish
a delayed update from an effect of changing the editing context.

We restored keymap 2 to its backed-up analog mode and returned to 7. Both keymaps
matched their respective reference backups, including 62 key records each. For the
60 records with actuation points, `02/92` returned decimal 76 and 70 while editing 2,
and 127 and 121 while editing 7. No key or actuation points were written. These checks
cover immediate readback on one unit. They do not establish mode persistence after
reconnection, physical input behavior or the scope of every other setting.

#### Compare one analog key without Python

Open [tartarus_points.html](../tools/probes/tartarus_points.html) as a local file in
a browser. Use two complete, little-endian classic USBPcap captures (32 MiB each at
most). See the capture precautions below. Keep the captures private.

- Record the original travel and Rapid Trigger settings on a backed-up test key.
  Keep the same keypad, slot, keymap, layer and assignment for both captures.
  Change just one setting in Synapse and save. Restore that setting and save
  in the second capture. Check the original settings again before leaving.
- Enter the decimal USB bus and device numbers from Wireshark, the printed key
  number (1–27) and layer. Select the change and return files in that order.
  Choose **Comparer**. **Sélectionner le résumé** selects the text for manual
  copying. Share only the summary, firmware, keymap and settings tested.
- The page checks outbound interface 3 feature reports for `02/12`, using the
  analog key layout in [report.rs](../crates/neuron-devices/src/razer/report.rs).
  It groups decimal press and release bytes by slot or live copy (0) and lists packet numbers in
  capture order. It does not show assignment bytes or input events. It refuses
  more than 256 matching records per capture. A rejected matching report
  suppresses the comparison, leaving only the counts and valid rows.
- Multiple values in a slot are ambiguous. Missing records can mean a different
  command format. The report does not name the editing keymap or establish that a
  change took effect. Verify the values separately with **Lire les seuils** when available.
  Compare travel with Rapid Trigger fixed, then vary Rapid Trigger at a fixed
  travel. Do not infer millimeters or a Rapid Trigger flag from a single pair.

The offline probe test suite runs the browser fixtures with Node.js 18 or later.
Run them separately with `node --test tools/probes/test_tartarus_points.mjs`.
The page itself has no runtime dependencies outside the browser.

#### Compare private Synapse requests offline

The [comparison tool](../tools/probes/tartarus_reports.py) reads two local files. It cannot
capture USB traffic, open the keypad or replay commands. Keep raw captures outside the
repository and never upload them. They can contain keystrokes and other private data.

1. Use a backed-up spare profile. Note the firmware, hardware slot, keymap, stick settings
   and center click assignment. Identify the single `1532:02eb` keypad in Windows.
   In [Wireshark's USB details](https://www.wireshark.org/docs/dfref/u/usb.html), read
   `usb.bus_id` and `usb.device_address`. The tool cannot verify the model from these numbers.
2. Limit [USBPcap 1.5 or later](https://desowin.org/usbpcap/captureformat.html) to that device.
   Record one reversible adjustment in Synapse, such as changing only the orientation in
   pure analog mode. Stop recording. In a separate capture, restore the original value.
   Keep the same USB connection, slot and keymap throughout. Never reset a profile.
   Check the settings and assignments after each change.
3. Use full packets in classic little-endian pcap files. If needed, use
   [Save As](https://www.wireshark.org/docs/wsug_html_chunked/ChIOSaveSection.html) in Wireshark
   to convert pcapng. Run from the repository root with the actual decimal bus and device
   numbers. On Windows replace `python3` with `py -3`.

```sh
python3 -I -B tools/probes/tartarus_reports.py --bus 3 --device 9 change.pcap undo.pcap
```

Only share the printed table and counts, the settings before and after, firmware, slot and
keymap. The table counts outbound class `02` requests by interface, command, declared size
and first two argument bytes. The command, size and bytes are hexadecimal. Some Razer
commands declare the full 80-byte buffer, so the tool reports sizes `02` and `50` separately.
It excludes reads, replies and interrupt traffic.

The first two values must fit 0–4 and 0–8 and every remaining argument byte must be zero.
These limits cover the live copy, four hardware slots and eight keymaps without assuming
what either byte means. Other matching requests and invalid checksums are counted separately
without showing their contents. If either file has no comparable request, the tool prints the
counts and exits with an error. Check the target and file format. Synapse may use a different
request format. A difference cannot establish command order, device acceptance or persistence.

#### Locate candidate settings without disclosing their values

For an unknown command layout, use the same private change and return captures with
`--offsets`. For example, isolate a single change of a static color in Synapse with
brightness held constant. In another pair, keep the color constant and change only
brightness. Keep the same backed-up spare slot throughout. Exclude macros, key assignments and
profile changes. Even the offsets alone can reveal patterns in text.
The same comparison can help separate analog settings from unrelated commands.

```sh
python3 -I -B tools/probes/tartarus_reports.py --offsets --bus 3 --device 9 change.pcap undo.pcap
```

This optional mode accepts all command classes in the outbound single-report format
above and prints **no argument values**. It groups by USB interface, class/command and
declared size (the latter two are hexadecimal). The counts are decimal. Differing offsets
start at zero within the arguments, excluding the report header and checksum. Repeated
identical payloads count separately. A group seen in only one capture, or with several
distinct payloads on either side, has no offset comparison. In particular a multi-row
lighting update may be ambiguous. No rows are paired by their order of arrival.

Each file is limited to 32 MiB and 256 matching requests. A matching write with a
malformed header, declared size above 80, bad checksum or nonzero padding suppresses
the entire comparison. Other USB formats,
queries, replies and interrupt traffic are outside the comparison. A changed offset
is a lead for further testing, never a verified LED address, a unit of travel or a
command to send. Keep both captures private.

### Compatibility

Older files can contain model IDs such as `ring_click`. For each layer, starting with the current
one, the router looks for the signal first, then the legacy ID that the current device model assigns
to the signal. The first matching layer wins, including a disabled action. The router retains the
press decision through repeats and release even if the device's settings change in between.

`DeviceModel::as_set` uses the last known onboard assignments for this legacy lookup. Ambiguous
signals can lack a single physical owner. They remain directly assignable by signal. Loading a profile
keeps both kinds of IDs. Editing a legacy binding in the editor replaces just that binding with its signal.
The runtime reads the active settings again after device changes and periodically while devices are used.

## Profiles and layers

- **Profile:** an ordered list of layers, from bottom to top. The first one is the base layer. Profiles are
  switched manually for now.
- **Layer:** an id, a name, and for each device the inputs it defines. A layer can define as many or as few
  inputs as needed.
- **Action:** what an input does on a layer:
  - `keys`: press keys in order (modifiers first), release them in reverse order. Keys are positions, as games
    expect; the app shows them according to the user's keyboard layout;
  - `media`: a media key, one of `play_pause`, `previous_track`, `next_track`, `mute`, `volume_down`,
    `volume_up`, `brightness_down` and `brightness_up`. Media keys are HID consumer page usages and take no
    modifiers, so they are not part of `keys`;
  - `button`: a mouse button;
  - `scroll`: one notch of the mouse wheel, `up`, `down`, `left` or `right`
    (`{ "type": "scroll", "direction": "left" }`), the way the hand would turn it: with natural scrolling on,
    Neuron turns the notch around as macOS does for the wheel itself;
  - `layer`: engage a layer (see the modes below);
  - `text`: type a string, whatever the keyboard layout (see [shortcuts-and-scripts.md](shortcuts-and-scripts.md));
  - `script`: run JavaScript (same document);
  - `profile`: put another profile in use, named by its id (`{ "type": "profile", "profile": "elden" }`), as
    picking it in the menu bar does. The switch happens once the press is handled, and releases what Neuron
    holds, as any profile switch does;
  - `device`: send a command to a device, any of them and not only the one the input belongs to
    (`{ "type": "device", "device": "1532:00e8", "command": { "type": "dpi", "step": "up" } }`). Neuron sends it
    away from the input event, a few milliseconds later; a device that is not connected, or that cannot carry
    the command out, does nothing. The commands:
    - `dpi`: move a Razer mouse through its DPI stages, those of the profile it uses: `up` to the next stage and
      `down` to the previous one, stopping at the ends, or `cycle`, back to the first stage after the last. Neuron
      changes the stage in use in the mouse's volatile copy of that profile, so nothing is written to its memory.
      The stage stays while the mouse sleeps, and the profile's own stage comes back when the mouse switches
      profile;
    - `dpi_stage`: select an exact live stage by number, for example `{ "type": "dpi_stage", "stage": 2 }`.
      The Basilisk V3 Pro and Naga V3 Pro use the current profile's X and Y values over USB or a USB receiver.
      An unavailable stage, a pending DPI hold or an unverified mouse prevents the change. The number starts
      at 1 and never wraps. No stored profile is edited.
    - `dpi_hold`: hold a Razer mouse at a DPI while the input is held, a sniper button
      (`{ "type": "dpi_hold", "dpi": 400 }`). Released, the mouse gets back the stages it had before the press.
      Like `dpi`, it only changes the mouse's volatile copy of its profile.
      While inputs hold a mouse, the latest one held sets its DPI, and `dpi` steps do nothing. A mouse that switches
      profile meanwhile, with a `profile` command or otherwise, gets that profile's stages: the holds from before
      end, and their releases leave it alone;
    - `profile`: select an onboard profile on a Razer mouse or Tartarus V2 Pro, numbered from 1
      (`{ "type": "profile", "profile": 2 }`), as its profile button does. The buttons it handles itself at the
      factory then do what that profile makes them do (see [Device models](#device-models));
    - `tartarus` runs a [Tartarus V2 Pro command](../app/desktop/README.md#tartarus-v2-pro-commands)
      on press. The nested `action` can select `previous_profile`, `next_profile`, `previous_keymap`,
      `next_keymap` or `keymap` with a `number`. A `stick` action requires the exact onboard profile
      and keymap, for example
      `{ "type": "tartarus", "action": { "type": "stick", "profile": 1, "keymap": 2, "setting": "toggle_orientation" } }`.
      A `local` action such as `{ "type": "local", "setting": "cycle_route" }` inside the command
      changes only the Mac's settings for the current profile and input mode.
    - `layer`: engage one of a Dygma keyboard's own layers, numbered from 1 as its software does
      (`{ "type": "layer", "layer": 3, "mode": "hold" }`): `hold` while the input is held, `toggle` at each press,
      or `move_to`, that layer alone. A layer that was on before
      an input holds it stays on after, and so does one a `toggle` or a `move_to` changed while it was held: the
      last release turns off only a layer Neuron turned on for the inputs holding it. Nothing is written to the
      keyboard's memory;
    - `macro`: play one of a Dygma keyboard's macros, numbered from 1 as its software does
      (`{ "type": "macro", "number": 2 }`), at each press: the keyboard types it (`macros.trigger`, which counts
      from 0). Neuron reads the keyboard's macros first, about 50 ms, as the firmware reads them: for a macro
      it does not hold, or past the 63 it can play, the firmware would play whatever its memory holds there, so
      Neuron does nothing. Presses of the same keyboard's macros made while it plays one, or within 100 ms
      after, are ignored: they may be keys the macro typed. Other devices' commands wait until the macro ends.
      Macros are made with the keyboard's software (Bazecor); nothing is written to the keyboard's memory.

    Profiles written before `device` actions had `dpi` and `dpi_hold` actions, on the mouse the input belongs
    to: Neuron reads them as `device` actions naming that mouse, and the file follows on the next save;
  - `disabled`: do nothing.

  An input with no action on a layer is **transparent**. `disabled` is not transparent: it hides what the
  layers below define.

## Resolution

The base layer is always engaged. Other layers are engaged by layer actions. The **layer in effect** is the
highest engaged layer, by position in the profile.

What an input does on the layer in effect: its action on that layer, or, if it is transparent there, its action
on the layer right below, and so on down to the base layer. Inheritance follows the order of the layers,
whether the layers below are engaged or not, so the editor can show exactly what every input does on every
layer. An input defined on no layer down to the base keeps its native behavior: its event is passed through
unchanged, so an empty profile leaves every device working as usual.

## Layer modes

| Mode       | Effect                                                                                       |
| ---------- | -------------------------------------------------------------------------------------------- |
| `hold`     | The layer is engaged while the input is held.                                                |
| `toggle`   | Each press engages or disengages the layer.                                                  |
| `move_to`  | Disengages every layer, then engages this one. Moving to the base layer goes back to it.     |
| `one_shot` | The layer is engaged for the next press that is not itself a layer action, then disengaged.  |

Engaging the base layer with `hold`, `toggle` or `one_shot` has no effect. Actions refer to layers by id, so
layers can be reordered without breaking them; an action that refers to a missing layer does nothing and is
reported by `Profile::problems`.

A layer can also be picked by hand in the menu bar menu, which works like `move_to`: every layer is
disengaged and the picked one engaged as a toggle would, so a `toggle` of it or any `move_to` disengages it.
Picking the base layer goes back to it.

## Runtime rules

- **A release undoes its own press.** The engine remembers what each press did and its release undoes exactly
  that, even if the layer in effect changed in between. Keys and layers never get stuck.
- **Shared outputs.** When several held inputs produce the same key, media key or button, it goes up when the
  last of them is released.
- **Auto-repeat.** A repeated press of a held input repeats the last key of its action, its media key, its text,
  its script or its scroll. Mouse buttons do not repeat, so a mouse button bound to `scroll` scrolls one notch
  per click, and neither do device commands.
- **Wheel inputs** are pressed and released at once by the platform layer.
- **Reset.** Disabling Neuron or switching profiles releases every output the engine holds, ends the device
  commands inputs hold (the DPI of a `dpi_hold`, a keyboard layer held), and goes back to the base layer. Inputs still physically held are then ignored until
  released, except those that were passed through.
- When Neuron is not running or is disabled, devices behave according to their neutral configuration.

## On macOS

- An event tap sees key presses, modifier changes, mouse buttons and the wheel. It needs the Accessibility
  permission. The desktop app checks both Accessibility and Input Monitoring before startup.
  A first activation needs a confirmation click within 15 seconds. If macOS disables the tap,
  Neuron leaves it disabled and pauses routing.
- Each event names the HID service that produced it, from which Neuron finds the device's USB vendor and product
  ids, its `DeviceId`. Events posted by software name no device and go through unchanged, as do Neuron's own.
- Every mouse button is intercepted, left click included: a profile can give it another role, on one device and
  not the others. A drag follows what its button became: the drag of a button turned into another one reaches
  apps as that button's drag, and the drag of a button Neuron drops only moves the pointer. Double and triple
  clicks are counted for the clicks Neuron posts, with the interval set in System Settings.
- Each scroll event of a wheel that turns in notches is one notch: `wheel:up`, `wheel:down`, or `wheel:left`,
  `wheel:right` for a horizontal wheel, named after the way the hand moved the wheel, whatever natural
  scrolling does. Bound, the event is replaced by its action; unbound, it scrolls as usual. Trackpads and
  smooth wheels such as the Magic Mouse's scroll continuously, with no notch: their scrolling goes through
  untouched. Wheel tilts that repeat a sideways scroll while the wheel leans, as Razer mice do in their factory
  configuration, never say when they start or end: they become inputs once the device is prepared to send a key
  for each (`onboard`, below).
- macOS handles Caps Lock before the event tap. If the active profile binds it on any layer, Neuron
  temporarily changes the keyboard's `UserKeyMapping` with `hidutil`. The router treats the replacement
  key from that device as Caps Lock through release, even across a profile change. On layers where the
  key keeps its usual role, Neuron toggles capitals itself with `IOHIDSetModifierLockState`.
  - Razer and Dygma use F20. Standard keyboards use Keypad Comma (HID 0x85, macOS 0x5F in
    [Apple's translation table](https://github.com/apple-oss-distributions/IOHIDFamily/blob/main/IOHIDFamily/Cosmo_USB2ADB.c#L146-L172))
    to keep F20 available. A real key sending the replacement code on the same keyboard also acts as
    Caps Lock. The ordinary comma is unaffected.
  - The built-in filter matches internal FIFO and SPI keyboard services. External standard keyboards
    share the filter for their vendor/product pair, limited to keyboard services. Neuron skips the
    remap if their existing mappings disagree or cannot be decoded. Two presses and releases per
    keyboard produced the expected replacement code and no F20 on a FIFO MacBook and a USB Air75 V2.
  - A worker serializes changes. When the binding is no longer needed, routing pauses or Neuron quits,
    it restores the prior mapping while preserving later edits. After reconnecting, the first event
    prompts a check of the new service's mapping.
  - The temporary mapping outlives a crash or a forced quit. Neuron writes the prior mapping to
    `caps-lock.json` in its configuration folder before each change, and deletes the file once every
    mapping is restored. The next launch restores what the file lists once the startup checks pass, even
    when Neuron starts paused.
    Until then, Caps Lock sends the replacement key. Restarting the Mac or unplugging an external
    keyboard also clears the temporary mapping.
- macOS keeps the modifier state from the hardware even when Neuron drops a modifier press. While Neuron keeps
  a modifier from the system or holds one itself, it rewrites the modifier flags of every event it lets through
  or posts, from the modifiers that really reached the system.
- What an event turns into is posted right after Neuron's tap, in its place, ahead of every event that follows.
  What Neuron posts on its own (releases when switching profiles, script timers) goes in at the HID level, as
  does every media key, posted as a system-defined event like those of an Apple keyboard.

## Profile format

Neuron keeps one file per profile in the `profiles` folder of its configuration folder
(`~/Library/Application Support/com.aplikali.neuron` on macOS). A profile's id is its file name without `.json`:
shortcuts and scripts refer to profiles by id, while the app shows their `name`, so renaming a profile keeps its id
and copying a file makes a new profile. A file that cannot be read is reported and left out. `settings.json`, in the
configuration folder, holds the active profile, whether Neuron is paused, the profile each device goes to when
Neuron starts and stops, and the names given to a keyboard's own layers ([Device models](#device-models)). When it
cannot be read at launch, Neuron renames it to `settings-unreadable-<UTC date and time>.json`, says so, and starts
paused with the default settings. On first launch the folder gets one empty profile, so every device keeps working
as usual.

Profiles are stored as JSON:

```json
{
  "name": "Default",
  "layers": [
    {
      "id": "base",
      "name": "Base",
      "devices": {
        "1532:00e8": {
          "key:f19": { "type": "layer", "mode": "hold", "layer": "hypershift" },
          "button:4": { "type": "keys", "keys": ["left_shift", "1"] }
        },
        "046d:c52b": {
          "key:a": { "type": "keys", "keys": ["b"] }
        }
      }
    },
    {
      "id": "hypershift",
      "name": "Hypershift",
      "devices": {
        "1532:00e8": { "side_1": { "type": "keys", "keys": ["f1"] } },
        "1532:02eb": { "key_16": { "type": "media", "media": "volume_up" } },
        "35ef:0012": { "key:h": { "type": "disabled" } }
      }
    }
  ]
}
```

`046d:c52b` stands for a device without a model: its inputs are named after their signal. The Dygma Defy has
none either, since its keys are set on the keyboard itself: the app reads which key each position sends to draw
it, and positions that send the same key are one input: to tell them apart, the device page gives them different
keys on the keyboard (below). With the keyboard's own ten layers only (`keymap.onlyCustom`), the profile editor
draws any of them, as the keyboard plays it on top of the layers on now (a key transparent there is theirs, then
layer 0's): the layer the keyboard is on, or the one picked in the menu next to the device's. Otherwise it draws
the default layer. A profile binds the keys the keyboard sends, so a binding made on one layer's drawing applies
wherever the keyboard sends that key, on any of its layers. If the selected Neuron layer binds or inherits a
key absent from every known Defy layer or unavailable to macOS, use **Hors schéma** below the drawing to
edit or remove that binding in **Liste**. The example includes legacy physical IDs (`side_1`, `key_16`)
alongside signal bindings.

A device model:

```json
{
  "name": "Razer Naga V3 Pro",
  "inputs": [
    { "id": "ring_click", "label": "Ring finger click", "signal": "key:f19", "onboard": 57, "button": 57 },
    { "id": "below_wheel", "label": "Button below the wheel", "signal": "key:f18", "onboard": 106, "button": 106 },
    { "id": "side_1", "label": "Side 1", "signal": "key:1", "button": 64 }
  ]
}
```

An input without a signal is one Neuron cannot see, such as the Tartarus V2 Pro's Hypershift button, which the
keypad handles itself. `button` is the device's own number for the input in its profiles, which the device page
edits (below).

`onboard` is the device's own number for a button it handles itself at the factory, and which sends its signal only
where the profile in use makes it. The Razer mice handle the buttons around their wheel themselves (scroll mode,
DPI), as well as the Naga's ring-finger click and the Basilisk's trigger, and their wheel tilts repeat a sideways
scroll that never says when a tilt starts or ends. For a profile to give one of these buttons an action, the
mouse's profile in use makes it send its signal, set in the device page (below): a key of its own (the tilts send
F13 and F16), or a mouse button (the Naga's DPI buttons, left of the left click, send buttons 5 and 4). The scan
reads which profiles the mouse holds, the one in use, and what each of these buttons does in it. Where one does not
send its signal, the profile editor grays it out, says what it does there, and offers to make Neuron see it: a
click writes its signal on the normal layer of the mouse's profile in use, as a save of that button in the device
page does (backup, conflict check, read back).

Earlier versions created a profile of their own in the mouse's last slot, with these signals, and put the mouse on
it when routing started. That profile is now one of the user's: at launch, Neuron names it "Neuron" unless the
user named it, keeps putting the mouse on it where it did (`start`, below), and drops its record from the
configuration folder (`devices/`), as it drops a Defy's, from when Neuron kept a layer of its own there. With a
`settings.json` Neuron cannot read, it changes nothing.

The device page of a Razer mouse whose model gives its buttons' numbers (the Naga V3 Pro and the Basilisk V3
Pro) edits the profiles in the mouse's memory, laid out as the Defy's layers are. The header picks the profile
and the layer: the normal one, or Hypershift, the layer the mouse uses while a button set to Hypershift is held,
as Synapse sets it. A button can be set to:

- a key, with modifiers, or a media key;
- a mouse button, the wheel's four directions included;
- the next or previous DPI stage, or each stage in turn;
- a DPI while the button is held, a sensitivity clutch;
- the next or previous profile;
- Hypershift, which goes on both layers;
- the wheel's scroll mode, or a sideways scroll repeated while the button is held;
- nothing.

What the mouse's software set that Neuron does not know is kept until replaced. The left click can be changed
too, with a warning on the normal layer: set to something else there, the mouse no longer clicks, even without
Neuron. The page reads the buttons the mouse lists (`02/84`), each on both layers (`02/8C`), in about half a
second for the Basilisk. Changes stay in the page until the user saves. Neuron then reads the profile again and
writes only the buttons the user changed: if one of them changed on the mouse since the page read it (in Synapse,
for instance), nothing is written. Press ⌘R in the editor for a fresh reading. Discarding a draft only clears
local edits. On a successful check, Neuron backs up the current profile in the configuration folder under
`backups/razer-<vendor>-<product>-profile-<n>-<UTC date>.txt`. Each changed button is then written
(`02/0C`, the layer in the record's third byte) and read back.

The profile menu also creates a profile in the first empty slot, with the mouse's own settings and the DPI
stages in use, and deletes one after a second click, after a backup of its buttons. The mouse keeps one profile
at least. Names given to profiles are kept in `settings.json`
with the Defy's layer names, since profiles Neuron creates have no name area on the mouse.

The Tartarus V2 Pro's page edits its four profiles the same way, key by key on both layers, but neither creates nor
deletes one: a key with modifiers, a media key, the next or previous profile, Hypershift, or nothing. The keypad
lists none of its keys (`02/84` answers "unsupported"): its model gives each key's number, the position of its
factory key on a full keyboard (1 for the key left of 1, 0x3D for the space bar), and the round buttons by the
stick theirs (0x3B Hypershift, 0xDA keymap, 0xD9 profile; the eight-way click uses 0xDB). A key is read with `02/8D`,
`[profile, key, layer, type, size, data…]` as a mouse's button, and written with `02/12` with the analog key's
actuation and release points (read with `02/92`) kept as they are, or with `02/0D` for a button without them. The
keypad holds Hypershift as type 0x11 where the mice hold 0x0C, and a Shift or Control key as its modifier with no
key. The Tartarus Pro answers none of these commands, nor any profile one: it keeps no settings for its keys, which
Neuron's profiles remap, and its page shows what each key sends.

The Defy's device page (wired or wireless; other Dygma keyboards lay out their positions otherwise) edits the
keyboard's own layers, numbered from 1 as its software does, starting on the
one the keyboard starts on. It is laid out as the profiles are: the layer is picked in the header, the key clicked
is edited on the right, with what it does on every layer, and the keyboard's details show there while no key is
selected. The keyboard keeps no layer names, so the names given in the header's menu are Neuron's: kept in
`settings.json`, under `layer_names`, by device id then layer number (`{ "35ef:0012": { "3": "Games" } }`), as the
names of a Razer mouse's profiles are, and shown wherever the keyboard's layers are picked. A key can be set to a key with the modifiers Kaleidoscope holds along with it (left
Control, Option, Shift and Command), a media key Neuron knows, one of the layers (held, toggled or moved to), one
of the superkeys or macros the keyboard holds, transparent (the layers below decide; the page shows the default
layer's key through it), or nothing. Superkeys and macros are made with the keyboard's software (Bazecor) and
numbered from 1 as it does; the page reads them from the keyboard (`superkeys.map`, `macros.map`) to show what
each superkey does by gesture and what each macro types. The other keys the keyboard's software sets (keys that do
one thing tapped and another held, one-shot keys, light effects, mouse keys) are shown and kept as they are until
replaced. Changes stay in the page until the user saves. Neuron then reads the keymap again and applies only the
keys the user changed to it: if one of them changed on the keyboard since the page read it (in Bazecor, for
instance), nothing is written. Press ⌘R in the editor for a fresh reading. Discarding a draft only clears
local edits. On a successful check, Neuron copies the current keymap to `backups/defy-keymap-<UTC date>.txt`
in the configuration folder (never over an earlier backup), writes every layer at once (`keymap.custom`),
and reads it back to check. Profiles see the
keys the keyboard sends: a key the keyboard handles itself (a layer key, a superkey) or one that sends the same key
as another one gets a key of its own there, such as F13, for a profile to give it an action.

Routing starts when Neuron launches and when a pause ends, and stops at a pause, when the Accessibility permission
is taken away, and when Neuron quits. The device page sets, for each device whose profiles Neuron reads, the profile
(the layer, on a keyboard) Neuron puts the device on at each of these times; its card also puts one in use at once,
by hand (on a keyboard, one of its layers, alone: an empty one plays the first layer's keys). The setting is kept in `settings.json`, under
`devices`, by device id:

```json
{ "devices": { "1532:00a8": { "start": { "profile": 2 }, "stop": "keep" } } }
```

- `start`: a profile, `{ "profile": 2 }`; or `keep`, the default, nothing changes. Earlier versions' `neuron`,
  their own profile, reads as `keep` once Neuron found no such profile.
- `stop`: `previous`, the default, back to the profile the device used before routing started, unless it is no
  longer on the profile Neuron put it on: the user picked another one, with the device, the device page or a
  `profile` command; a profile, `{ "profile": 1 }`; or `keep`.

A device that does not answer, such as a sleeping mouse, is switched as soon as it does, unless the user acted on
it in the app meanwhile; on quitting, Neuron waits a few seconds at most for them all. Launched while paused,
Neuron switches nothing. These switches write nothing to the device's memory, and a change of the setting applies
from the next start or stop. On a keyboard, they need its own ten layers only (`keymap.onlyCustom`), whose numbers
the device page shows.

## Planned

- Tap/hold: one input sends an action when tapped and engages a layer when held. Telling a tap from a hold
  delays the tap action, so it is opt-in.
- More actions: macros.
- An optional "inherits from" setting per layer, defaulting to the layer below.
- Automatic profile switching.
- On-screen indication of the layer in effect (HUD and menu bar icon).

## NuPhy Air75 V2

The [Air75 V2 definition from NuPhy](https://pay.nuphy.com/pages/json-files-for-nuphy-keyboards)
maps 84 physical positions onto a 6 × 17 electrical matrix. For example, Home is
row 1, column 15 and right Control is row 3, column 14. The native editor uses this
fixed order independently of the local keyboard diagram. The regular inventory only
enumerates devices. Selecting the wired keyboard requests the dynamic keymap over the single
wired `19f5:3246` Raw HID collection (usage `ff60:0061`, 32-byte reports).

On the wired Air75 V2, `01` returned `01 00 0c` (VIA 12) and `11` returned `11 08`
(eight layers). Command `12` reads up to 28 bytes at a big-endian byte offset.
Neuron reads all 1,632 bytes, including unused cells. For each layer it compares
Fn at row 5, column 10 against an independent `04` read. The observed layer 0
reply began with `04 00 05 0a 52 21`. Reproduce the read with
`cargo run --locked -p neuron-io --example air75` with VIA closed. The probe reads
stored assignments only, without subscribing to key events or reading macro contents.

The editor limits writes to the tested matrix size, layer count and protocol version.
It checks the USB registry path, keeps one handle through the backup and verification,
and sends at most one [QMK VIA](https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c)
`05 layer row column high low` command per confirmation. It checks the echoed request
and rereads the full map, including after an acknowledgement timeout. The protocol
offers no atomic comparison and write. Keep other configurators closed until verification
finishes. Unknown keycodes are preserved.

On a wired Air75 V2, a manual round trip changed A on layer 7 (row 3, column 1)
from transparent to F13 and back. The two acknowledged writes were
`05 07 03 01 00 68` and `05 07 03 01 00 01`. Both reads matched the expected map.
A fresh final read matched all 816 initial cells. The test did not activate layer 7.

The desktop keeps the preview in memory for the lifetime of the Raw HID registry
entry. A verified write updates the diagram. A failed write, explicit refresh or
different connection discards it. The shared keyboard layer menu starts on layer 0.
Neuron uses the selected layer's keycodes to choose local signals. VIA edits the
same layer by matrix position. Transparent keys stay marked as inherited because
VIA does not tell this view which lower layers are active.

If usevia.app reports a missing V3 definition for this USB ID, unzip NuPhy's
[Air75 V2 VIA 3 archive](https://cdn.shopify.com/s/files/1/0268/7297/1373/files/nuphy-air75-v2-via3.zip?v=1715828250).
Enable **Settings → Show Design tab** and load the JSON in **Design** with V2
definitions off. Return to **Configure**. Neuron already has the matrix and
needs no import.

The observed `0x5221` on the Mac base layer is [QMK MO(1)](https://docs.qmk.fm/feature_layers).
For a new position, layer 1 must pass that same momentary action through or repeat it.
The editor protects the corresponding overlay while the base assignment is present.
Moving Fn requires two explicit, independent saves. A simulated round trip covers
placing MO(1) on A and replacing the original Fn with F13. A separate live USB read
confirmed P at both Insert and P and MO(1) at Fn.

NuPhy's [keycodes](https://github.com/nuphy-src/qmk_firmware/blob/f1856912d603800eaca227ae2e1c5c8548fdf261/quantum/keycodes.h#L41-L50)
encode TO, MO, DF, TG and OSL as `5200`, `5220`, `5240`, `5260` and `5280`
plus the layer number. Neuron accepts only targets 0–7. The published
[VIA commands](https://github.com/nuphy-src/qmk_firmware/blob/f1856912d603800eaca227ae2e1c5c8548fdf261/quantum/via.h#L62-L104)
provide no direct layer activation command. A device action or API to select a
live layer would need additional firmware support.

On a wired Air75 V2, A on layer 6 changed from transparent to MO(7) and back
using `05 06 03 01 52 27` and `05 06 03 01 00 01`. The intermediate map differed
only at that position. A fresh read matched all 816 original cells. This checks
storage only. The test did not activate a layer or capture keypresses.
