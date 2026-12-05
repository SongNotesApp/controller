# Changelog

All notable changes to this project are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [1.3.0] - 2026-12-05

### Changed

- No changes in this app. Released in step with the other SongNotes apps (the drum machine adds opening and saving `.songnotes` project files on the phone and the desktop).

## [1.2.0] - 2026-12-05

### Changed

- macOS builds are signed with a Developer ID and notarized by Apple, so they open without the Gatekeeper workaround. `scripts/dist-macos.sh` signs through `scripts/macos-sign.sh` when `MACOS_SIGN_IDENTITY` is set and notarizes when `NOTARY_PROFILE` is set (see docs/packaging.md).

### Fixed

- The gain field has a real caret: Left and Right move it (Ctrl or Cmd by word), Home, End, Delete and Backspace edit at it, a click places it, Shift selects, Ctrl or Cmd+A selects all, and copy, cut and paste work.

## [1.1.0] - 2026-12-04

### Added

- The version shows small after the window title (with the short commit hash, and marks for uncommitted changes and dev builds), with an About tooltip; `--version` prints the same.

## [1.0.1] - 2026-12-04

### Added

- Windows (x86_64) and macOS (Apple Silicon) desktop builds, with the window drawn without a system title bar and its own window controls (upper right on Windows and Linux, upper left on macOS).

## [1.0.0] - 2026-12-04

### Added

- Patch bay: connect stage app sources to inputs, with link states, undo and redo.
- Mixer strips with meters, a typed gain, faders, mute and solo, and a limiter on the master.
- Record the master and every stem, and export to WAV, FLAC, MP3 or Opus.
- Follows the session transport and lines stage apps up.
- Collab rights gate patch bay edits.
- The SongNotes theme and launcher icon.
- Linux packages (deb, rpm, Arch, tar.gz, zip).
