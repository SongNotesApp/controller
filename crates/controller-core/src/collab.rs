//! The controller as a stage app of a collab-managed project (C5): every patch bay edit is
//! gated by [`Stage`] (the host's answers through the collab app, else the stored host-signed
//! certificate, else locked). Connecting needs `route.connect`, adding a port `route.publish`,
//! and removing or changing a connection `route.manage`. Roles, links and grants are changed only
//! in the collab app; nothing here can.
use crate::Patchbay;
use weirdnet_audio_route::{ConnectionId, PortId, PortInfo, RouteError};
use weirdnet_songnotes::perm::{ROUTE_CONNECT, ROUTE_MANAGE, ROUTE_PUBLISH};
use weirdnet_songnotes::stage::{Gate, Stage};
use weirdnet_songnotes::{DeepLink, UserId};

/// Why an edit was refused: the gate's reasons and where to go in the collab app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locked {
    /// The permission asked.
    pub permission: &'static str,
    /// The reasons, first the deciding one.
    pub why: Vec<String>,
    /// Open in Collab.
    pub open: DeepLink,
    /// Someone has to consent first (their user id).
    pub owner: Option<UserId>,
}

/// A refused edit: locked by the project, or refused by the graph.
#[derive(Debug, thiserror::Error)]
pub enum EditError {
    /// The collab project does not allow it now.
    #[error("locked: {}", .0.why.first().map(String::as_str).unwrap_or("not allowed"))]
    Locked(Locked),
    /// The routing graph refused it.
    #[error(transparent)]
    Route(#[from] RouteError),
}

fn short(u: &UserId) -> String {
    let s = u.as_str();
    format!("…{}", &s[s.len().saturating_sub(6)..])
}

/// `Ok` when `permission` is allowed now.
pub fn check(stage: &Stage, permission: &'static str, now: i64) -> Result<(), Locked> {
    match stage.gate(permission, now, short) {
        Gate::Allowed => Ok(()),
        Gate::Locked { why, open } => Err(Locked { permission, why, open, owner: None }),
        Gate::NeedsConsent { owner, why, open } => Err(Locked { permission, why, open, owner: Some(owner) }),
    }
}

impl Patchbay {
    /// [`Patchbay::add_port`], if `route.publish` is allowed.
    pub fn add_port_in(&mut self, stage: &Stage, now: i64, port: PortInfo) -> Result<(), EditError> {
        check(stage, ROUTE_PUBLISH, now).map_err(EditError::Locked)?;
        Ok(self.add_port(port)?)
    }

    /// [`Patchbay::connect`], if `route.connect` is allowed.
    pub fn connect_in(&mut self, stage: &Stage, now: i64, from: &PortId, to: &PortId) -> Result<ConnectionId, EditError> {
        check(stage, ROUTE_CONNECT, now).map_err(EditError::Locked)?;
        let open = |_: &PortInfo, _: &PortInfo| Ok(());
        Ok(self.connect(from, to, &open)?)
    }

    /// [`Patchbay::disconnect`], if `route.manage` is allowed.
    pub fn disconnect_in(&mut self, stage: &Stage, now: i64, id: &ConnectionId) -> Result<(), EditError> {
        check(stage, ROUTE_MANAGE, now).map_err(EditError::Locked)?;
        Ok(self.disconnect(id)?)
    }

    /// [`Patchbay::set`], if `route.manage` is allowed.
    pub fn set_in(&mut self, stage: &Stage, now: i64, id: &ConnectionId, gain_db: f32, enabled: bool) -> Result<(), EditError> {
        check(stage, ROUTE_MANAGE, now).map_err(EditError::Locked)?;
        Ok(self.set(id, gain_db, enabled)?)
    }
}
