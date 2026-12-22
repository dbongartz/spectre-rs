# Changelog

## 0.4.0 (2026-12-22)

### Results that change

Site passwords stay the same. These don't:

- **Login names and security answers** (`--purpose ident` and `rec`) now match other Spectre clients.
  Before, they were derived from the wrong key. If you used them, note down the old values with 0.3.1
  before you update.
- `--purpose ident` and `rec` now default to the types `name` and `phrase`, like other clients. They
  used to default to `long`.
- **The GUI starts on Long** instead of Medium, like the CLI and other clients. Pick Medium if that's
  what you used; the GUI remembers your choice from then on.
- Counter 0 is refused. Other clients take it to mean a time-based password.

### Security

- The GUI clears the clipboard on time while its window is hidden. It used to wait until the window
  was shown again.
- The identicon and password no longer update for every character of the secret, which could have given
  the secret away to someone recording the screen.
- The GUI no longer saves the cursor position in the secret field, which gave away its length. It also
  removes the one saved by older versions.
- The GUI forgets the secret after 5 minutes without use, or at the press of a button.
- On macOS, passwords are kept out of clipboard histories too.
- More copies of secrets are wiped from memory.
- Releases come with checksums and build attestations.

### Added

- Result types `name` and `phrase`; login names and security answers in the GUI.
- The GUI can remember sites with their type and counter, and import them from other Spectre apps.
- The GUI can hide the password, warns about spaces around names, and says when something failed.
- X11 support.

### Fixed

- The macOS app was built without a graphics backend, so it could not start.
- The CLI wrote prompts to standard output, so they ended up in pipes along with the password.
- The CLI's help and error messages left out the usage line and the argument at fault.
- The CLI crashed if its output could not be written.
- The GUI puts the cursor in the first field that needs filling in.

### For users of the library

- `UserKey` and `SiteKey` replace the plain `SecStr` keys, and `ResultType` and `Purpose` replace
  `PwType` and `Scope`.
