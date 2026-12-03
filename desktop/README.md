# SongNotes controller: desktop window

The GPUI shell over `controller-core` (`controller_core::desk` holds the state and the rules; this crate only draws them and
forwards clicks). Linux only for now (Wayland and X11).

```sh
cargo build --manifest-path desktop/Cargo.toml
controller --live dm=/tmp/dm-link:dm/out --live click=/tmp/click-link:click/out --register /tmp/dm-allow --align 80
```

`controller --help` lists the arguments; the top of `src/main.rs` lists the environment variables.

## Why its own workspace

GPUI needs system packages (Wayland, xkbcommon, xcb, fontconfig, Vulkan headers) that the CI runner does not have. The root
workspace and its CI build without them. Until CI installs them, check this crate by hand before committing:

```sh
cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
scripts/virtual/run-desk.sh /tmp/desk-check   # from the repo root: a virtual display only
```

The CI steps that would build it (they need a push with the `workflow` scope) are the drum machine's: free the runner's disk,
`apt-get install libasound2-dev libpipewire-0.3-dev libspa-0.2-dev clang libclang-dev pkg-config libwayland-dev libxkbcommon-dev
libxkbcommon-x11-dev libx11-xcb-dev libxcb1-dev libxcb-xkb-dev libfontconfig-dev libvulkan-dev ffmpeg`, line-table debug info, and
then the same fmt, build, clippy and test commands with `--manifest-path desktop/Cargo.toml`.

`vendor/` holds one patched crate so GPUI and weirdnet-net share a lock file (see `vendor/README.md`).
