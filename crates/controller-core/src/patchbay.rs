//! The patch bay: edits to a routing graph that can be undone and redone.
use weirdnet_audio_route::{ConnectOptions, ConnectionId, Gate, Graph, PortId, PortInfo, RouteError};

/// A routing graph with an edit history. Every successful edit can be undone; a refused edit
/// changes nothing and leaves the history alone.
#[derive(Clone, Debug, Default)]
pub struct Patchbay {
    graph: Graph,
    undo: Vec<Graph>,
    redo: Vec<Graph>,
}

impl Patchbay {
    /// An empty patch bay.
    pub fn new() -> Self {
        Self::default()
    }

    /// A patch bay over an existing graph (for example one loaded from records).
    pub fn with_graph(graph: Graph) -> Self {
        Patchbay { graph, ..Self::default() }
    }

    /// The graph now.
    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    fn edit<T>(&mut self, f: impl FnOnce(&mut Graph) -> Result<T, RouteError>) -> Result<T, RouteError> {
        let before = self.graph.clone();
        match f(&mut self.graph) {
            Ok(v) => {
                self.undo.push(before);
                self.redo.clear();
                Ok(v)
            }
            Err(e) => {
                self.graph = before;
                Err(e)
            }
        }
    }

    /// A port appeared (an app instance started).
    pub fn add_port(&mut self, port: PortInfo) -> Result<(), RouteError> {
        self.edit(|g| g.add_port(port))
    }

    /// Connect an output to an input, asking `gate` (permissions and consent).
    pub fn connect(&mut self, from: &PortId, to: &PortId, gate: &dyn Gate) -> Result<ConnectionId, RouteError> {
        self.edit(|g| g.connect_gated(from, to, ConnectOptions::default(), gate))
    }

    /// Remove a connection.
    pub fn disconnect(&mut self, id: &ConnectionId) -> Result<(), RouteError> {
        self.edit(|g| g.disconnect(id).map(|_| ()))
    }

    /// Set a connection's gain and switch.
    pub fn set(&mut self, id: &ConnectionId, gain_db: f32, enabled: bool) -> Result<(), RouteError> {
        self.edit(|g| g.set_connection(id, gain_db, enabled))
    }

    /// Undo the last edit. Returns false with nothing to undo.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(g) => {
                self.redo.push(std::mem::replace(&mut self.graph, g));
                true
            }
            None => false,
        }
    }

    /// Redo the last undone edit. Returns false with nothing to redo.
    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(g) => {
                self.undo.push(std::mem::replace(&mut self.graph, g));
                true
            }
            None => false,
        }
    }
}
