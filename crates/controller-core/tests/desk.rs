//! The desk driven as the window drives it: picking ports connects them, undo, the strip controls, record and export.
use controller_core::desk::{Action, Desk, FADER_MAX_DB};
use controller_core::{Controller, ExportFormat};
use std::sync::Arc;
use weirdnet_audio_engine::SinkConfig;
use weirdnet_audio_engine::router::{RouterAudio, router};
use weirdnet_audio_route::{Direction, PortFormat, PortId, PortInfo};
use weirdnet_audio_stream::clock::monotonic;
use weirdnet_audio_stream::net::AllowAll;
use weirdnet_net::{DiscoveryMode, Handler, Keypair, Node, NodeConfig, PeerId, WEIRDNET};

struct H;
impl Handler<String, String> for H {
    fn request(&self, _: &PeerId, q: String) -> String {
        q
    }
}

fn render(audio: &mut RouterAudio, desk: &mut Desk<String, String>, blocks: usize) {
    let mut buf = vec![0.0f32; 256 * 2];
    for _ in 0..blocks {
        audio.render(&mut buf);
        desk.tick();
    }
}

#[test]
fn the_desk_connects_mixes_records_and_exports() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let cfg = NodeConfig { listen: vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()], discovery: DiscoveryMode::Disabled, ..Default::default() };
    let node = Arc::new(Node::start(&WEIRDNET, Keypair::generate_ed25519(), cfg, Arc::new(H)).unwrap());
    let (control, mut audio) = router(SinkConfig::new(48_000, 2));
    let mut ctl = Controller::start(node, control, Arc::new(AllowAll), monotonic(), rt.handle().clone(), Some(80.0)).unwrap();
    // a stage app's output that is not running: its link waits
    let peer = Keypair::generate_ed25519().public().to_peer_id();
    ctl.add_remote_port(PortInfo::audio("dm", "out", Direction::Out, PortFormat::STEREO), peer, vec!["/ip4/127.0.0.1/tcp/9".parse().unwrap()])
        .unwrap();
    ctl.add_live("dm").unwrap();
    ctl.add_live("keys").unwrap();
    let out = std::env::temp_dir().join(format!("controller-desk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let mut desk = Desk::new(ctl, out.clone(), None);
    let (dm, ctl_dm, ctl_keys) = (PortId::new("dm/out"), PortId::new("ctl/dm"), PortId::new("ctl/keys"));

    let v = desk.view();
    assert_eq!(v.sources.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["dm/out", "master"]);
    assert_eq!(v.inputs.len(), 2);
    assert!(v.connections.is_empty());

    // pick, pick the same again: let go
    desk.act(Action::Pick(dm.clone()));
    assert!(desk.view().sources[0].picked);
    desk.act(Action::Pick(dm.clone()));
    assert!(!desk.view().sources.iter().any(|p| p.picked));
    // an input first, then the other input moves the pick, then a source connects them
    desk.act(Action::Pick(ctl_keys.clone()));
    desk.act(Action::Pick(ctl_dm.clone()));
    assert!(desk.view().inputs.iter().any(|p| p.picked && p.id == ctl_dm));
    desk.act(Action::Pick(dm.clone()));
    let v = desk.view();
    assert_eq!(v.message.as_deref(), Some("Connected dm/out → ctl/dm"));
    assert_eq!(v.connections.len(), 1);
    assert_eq!(v.connections[0].label, "dm/out → ctl/dm");
    let link = v.connections[0].link.clone().expect("a remote link");
    assert!(link.text().starts_with("waiting"), "{}", link.text());
    assert!(!v.sources.iter().chain(&v.inputs).any(|p| p.picked));
    assert_eq!(v.sources[0].connections, 1);
    // the same connection twice is refused and says why
    desk.act(Action::Pick(dm.clone()));
    desk.act(Action::Pick(ctl_dm.clone()));
    assert_eq!(desk.view().connections.len(), 1);
    assert!(desk.view().message.is_some_and(|m| !m.starts_with("Connected")));
    desk.act(Action::Undo);
    assert!(desk.view().connections.is_empty());
    assert!(desk.ctl.links().is_empty());

    // strip controls
    desk.act(Action::Nudge("dm".into(), 3.0));
    desk.act(Action::Nudge("keys".into(), 100.0));
    desk.act(Action::Mute("keys".into()));
    desk.act(Action::Solo("dm".into()));
    let v = desk.view();
    let s = |id: &str| v.strips.iter().find(|s| s.id == id).unwrap().clone();
    assert_eq!(s("dm").gain_db, 3.0);
    assert_eq!(s("keys").gain_db, FADER_MAX_DB);
    assert!(s("keys").muted && s("dm").solo && !s("dm").muted);
    desk.act(Action::Mute("keys".into()));
    assert!(!desk.view().strips.iter().find(|s| s.id == "keys").unwrap().muted);

    // record, export twice into new folders, format cycle
    desk.act(Action::Export);
    assert_eq!(desk.view().message.as_deref(), Some("Nothing recorded yet"));
    render(&mut audio, &mut desk, 4);
    desk.act(Action::Record);
    assert!(desk.view().recording.is_some());
    render(&mut audio, &mut desk, 40);
    desk.act(Action::Record);
    let v = desk.view();
    assert!(v.recording.is_none() && v.has_take);
    assert!(v.message.as_deref().is_some_and(|m| m.starts_with("Recorded")));
    desk.act(Action::Export);
    desk.act(Action::Export);
    for dir in ["take-1", "take-2"] {
        for f in ["mix.wav", "stems/dm.wav", "stems/keys.wav"] {
            assert!(out.join(dir).join(f).is_file(), "{dir}/{f}: {:?}", desk.view().message);
        }
    }
    for f in [ExportFormat::Flac, ExportFormat::Mp3, ExportFormat::Opus, ExportFormat::Wav] {
        desk.act(Action::NextFormat);
        assert_eq!(desk.view().format, f);
    }
    let _ = std::fs::remove_dir_all(&out);
}
