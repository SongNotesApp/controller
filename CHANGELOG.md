# Changelog

All notable changes to this project are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

- A limiter on the master at 0 dBFS: loud mixes no longer clip.

- Session transport (S4): `click_source --transport` follows a weirdnet-songnotes transport host, so the controller's check lines up two stage apps that start and change tempo together (within about 1 ms aligned).

- The patch bay window (`desktop/`, binary `controller`): sources, inputs and connections with link states, strips with meters, faders, mute and solo, record and export.
- Meters: `Mixer::meters` reads the peak of everything since the last read, and the desk's meters hold and fall at 20 dB/s, so short hits show.
- The desk: `desk::Desk` is the controller window's state and rules (pick two ports to connect them, link states, strips, record, export), tested without a window.
- Mixer, recording and export (S3): `mixer` has strips with fader, mute, solo and levels into a master, and records the master and every stem frame-aligned. `export` writes WAV, FLAC, MP3 or Opus. `session::Controller` applies the patch bay to the local router and to remote links, aligned to an optional `align_ms`. The examples `click_source` and `mix` check two live sources lined up within about 2 ms.
- Collab gates (C5): `collab` gates each patch bay edit by the project's rights through weirdnet-songnotes `Stage`. Adding a port needs `route.publish`, connecting needs `route.connect` (consent shows as `Locked` with the owner), and disconnecting or changing a connection needs `route.manage`. A locked edit changes nothing and carries the reasons and an Open in Collab link.
