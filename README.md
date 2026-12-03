# SongNotes controller

The SongNotes controller: the routing patch bay, mixing and arranging across stage apps. Part of [SongNotes](https://github.com/SongNotesApp), by [Weird Brains](https://weirdbrains.com).

## Layout

- `crates/controller-core`: all behaviour; no UI and no platform code.

Status: the core has the patch bay (a routing graph from [weirdnet-audio-route](https://crates.io/crates/weirdnet-audio-route) with undo and redo). The window, mixing, arranging and the executors come later (plan phase S3).
