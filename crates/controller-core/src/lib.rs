//! The controller's behaviour, with no UI. For now: the patch bay, a routing graph from
//! weirdnet-audio-route with undo and redo.
#![forbid(unsafe_code)]

pub mod collab;
pub mod patchbay;

pub use patchbay::Patchbay;
