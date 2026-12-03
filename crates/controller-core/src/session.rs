//! The controller as the routing session's owner (S3): the patch bay's graph is applied to this node's router (local
//! connections) and to the remote executor (connections with another node), and the mixer's strips are the graph's inputs here.
use crate::Patchbay;
use crate::mixer::{MASTER_OUT, Mixer};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use weirdnet_audio_engine::router::RouterControl;
use weirdnet_audio_route::{ConnectionId, Executor, NodeId, PortId, PortInfo};
use weirdnet_audio_stream::clock::ClockFn;
use weirdnet_audio_stream::net::StreamAuth;
use weirdnet_audio_stream::remote::{LinkReport, Peers, RemoteExecutor, RemoteOptions};
use weirdnet_net::{Message, Multiaddr, Node, PeerId};

/// Where the session's other nodes are, as the controller learned them.
#[derive(Default)]
pub struct PeerTable(Mutex<BTreeMap<NodeId, (PeerId, Vec<Multiaddr>)>>);

impl PeerTable {
    /// Learns or updates where `node` is.
    pub fn set(&self, node: NodeId, peer: PeerId, addrs: Vec<Multiaddr>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(node, (peer, addrs));
    }

    /// Forgets `node`.
    pub fn remove(&self, node: &NodeId) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(node);
    }
}

impl Peers for PeerTable {
    fn locate(&self, node: &NodeId) -> Option<(PeerId, Vec<Multiaddr>)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(node).cloned()
    }
}

/// The controller.
pub struct Controller<Q: Message, R: Message> {
    /// The graph, with undo.
    pub patchbay: Patchbay,
    /// The mixer.
    pub mixer: Mixer,
    /// Where other nodes are.
    pub peers: Arc<PeerTable>,
    router: Arc<Mutex<RouterControl>>,
    remote: RemoteExecutor<Q, R>,
}

impl<Q: Message, R: Message> Controller<Q, R> {
    /// Starts on `node` with `router` (stereo). With `align_ms`, every received link is aligned to that whole delay and recorded
    /// strips are delayed the same; without, each link keeps its own buffer and recorded strips play at once. `auth` decides who may listen to the controller's outputs. Needs a tokio runtime handle.
    pub fn start(
        node: Arc<Node<Q, R>>,
        router: RouterControl,
        auth: Arc<dyn StreamAuth>,
        clock: ClockFn,
        rt: tokio::runtime::Handle,
        align_ms: Option<f64>,
    ) -> Result<Self, String> {
        let router = Arc::new(Mutex::new(router));
        let mixer = Mixer::new(router.clone(), align_ms.unwrap_or(0.0))?;
        let peers = Arc::new(PeerTable::default());
        let opts = RemoteOptions { align_ms, ..Default::default() };
        let remote = RemoteExecutor::start(node, router.clone(), peers.clone(), auth, clock, rt, opts).map_err(|e| e.to_string())?;
        let mut patchbay = Patchbay::new();
        patchbay.add_port(mixer.master_port()).map_err(|e| e.to_string())?;
        debug_assert!(patchbay.graph().port(&PortId::new(MASTER_OUT)).is_some());
        Ok(Controller { patchbay, mixer, peers, router, remote })
    }

    /// Makes the router and the remote links match the graph.
    pub fn apply(&mut self) -> Result<(), String> {
        let graph = self.patchbay.graph().clone();
        self.router.lock().unwrap_or_else(|e| e.into_inner()).apply(&graph).map_err(|e| e.to_string())?;
        self.remote.apply(&graph).map_err(|e| e.to_string())
    }

    /// A live strip and its input port in the graph.
    pub fn add_live(&mut self, id: &str) -> Result<PortId, String> {
        let port = self.mixer.add_live(id)?;
        let pid = port.id.clone();
        if let Err(e) = self.patchbay.add_port(port) {
            let _ = self.mixer.remove(id);
            return Err(e.to_string());
        }
        Ok(pid)
    }

    /// Another node's port (a stage app's output), reached through `peer` at `addrs`.
    pub fn add_remote_port(&mut self, port: PortInfo, peer: PeerId, addrs: Vec<Multiaddr>) -> Result<(), String> {
        self.peers.set(port.node.clone(), peer, addrs);
        if self.patchbay.graph().port(&port.id).is_none() {
            self.patchbay.add_port(port).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Connects an output to an input and applies the graph.
    pub fn connect(&mut self, from: &PortId, to: &PortId) -> Result<ConnectionId, String> {
        let allow = |_: &PortInfo, _: &PortInfo| Ok(());
        let id = self.patchbay.connect(from, to, &allow).map_err(|e| e.to_string())?;
        self.apply()?;
        Ok(id)
    }

    /// Removes a connection and applies the graph.
    pub fn disconnect(&mut self, id: &ConnectionId) -> Result<(), String> {
        self.patchbay.disconnect(id).map_err(|e| e.to_string())?;
        self.apply()
    }

    /// Undoes the last graph edit and applies the graph.
    pub fn undo(&mut self) -> Result<bool, String> {
        let done = self.patchbay.undo();
        self.apply()?;
        Ok(done)
    }

    /// Every remote link's numbers.
    pub fn links(&self) -> Vec<LinkReport> {
        self.remote.reports()
    }

    /// The router (for a device sink to render).
    pub fn router(&self) -> &Arc<Mutex<RouterControl>> {
        &self.router
    }
}
