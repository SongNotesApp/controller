# Handoff

Running notes, newest first.

## 2026-12-03: S3 core: mixer, recording, export, session

- What changed: `controller_core` now has these modules:
  - `mixer`: strips as router buses into a master (fader, mute, solo, levels). Live strips are the graph's inputs `ctl/<id>`; recorded strips play a waveform from the timeline, delayed by the alignment delay. The master is the graph output `ctl/master>out`.
  - Recording keeps the master and each stem from the same block. Each tap counts what it delivered, and a stem's distance from the master is learned at each pump.
  - `export`: WAV, FLAC, MP3 and Opus, the same formats as the drum machine (ffmpeg through weirdnet-media).
  - `session::Controller`: owns the patch bay and applies it to this router (the engine's local executor) and to remote links (weirdnet-audio-stream 0.3 with every link aligned to `align_ms`).
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace`. tests/mixer.rs renders a router by hand. A strip added later than the master still starts in the take on the same frame. A 500-frame offset is exact. −6 dB, mute and solo all act on the master.
- Next: the S3 proof (the drum machine and a test source mixed, aligned and exported, examples `click_source` and `mix`), then the GPUI patch bay window.

## 2026-12-03: C5 patch bay edits gated by the collab project

- What changed: `controller_core::collab`, with `Patchbay::add_port_in`, `connect_in`, `disconnect_in` and `set_in`. Each checks the needed permission through weirdnet-songnotes 0.8 `Stage`: the host's answers via the collab app, else the stored host-signed certificate, else locked. A refusal is `EditError::Locked(Locked { why, open, owner })` and changes nothing. One new test.
- Why: C5 (stage apps drop their own collaboration controls). The controller has no window yet; its strip comes with S3.
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace` (3 tests), CI green.

## 2026-12-02: repo created; controller-core started

- What changed: the workspace (layout like the drum machine), CI, release configuration (everything opted out, no releases planned), AGENTS.md. `controller-core`: `Patchbay`, a weirdnet-audio-route graph with undo and redo, where a refused edit (a gate's denial, a cycle) changes nothing.
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace` (2 tests), release validate.
- Not tested: no window, no audio.
- Next: S3 in the plan (controller MVP), after S1 (local routing executor) and the monitor.
