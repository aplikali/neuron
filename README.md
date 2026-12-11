# Neuron

One app to configure every input device on the desk — Razer mice and keypads, Dygma keyboards — with layers
managed by the app rather than stored on each device, so they stay in sync and can work across devices (a
Razer-style Hypershift that applies to every device at once).

Neuron is built first for gaming over streaming (GeForce NOW, Steam Link) from a Mac, with per-game profiles.
Windows support, sharing the same configuration, is planned.

> **Status: early development.** Nothing here is ready for everyday use yet.

## Goals

- **Install one app, nothing else.** No Karabiner, no Synapse, no Hammerspoon: everything is configured from
  Neuron. Libraries are embedded, not installed separately.
- **App-managed layers.** Devices keep a neutral onboard configuration; layers, profiles and remaps live in
  Neuron, which makes them easy to sync and to share between devices.
- **Portable profiles.** Keys are stored as USB HID usages, so a profile means the same thing on macOS and
  Windows and survives AZERTY/QWERTY differences.
- **Works with streaming clients.** Output is real key events that GeForce NOW and Steam Link pick up.

## What works today

- Menu bar app (Tauri) reading connected devices: battery, charging state, DPI and DPI stages, polling rate,
  firmware and the Defy's active layer.
- Profile editor in the app window: a rail of sections (profiles, devices, shortcuts, scripts), a dropdown each
  for the profile, the layer being edited and the device shown, every supported device drawn with each input's
  action on that layer (the Defy from the keys set on the keyboard, on any of its layers), and an inspector to set it (keys, with a
  searchable list or captured from the keyboard; media keys, mouse buttons, scrolling, text, script, layer
  changes, a command for any device, nothing, or inherit). Device commands step or hold a Razer mouse's DPI, put
  one of its profiles in use, engage one of a Dygma keyboard's layers or play one of its macros, from any input or shortcut. Profiles and layers can be added, renamed and deleted, and a
  profile put in use; every change is saved at once and applies to the active profile. Devices without a drawing
  yet list the inputs the profile binds.
- Razer control protocol (90-byte feature reports), onboard profiles and button mappings. The device page edits
  the profiles in the Naga's and the Basilisk's memory, button by button on the normal and the Hypershift layer
  (keys with modifiers, media keys, mouse buttons, DPI, profile, Hypershift, scrolling or nothing), creates,
  names and deletes them, and writes when the user saves, after a backup. The wheel tilts and the buttons the
  mouse handles itself (scroll mode, DPI, the Naga's ring-finger click, the Basilisk's trigger) reach Neuron's
  profiles where the mouse's profile makes them send a key of their own. The Tartarus V2 Pro's page edits its
  profiles the same way, key by key.
- Dygma Focus protocol over the keyboard's serial port. The device page edits the Defy's own layers key by key
  (keys with modifiers, media keys, layer keys, the superkeys and macros it holds, transparent or nothing), and
  writes them when the user saves, after a backup of the keymap.
- Other programs on the Mac, such as a Stream Deck, send the same device commands, and pause Neuron or switch its
  profile, with a request to a local address (`http://127.0.0.1:47811/`, see `docs/remote.md`).
- For each of these devices, the device page puts a profile (a layer, on the Defy) in use by hand, and sets the one
  Neuron puts it on when it starts, at launch or after a pause (any of them, or no change), and when it stops
  (back to the previous one, any other, or no change).
- Layer engine running on real input on macOS: every key, mouse button and wheel notch, left click included, is
  attributed to its device and routed through a profile, so a button on one device can change what another
  device does. The menu bar app routes input through the active profile, read from JSON files in its
  configuration folder. A left click on its icon opens a popover with the status, a pause switch, and one row
  each for the active profile, the layer in effect and the devices, which unfolds to switch profiles, pick a
  layer by hand or see each device's battery; a right click opens a plain menu.
- Shortcuts on key combinations, fired on press, release or double tap (⇧⇧, ⌘⌘) and filtered by profile and
  device, with a `text` action that types any character (`shortcuts.json`, see `docs/shortcuts-and-scripts.md`).
  The app lists them and edits each one: combination (picked or recorded), trigger, action, profiles and devices.
  A key or a shortcut can also engage a layer or put another profile in use.
- JavaScript scripts run by an embedded engine (QuickJS): modules in the configuration folder, a `script` action
  for shortcuts and layers, and a HUD. An accent picker in about thirty lines replaces a Hammerspoon setup. The app
  edits the modules in a code editor, says whether each one loads, and lists the shortcuts that call it.
- Tartarus V2 Pro analog stick read in both of its modes (XInput and Razer analog report) and turned into
  directional keys, with dead zone, hysteresis and adjustable diagonals. Validated in GeForce NOW and Steam
  Link with the Swift prototype; the Rust port of the engine is in `neuron-core`.

## Devices

| Device                      | Status                                                                                                                         |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Razer Naga V3 Pro           | Status, onboard button mappings decoded, model and drawing                                                                     |
| Razer Basilisk V3 Pro       | Status, onboard profiles and buttons, model and drawing (receiver or cable); status, active profile and buttons over Bluetooth |
| Razer Tartarus V2 Pro       | Status, onboard profiles and keys, analog stick (prototype)                                                                    |
| Razer Tartarus Pro          | Model and drawing (keeps no key settings of its own)                                                                           |
| Dygma Defy (wired/wireless) | Firmware, battery of each half, active layer, drawn from keymap                                                                |

## Repository layout

| Path                    | Contents                                                                          |
| ----------------------- | --------------------------------------------------------------------------------- |
| `crates/neuron-core`    | Platform-independent engine: keys, layers, profiles, stick mapping. No I/O.       |
| `crates/neuron-devices` | Device protocols as pure encode/decode logic, tested against captured bytes.      |
| `crates/neuron-io`      | Transports: hidapi (Razer), serial (Defy), the device thread, input routing.      |
| `crates/neuron-script`  | Scripts: the QuickJS engine, user modules and the `neuron` API.                   |
| `app`                   | Tauri app: React + TypeScript front end in `src`, Rust shell in `src-tauri`.      |
| `prototype/swift`       | Swift prototype that validated the stick and key output on macOS. Reference only. |
| `tools/probes`          | Standalone scripts used to reverse-engineer the devices.                          |
| `tools/backups`         | Onboard configuration backups taken before writing to a device.                   |

## Building

Requirements: macOS, Xcode Command Line Tools, [Rust](https://rustup.rs) (stable) and Node.js 22 or later.

```sh
cd app
npm install
npm run tauri dev        # run the app
npm run tauri build      # build Neuron.app
```

Checks, from the repository root:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## A word of caution

Neuron and the tools in `tools/probes` talk directly to device firmware, and some probes write to a device's
onboard memory. Back up before writing (see `tools/backups`), and read [CONTRIBUTING.md](CONTRIBUTING.md) for
the rules that keep devices safe.

Neuron is an independent project, not affiliated with or endorsed by Razer or Dygma. Product names are
trademarks of their respective owners.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your
option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this
project, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or
conditions.
