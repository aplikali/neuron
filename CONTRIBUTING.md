# Contributing to Neuron

## Language

Everything in the repository is written in English: code, comments, commit messages, pull requests, issues
and documentation.

## Workflow

1. Branch off `main`, one branch per change: `<type>/<short-topic>`, e.g. `feat/input-engine`,
   `fix/hidapi-run-loop`. The types are the commit types below.
2. Open a pull request against `main`. CI must pass before merging.
3. Merge with **squash**. The pull request title becomes the commit on `main`, so it follows the commit
   format below; the description explains the change and how it was tested.

`main` always builds and passes its checks. Nothing is pushed to it directly.

## Commit messages

[Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):

```
<type>(<scope>): <summary>

<body: what changed and why, wrapped at 72 columns>
```

- **Types:** `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`, `ci`, `chore`.
- **Scopes:** `core`, `devices`, `io`, `app`, `prototype`, `tools`. Leave the scope out when a change spans
  several of them.
- **Summary:** imperative mood, lowercase, no trailing period, 72 characters at most
  (`feat(devices): decode Naga V3 Pro tilt mappings`).
- **Breaking changes:** `!` after the scope (`feat(core)!: …`) and a `BREAKING CHANGE:` footer.

Commits on a branch can be less formal; the squashed commit is the one that counts.

## Code style

- **Rust:** `rustfmt` with the repository's `rustfmt.toml`, and `clippy` with no warnings. Use
  `#[rustfmt::skip]` only for hand-aligned tables.
- Comments explain why, not what. Document protocol facts where they are used, with the evidence (capture,
  probe, firmware behavior) when it is not obvious.
- Unit tests live next to the code. Protocol code is tested against real captured bytes.

## Architecture rules

- `neuron-core` is platform-independent and does no I/O.
- `neuron-devices` is pure encode/decode: no I/O, no OS APIs.
- `neuron-io` owns transports and input routing (event tap, event posting). On macOS every hidapi call goes
  through the single long-lived device thread (`DeviceService`): hidapi binds to the run loop of the thread that
  first uses it.
- `neuron-script` runs user scripts; it reaches the rest of Neuron only through its `Host` trait.
- `neuron-runtime` owns the shared routing engine, catalogue and device lifecycle.
- `app/desktop` owns GPUI windows, the menu bar, script host and HUD.
- Keys are stored as USB HID usages (keyboard page 0x07, consumer page 0x0C for media keys), never as platform
  key codes or characters.
- Undocumented OS behavior (such as the CGEvent field that identifies the source device) is isolated behind a
  single function with a documented fallback.

## Device safety

These rules protect real hardware. They apply to code, tests, probes and manual experiments alike.

- **Never send a Dygma Focus `upgrade.*` command.** It starts a firmware flash. `neuron-devices` refuses it;
  do not work around that.
- **The primary button (the left click, `0x01`) is remapped only when the user saves that change** in the
  device page, which warns first: a wrong mapping leaves the mouse unable to click, even without Neuron. Probes
  and tests never touch it.
- **Back up before writing** to a device's onboard memory, and **read back** after every write to verify it. Probes
  and manual experiments back up into `tools/backups`. On Razer mice and the Tartarus V2 Pro, the app backs up
  the profile in the configuration folder's `backups/` and writes only the buttons the user saves on the
  device page. Never overwrite a button that changed on the device since the page read it. Creating or
  deleting a profile also requires an explicit request.
- Saving mouse DPI stages requires a separate confirmation for the named profile. Back up the stored table,
  recheck it before writing and verify the result. Never use live sensitivity as the editor baseline.
- Tartarus keymap selection and stick edits can also come from a saved binding or an explicit local API request.
  Include the device serial, profile and keymap in every API address that edits a stick setting. Recheck
  the selection, use the same backup and verification as the device page and restrict stick edits to the
  bound profile and keymap.
- On the Dygma Defy, the app writes layers only when the user saves them in the keymap editor, after a
  backup of the whole keymap in the configuration folder's `backups/`. Never overwrite a key that changed
  on the keyboard since the editor read it.
- Writes to device memory and device mode changes (such as the Razer driver mode) only happen on purpose,
  never as a side effect of a scan or a test. Automated tests never touch hardware.
- When a device sleeps (Razer status `0x04`), wake it and retry; do not loop on writes.

## Checks

Before opening a pull request, from the repository root:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked --all-features
```

Changes that affect device behavior also need a test on the real device; say which ones in the pull request.

## Versioning

[Semantic Versioning](https://semver.org). The project stays in `0.x` until the configuration format is stable.

## License

By contributing, you agree that your contributions are dual licensed under the MIT and Apache-2.0 licenses,
as described in the [README](README.md#license).
