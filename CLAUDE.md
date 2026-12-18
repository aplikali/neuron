# Neuron — notes for Claude

Follow [CONTRIBUTING.md](CONTRIBUTING.md): language, workflow, commit format, architecture and device safety
rules all apply. On top of that:

- Talk to the maintainer in French. Everything written into the repository stays in English.
- Never write to a device's onboard memory or change a device mode without the maintainer's explicit go-ahead
  for that write. Read-only queries are fine. Prefer handing the maintainer the exact command to run.
- Work on a branch and open pull requests with `gh`. Commit or push only when asked.
- Never add `Co-Authored-By` trailers or any other AI attribution to commits, pull requests or files.
- Run the checks listed in CONTRIBUTING.md before saying a change is done.

## Commands

```sh
./app/bundle-macos.sh                            # build and sign target/release/Neuron.app
cargo run --locked -p neuron -- --demo           # run the editor with simulated devices
cargo run -p neuron-io --example scan            # print every connected device as JSON
swift build --package-path prototype/swift       # build the Swift prototype (neuron-stick)
```

## macOS notes

- hidapi is only used from the `DeviceService` thread (see `crates/neuron-io/src/service.rs`); calling it
  from a short-lived worker crashed the app when the worker exited and a later scan reused its run loop.
- The local signing identity needs Apple's WWDR G3 intermediate certificate in the keychain.
