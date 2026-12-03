//! The controller's behaviour, with no UI: the patch bay (a routing graph with undo and redo, gated by the collab project), the
//! mixer (strips into a master on a weirdnet-audio-engine router, recording and export), and the session that applies the graph
//! to this node's router and to remote links.
#![forbid(unsafe_code)]

pub mod collab;
pub mod desk;
pub mod export;
pub mod mixer;
pub mod patchbay;
pub mod session;

pub use export::ExportFormat;
pub use mixer::{Mixer, StripInfo, StripKind, Take};
pub use patchbay::Patchbay;
pub use session::{Controller, PeerTable};
