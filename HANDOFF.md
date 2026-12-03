# Handoff

Running notes, newest first.

## 2026-12-02: repo created; controller-core started

- What changed: the workspace (layout like the drum machine), CI, release configuration (everything opted out, no releases planned), AGENTS.md. `controller-core`: `Patchbay`, a weirdnet-audio-route graph with undo and redo, where a refused edit (a gate's denial, a cycle) changes nothing.
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace` (2 tests), release validate.
- Not tested: no window, no audio.
- Next: S3 in the plan (controller MVP), after S1 (local routing executor) and the monitor.
