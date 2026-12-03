# SongNotes controller

The SongNotes controller: the routing patch bay, mixing and arranging across stage apps. Part of [SongNotes](https://github.com/SongNotesApp), by [Weird Brains](https://weirdbrains.com).

## Layout

- `crates/controller-core`: all behaviour; no UI and no platform code.

Status: the core has the patch bay (a routing graph from [weirdnet-audio-route](https://crates.io/crates/weirdnet-audio-route) with undo and redo). The mixer, recording and export are in the core, and the window (`desktop/`, binary `controller`) draws them: the patch bay, and strips with meters, a gain you can type (click it, type decibels, Enter), − and +, a fader slider (click or drag, every 3 dB), mute and solo, plus Record, Export and the export format list. Arranging and the executors come later.
