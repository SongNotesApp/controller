# Handoff

Running notes, newest first.

## 2026-12-04: the version shows in the window

- Ask: "There should also be a version that shows on the app, to help us know what version is installed." The title bar has `v1.0.1 · 1a2b3c4` small after "SongNotes controller", with an About tooltip (`About: SongNotes controller 1.0.1 · build 1a2b3c4`); `--version` prints `controller 1.0.1 (1a2b3c4)`.
- `desktop/build.rs` stamps it (`desktop/src/version.rs`, the same file as the drum machine's): the short hash only when the crate is tracked by the git checkout around it, `-dirty` for uncommitted tracked changes, `dev` for a debug build; a source tarball shows the plain version, `SONGNOTES_GIT_HASH` overrides. See docs/packaging.md.
- Checked: 6 tests (now run by the desktop CI job, `cargo test`), `scripts/virtual/run-version.sh` on a virtual display (`--version`, the label, the tooltip).

## 2026-12-04: Windows and macOS builds

- What changed: the desktop window now builds and draws without a system title bar on Windows (x86_64) and macOS (Apple Silicon), with its own window controls (upper right on Windows, upper left on macOS; the system traffic lights are moved off the window). PipeWire stays Linux only. New `scripts/dist-windows.ps1`, `scripts/dist-macos.sh` and the Release workflow (`windows-2022` and `macos-15` runners) make the zip, exe, dmg and tar.gz; `release.toml` lists them. Release is 1.0.1 because 1.0.0 was tagged before this work.
- Checked: macOS aarch64 `cargo check` on a real Mac build host, Windows `cargo check` for the gnu target on Linux, fmt, clippy `-D warnings`. Not tested: the window on real Windows or macOS (title bar drag, controls, hidden traffic lights); only the release workflow's `--version` smoke runs there.
- Not done: no Authenticode or Developer ID signing and no notarization (no credentials; docs/packaging.md lists what is needed), no WiX installer, no Windows arm64.

## 2026-12-04: release packaging for 1.0.0

- Linux packaging: `scripts/dist-linux.sh`, `dist-linux-container.sh`, `package-smoke.sh`, `sign-dist.sh` and `post-release.sh`, nfpm configs and the desktop entry in `packaging/`, the Arch recipe in `packaging/arch`.
- `release.toml` has the platform matrix, GitHub files and TAUR package; the homepage is https://songnotes.weirdbrains.com everywhere; README and `docs/packaging.md` rewritten for users; host names, scratch paths and personal names removed from docs.
- Checked: fmt, clippy `-D warnings`, workspace tests, `run validate`.

## 2026-12-04: weirdnet-streaming

- `controller-core` and the window depend on weirdnet-streaming 0.1.0 instead of weirdnet-audio-stream 0.3. `PeerTable` is now the crate's `remote::PeerTable` (the same API; the monitor had a copy too), re-exported from `controller_core`. Also in this push: the earlier uncommitted chromeless work (Motif hints, frameless openbox config) is committed as 5b16e44 after fixing a missing trait import that stopped it compiling.
- Checked: fmt, clippy `-D warnings` (workspace and desktop), workspace tests, desktop build; virtual display `run-desk.sh` (drum machine `route_link`, `click_source`, the window): all 16 checks pass.

## 2026-12-04: per-app launcher icon

- `branding/icon.svg` is this app'''s icon (ink rounded square, logo F'''s smooth ring, three vertical faders in yellow and jade). `logo-white.svg` / `logo-black.svg` are the shared note-in-the-ring mark, drawn with the same ring. The title bar embeds `icon.svg`. No Android app or Linux packages here yet; `icon-foreground.svg` and `scripts/branding/apply-icon.sh` are ready for when there are.

## 2026-12-03: the SongNotes theme

- `vendor/songnotes-theme` is a copy of the drum machine's `crates/songnotes-theme` (do not edit it here: change it there and run its `scripts/theme/sync.sh ../controller`). It is a root workspace member, so its contrast tests run in CI; `desktop/` depends on it by path.
- `desktop/src/app.rs`: the named colours now point at tokens (`theme::INK`, `ACCENT_ON`, `REC`, `JADE`, `WARN`, …), on buttons take `theme::text_on` (ink on magenta and yellow), the open field has the jade focus border. The title bar draws `branding/icon.svg` (GPUI `img`, 18 px) before the title.
- Checked: fmt, clippy and tests at the root and in `desktop/`; the virtual-display run passes every check, screenshots in `~/logs/theme/controller`.

## 2026-12-03: a ready-to-push CI job for desktop/

- `docs/ci-patch/` holds a patch (and the whole `ci.yml` after it) that adds a `desktop` job: GPUI packages, then `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo build --locked` in `desktop/`. It is not pushed as a workflow because this token has no `workflow` scope; `docs/ci-patch/README.md` says how to apply and push it.
- The same three commands pass locally in `desktop/`, and the patch applies with `git am` on this commit.

## 2026-12-03: (B) every shown value editable

- What changed:
  - The strip gain is a typed field. The desk holds the text (`Action::BeginTyping` / `TypingKey` / `CancelTyping`, and `TypeGain` for a whole text). The window sends keys while it is open, and a click elsewhere cancels.
  - A fader slider (`fader_stop_db`, every 3 dB) sits beside − and +, which stay.
  - The export format is a dropdown (`Action::SetFormat`; `NextFormat` stays for other callers).
  - Read-only by design: meters, link state and delay, the record time and connection counts. They are measurements, not settings.
- Checked:
  - `tests/desk.rs::a_gain_is_typed_slid_or_held_to_range_and_the_format_is_picked`.
  - `scripts/virtual/run-desk.sh` gained checks: typing -12, 20 (held to 6) and 0; the fader slider lowering the mix; the format list picking FLAC, then WAV. All 17 checks pass in the private virtual display, with the mute coordinates moved for the new rows.
  - The window's environment is now read right after launch (a read taken later came back empty).
- Still not in CI: `desktop/`. A ready workflow patch is in the session report.

## 2026-12-03: a limiter on the master

- What changed: the master bus has the router's peak limiter with a 0 dBFS ceiling (`MASTER_CEILING_DB`), so a loud sum is held at full scale instead of clipping in the device, the take and the export. It reacts at once and recovers in about 50 ms (weirdnet-audio-engine's limiter). A signal that stays under full scale is untouched.
- Checks: `tests/mixer.rs::the_master_never_goes_above_full_scale` (two full-scale tones in phase: stems at full scale, master at most 1.0 and above 0.9); fmt, clippy, tests; `desktop/` clippy.

## 2026-12-03: two stage apps on the session transport (S4)

- What changed: weirdnet-songnotes 0.10 (root and `desktop/` locks). `click_source --transport TRANSPORTLINK` follows a weirdnet-songnotes transport host. It syncs every 250 ms on the same clock its stream is stamped with, and the render callback reads the plan with `try_lock` (copied only when its revision changes), clicking on each beat of the plan, through tempo changes. `--follow DMLINK` (S3) is unchanged.
- Proof (one machine, four processes; 20 s takes spanning a tempo change from 100 to 120 bpm at a bar):

  ```sh
  T=$CARGO_TARGET_DIR/release/examples
  $T/metronome host --link /tmp/tl --bpm 100 --start-in 3 --tempo-at 13:120 --seconds 40      # weirdnet-songnotes
  $T/route_link send --link /tmp/dm-link --allow /tmp/dm-allow --transport /tmp/tl --seconds 40  # drummachine
  $T/click_source --transport /tmp/tl --register /tmp/dm-allow --link /tmp/click-link --hold 25 --seconds 40
  $T/mix --live dm=/tmp/dm-link:dm/out --live click=/tmp/click-link:click/out --register /tmp/dm-allow --align 80 --seconds 20 --out /tmp/s4-take --check click:dm
  ```

  - Aligned at 80 ms (two runs): dm minus click median −0.81 ms (10th to 90th percentile −0.94 to −0.50) and −0.71 ms (−1.02 to −0.46). 35 click onsets, 53 dm onsets.
  - `--align 0`: −26.79 ms (the 25 ms hold plus the path), `mix` exits 4.
  - Both apps took 120 bpm at the bar the host chose (session time 16.001 s).
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace`; `desktop/`: fmt, clippy, release build. CI (root only; see `desktop/README.md`).
- Not tested: two physical machines; the collab app as the transport host (CA).

## 2026-12-03: the patch bay window (S3)

- What changed: `desktop/` holds the GPUI window (binary `controller`), a thin shell over `controller_core::desk`:
  - Layout: a chromeless window. The toolbar has Record/Stop (with the time), Export, the format and Undo, plus the message. Then the patch bay (sources, inputs, connections with each link's state, delay, network part and alignment, with × to disconnect) and the strips (meter, fader nudges, 0 dB, M, S) with the master meter.
  - Arguments: `--live NAME=LINKFILE:PORT`, `--register`, `--align`, `--out`.
  - Environment: `CONTROLLER_AUDIO` (pipewire, none or the default device), `CONTROLLER_FFMPEG`, `CONTROLLER_LOG`, `CONTROLLER_EXIT_AFTER_MS`.
- Own workspace: GPUI needs system packages the CI runner lacks. This box's token can't push workflow files, so CI can't install them yet. The root workspace (and CI) stays GPUI-free. `desktop/README.md` lists the CI steps to add.
- Checks: the root's fmt, clippy and test, and the same in `desktop/`. `scripts/virtual/run-desk.sh OUT` runs in a virtual X server (`env -i`, a private runtime dir and PipeWire null sink, openbox). It starts `route_link send` and `click_source --hold 25`, opens the window with both as live strips, and drives it with xdotool. All pass:
  - The mix sounds on the null sink (peak 32767: the click plus the kick go over full scale, and the mixer doesn't limit).
  - Muting dm lowers it (about 29100 to 29400).
  - Record, Stop and Export write take-1 (mix plus two stems).
  - × disconnects and Undo restores it.
  - The window's environment shows only the virtual DISPLAY and the private runtime dirs.
- Not tested: Wayland (only X11 in the virtual run), a real device, two machines.
- Next: S4.

## 2026-12-03: meters that miss no peak

- What changed:
  - `Mixer::meters()` gives each strip's peak (before its fader) and the master's over everything the taps delivered since the last call. The router's level is only the last block's peak, so a 2 ms click between two window frames never showed.
  - The desk holds each peak and lets it fall at 20 dB a second (`METER_FALL_DB_PER_S`).
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace`. tests/desk.rs:
  - A steady 0.5 shows as 0.5 and then falls to about 0.4 after 100 ms.
  - A 2 ms click rendered between two reads still shows.

## 2026-12-03: the desk (the window's state, without a window)

- What changed: `controller_core::desk`. `Desk` wraps the `Controller` and produces a `DeskView`, which has:
  - sources and inputs, sorted with the master last
  - connections, each with its link's state, delay, network part and alignment
  - strips, the master level, the recording time, the export format and a message
  It takes `Action`s:
  - Pick: an output then an input, in either order, connects them. Picking the same port again lets go.
  - Disconnect, Nudge, SetGain (clamped to −60 to +6 dB), Mute, Solo
  - Record: toggles; stopping keeps the take.
  - Export: writes to `out/take-N`.
  - NextFormat, Undo
- Why: the GPUI window (next) only draws this and forwards clicks, so the rules are tested here.
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace`. tests/desk.rs drives it as the window would: picks, a refused duplicate, undo, faders, mute, solo, record and two exports.

## 2026-12-03: S3 proof: two live sources aligned, mixed, recorded and exported

- What changed:
  - `Controller::start` takes `align_ms: Option<f64>` (`None` is no alignment).
  - Example `click_source` is a test source on its own clock and path. It measures the drum machine's clock, finds a kick in `dm/out` and places it with the stream's `epoch_ns`, then clicks on those beats by its own clock. `--hold MS` lengthens its path.
  - Example `mix` is the controller run headless. It connects `--live NAME=LINKFILE:PORT` sources, waits for the links to be live, records, exports the mix and stems, and with `--check A:B` measures the onset gaps between two stems. It exits 4 if the median is over 3 ms.
- Proof, on one machine (3 processes): the drum machine (`route_link send`, now on weirdnet-audio-stream 0.3), `click_source` and `mix`, 16 s takes:
  - Hold 25 ms, aligned to 80 ms: the dm stem minus the click stem has a median of −1.50 ms (10th to 90th percentile −1.77 to −0.75). Not aligned: −26.46 ms.
  - Hold 50 ms, aligned to 100 ms: median +0.21 ms (−0.33 to +4.40). Not aligned: −50.58 ms.
  - The links reported delays within about 3 ms of the target, and trims settled within ±110 ppm.
- Found on the way: the drum machine plays before its stream starts, so a stream's first sample isn't a beat. A first try that assumed it was showed a steady 6.5 ms "error", which was really the beat phase.
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace`.
- Not tested: two machines; a collab-role `StreamAuth` (the demos use an allow file or allow all).
- Next: the GPUI patch bay window.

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
