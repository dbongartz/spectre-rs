# spectre-rs

A Rust implementation of the Spectre password generator, inspired by the original Master Password algorithm.

<img width="480" alt="The spectre-rs GUI showing the password of the official test user for spectre.app" src="docs/screenshot.png" />

This repository is organized as a Cargo workspace with:

- `spectre-rs-core`: core password-generation logic
- `spectre-rs-cli`: interactive command-line interface
- `spectre-rs-gui`: GUI application

## Quick start

```bash
cargo run --release -p spectre-rs-gui
cargo run -p spectre-rs-cli -- --help
```

Example (prompts for the secret without echoing it):

```bash
cargo run -p spectre-rs-cli -- --user-name alice --pw-type long github.com
```

Only the result goes to standard output, so it can be piped: `spectre-rs -u alice github.com | wl-copy`.
For scripts, pipe the secret in with `--secret-stdin` instead of passing it as an argument, where
it would be visible in process listings and shell history.

`--purpose ident` gives a login name and `--purpose rec` the answer to a security question. The GUI
offers both in the menu of password types.

The GUI runs on Linux (Wayland or X11, with Vulkan), Windows and macOS. Building needs Rust 1.95 or
later.

## Compatibility

The project implements version 3 of the Spectre algorithm, and gives the same passwords, login names
and security answers as other Spectre clients. The official test vectors are part of the tests.

Not supported: older versions of the algorithm, time-based counters (counter 0), keywords for
security questions, and passwords you chose yourself.

## Remembered sites

The bookmark in the GUI's site field remembers a site's name, password type and counter, so you
don't have to. Nothing is saved until you use it. The list is a file only your user can read, but it
isn't encrypted, and it does show where you have accounts.

To take over the sites of another Spectre app, export them as `.mpjson` and run
`spectre-rs-gui --import-sites <file>`.

## Security

- The secret and passwords never leave the machine and are never saved. The GUI saves the user name,
  its own preferences and the sites you ask it to remember.
- The GUI copies passwords marked as secret, so clipboard managers that honour the hint
  (KDE's Klipper among others) leave them out of their history. It clears the clipboard after
  30 seconds and on exit, unless something else has been copied since.
- The GUI forgets the secret after 5 minutes without use, or when you press the lock.
- Treat the identicon as sensitive, and keep it out of screenshots. It doesn't contain the secret, but
  someone who also knows your user name can use it to test guesses quickly.
- Keeping secrets out of memory is best-effort. Buffers this project controls are wiped after use, but
  libraries it depends on, the UI toolkit above all, keep short-lived copies that it can't wipe.

To check that a downloaded release was built from this repository:

```bash
gh attestation verify <file> --repo dbongartz/spectre-rs
```

Please report vulnerabilities as described in [SECURITY.md](SECURITY.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

The fonts bundled with the GUI are licensed under the SIL Open Font License 1.1; see
[spectre-rs-gui/assets/fonts](spectre-rs-gui/assets/fonts/README.md).

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
