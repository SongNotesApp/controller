# Handoff

Running notes, newest first.

## 2026-12-03: C5 patch bay edits gated by the collab project

- What changed: `controller_core::collab`, with `Patchbay::add_port_in`, `connect_in`, `disconnect_in` and `set_in`. Each checks the needed permission through weirdnet-songnotes 0.8 `Stage`: the host's answers via the collab app, else the stored host-signed certificate, else locked. A refusal is `EditError::Locked(Locked { why, open, owner })` and changes nothing. One new test.
- Why: C5 (stage apps drop their own collaboration controls). The controller has no window yet; its strip comes with S3.
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace` (3 tests), CI green.

## 2026-12-02: repo created; controller-core started

- What changed: the workspace (layout like the drum machine), CI, release configuration (everything opted out, no releases planned), AGENTS.md. `controller-core`: `Patchbay`, a weirdnet-audio-route graph with undo and redo, where a refused edit (a gate's denial, a cycle) changes nothing.
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace` (2 tests), release validate.
- Not tested: no window, no audio.
- Next: S3 in the plan (controller MVP), after S1 (local routing executor) and the monitor.
