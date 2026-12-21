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

- One Rust application with a GPUI editor and a menu bar icon. Closing the window keeps the input engine
  and unsaved drafts in memory. Open Neuron from the menu to return to the same device and profile.
- The sidebar lists devices. Each device has its own live settings, native mappings and Neuron assignments.
  The two editing targets share the same device view. A preview of a Razer profile, Standard or Hypershift
  mapping, or Defy layer leaves the hardware alone. The gear next to the device name controls the active
  slot, DPI stages, polling rate and supported mouse wheel and power settings.
- Create, duplicate, rename and delete Neuron profiles and layers. Save a draft with ⌘S. An active profile
  updates immediately. Link a saved profile to macOS apps to use it while one of them is in front.
  See the [editor guide](app/desktop#application-profiles).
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
- Pause routing in the sidebar or menu. The menu switches profiles and layers, shows battery levels,
  reopens the editor on a device and optionally starts Neuron at login on macOS 13+.
  Existing device switching preferences still apply on start, pause, resume and quit.
- The same process routes input from multiple devices, runs keyboard shortcuts and executes JavaScript
  modules with QuickJS, including timers and the HUD. Choose **Raccourcis** in the sidebar to manage
  [global shortcuts](app/desktop#global-shortcuts). Open **Scripts** to create, check and save
  [JavaScript modules](app/desktop#javascript-modules) shared across profiles.
- **[Réglages](app/desktop#editor-preferences)** (⌘,) remembers the editor theme on this Mac and
  offers optional on-screen notices for profile and layer changes.
- The Tartarus V2 Pro stick feeds Neuron layers through XInput and Razer HID reports. The Rust mapper
  handles the dead zone, hysteresis and diagonals. A small Objective-C adapter handles read-only macOS
  callbacks. **Disposition** shows the available keymaps, their lights and the detected stick mode.
  [Comparer les profils](app/desktop#tartarus-v2-pro-stick) reads each onboard slot without
  activating it. In pure analog mode Neuron follows the detected left or right XInput stick
  for both movement and click. On firmware 1.02, **Disposition** lets you select a keymap
  on the active profile and change the analog stick assignment or orientation. On hybrid
  slot 1 you can also switch between analog, four-way and eight-way input. Neuron reads
  the D-pad in both digital modes. Eight-way diagonals can trigger their own actions or
  combine adjacent directions. **Régler dans Neuron** lets you choose Neuron actions,
  an OpenJoystickDriver gamepad or both, separately for analog and D-pad input.

## Devices

| Device                      | Status                                                                                                                   |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Razer Naga V3 Pro           | Onboard profiles, mapping editor and 2, 6 or 12-button side plates                                                               |
| Razer Basilisk V3 Pro       | Status, onboard profiles and buttons, model and drawing (receiver or cable); status, profiles and buttons over Bluetooth |
| Razer Tartarus V2 Pro       | Onboard profiles, key layout, stick directions, XInput click and [global lighting](app/desktop#tartarus-v2-pro-lighting-and-controls)                                                              |
| Razer Tartarus Pro          | Model and drawing (keeps no key settings of its own)                                                                     |
| Dygma Defy (wired/wireless) | Firmware, battery of each half, active layer, drawn from keymap                                                          |
| Built-in Mac keyboard       | [Search and map keys in Neuron profiles](app/desktop#built-in-mac-keyboard) on supported internal transports              |
| NuPhy Air75 V2              | [Read and edit onboard VIA layers over USB](app/desktop#nuphy-air75-v2-onboard-layers)                                     |
| External HID keyboards      | [USB and Bluetooth key bindings](app/desktop#external-keyboards) shared by vendor and product ID                            |

## Repository layout

| Path                    | Contents                                                                          |
| ----------------------- | --------------------------------------------------------------------------------- |
| `crates/neuron-core`    | Platform-independent engine: keys, layers, profiles, stick mapping. No I/O.       |
| `crates/neuron-devices` | Device protocols as pure encode/decode logic, tested against captured bytes.      |
| `crates/neuron-io`      | Transports: hidapi (Razer), serial (Defy), the device thread, input routing.      |
| `crates/neuron-runtime` | Shared application state, routing, device inventory and hardware commands. |
| `crates/neuron-script`  | Scripts: the QuickJS engine, user modules and the `neuron` API.                   |
| [`app/desktop`](app/desktop) | GPUI application, device editor, macOS menu and HUD. |
| `prototype/swift`       | Swift prototype that validated the stick and key output on macOS. Reference only. |
| `tools/probes`          | Standalone scripts used to reverse-engineer the devices.                          |
| `tools/backups`         | Onboard configuration backups taken before writing to a device.                   |

## Building

Build from the repository root on macOS with Xcode Command Line Tools and [stable Rust](https://rustup.rs).

```sh
./app/bundle-macos.sh
open target/release/Neuron.app
```

Quit previous versions of Neuron and Neuron Studio first. The app uses the existing Neuron configuration
and bundle ID. Grant **Neuron** Accessibility and Input Monitoring in macOS if requested. See the
[desktop guide](app/desktop) for signing, live controls and the offline demo.
If you used the Tauri app, see the [migration checklist](docs/desktop-migration.md).

```sh
cargo run --locked -p neuron -- --demo
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
cargo test --workspace --locked --all-features
```

## Offline routing latency

Run this from the repository root on an idle machine. For each revision, discard the first run
after compilation and compare the ranges from at least three more runs on the same hardware
and Rust version.

```sh
cargo test --locked --release -p neuron-io --lib offline_latency -- --ignored --nocapture
```

Each row reports the median, 95th percentile, 99th percentile and maximum in microseconds for
10,000 sequences after 500 warm-ups. Clock overhead and scheduling are included. Differences
of a few clock ticks can be noise, especially for sub-microsecond sequences.

The synthetic profile has two layers and six bindings, with no modifiers or shortcuts. A tap
includes press and release. A wheel notch is one event. The four-event sequence holds a layer
with a simulated Basilisk trigger, taps W on a Defy and releases the trigger. The script case
includes the round trip to the initialized QuickJS worker for `neuron.type('ok')` with an
empty temporary module directory. Missing the worker's 100 ms reply deadline fails the run.

The regular suite checks each sequence once. All outputs stay in memory. To check end-to-end
latency, repeat the actions on physical devices with the target app on macOS and measure from
actuation to visible response. That also covers hardware polling, input capture and event posting.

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
