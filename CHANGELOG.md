# Changelog

All notable changes to this project are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

- Streaming comes from the published [weirdnet-streaming](https://crates.io/crates/weirdnet-streaming) 0.1 (the successor of weirdnet-audio-stream); `PeerTable` is its shared table, re-exported from `controller-core`.

- This app'''s launcher icon: `branding/icon.svg` is a near-black ink rounded square, logo F'''s smooth jade-to-cobalt loop ring with a magenta stripe, and three vertical faders in yellow and jade in the centre. The title bar draws it. `icon-foreground.svg` is the adaptive-icon foreground for when an Android app exists; `scripts/branding/apply-icon.sh` will render it. The shared brand mark stays in `logo-white.svg` and `logo-black.svg`.

- The SongNotes theme. The window takes its colours from the shared tokens (`vendor/songnotes-theme`, an identical copy of the drum machine's `songnotes-theme` crate with its contrast tests, written by the drum machine's `scripts/theme/sync.sh`): near-black ink, cobalt for what is on, hot magenta for recording, electric yellow for picked ports and warnings, jade meters and live links, ink text on the bright fills. Nothing moved and nothing behaves differently. The title bar draws the logo slot, `branding/icon.svg` (a working loop-ring-and-note logo until m3talsmith picks one).

- Every shown value is editable (B). A strip's gain takes typing (click, type decibels, Enter). A value out of range is held to -60 to 6 dB with a message, and Escape or a click elsewhere cancels. − and + stay, and a fader slider (23 stops, every 3 dB, click or drag) is new. The export format is a dropdown list. Core: `Action::{SetFormat, BeginTyping, TypingKey, CancelTyping, TypeGain}`, `DeskView::typing`, `FADER_STOPS`, `fader_stop_db`, `fader_stop_of`, `gain_text`. The virtual-display harness checks them, and reads the window's environment at start (a later read can come back empty).

- A limiter on the master at 0 dBFS: loud mixes no longer clip.

- Session transport (S4): `click_source --transport` follows a weirdnet-songnotes transport host, so the controller's check lines up two stage apps that start and change tempo together (within about 1 ms aligned).

- The patch bay window (`desktop/`, binary `controller`): sources, inputs and connections with link states, strips with meters, faders, mute and solo, record and export.
- Meters: `Mixer::meters` reads the peak of everything since the last read, and the desk's meters hold and fall at 20 dB/s, so short hits show.
- The desk: `desk::Desk` is the controller window's state and rules (pick two ports to connect them, link states, strips, record, export), tested without a window.
- Mixer, recording and export (S3): `mixer` has strips with fader, mute, solo and levels into a master, and records the master and every stem frame-aligned. `export` writes WAV, FLAC, MP3 or Opus. `session::Controller` applies the patch bay to the local router and to remote links, aligned to an optional `align_ms`. The examples `click_source` and `mix` check two live sources lined up within about 2 ms.
- Collab gates (C5): `collab` gates each patch bay edit by the project's rights through weirdnet-songnotes `Stage`. Adding a port needs `route.publish`, connecting needs `route.connect` (consent shows as `Locked` with the owner), and disconnecting or changing a connection needs `route.manage`. A locked edit changes nothing and carries the reasons and an Open in Collab link.
