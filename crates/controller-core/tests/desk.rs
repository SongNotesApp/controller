//! The desk driven as the window drives it: picking ports connects them, undo, the strip controls, record and export.
use controller_core::desk::{Action, Desk, FADER_MAX_DB};
use controller_core::{Controller, ExportFormat};
use std::sync::Arc;
use weirdnet_audio_engine::SinkConfig;
use weirdnet_audio_engine::router::{RouterAudio, router};
use weirdnet_audio_route::{Direction, PortFormat, PortId, PortInfo};
use weirdnet_net::{DiscoveryMode, Handler, Keypair, Node, NodeConfig, PeerId, WEIRDNET};
use weirdnet_streaming::clock::monotonic;
use weirdnet_streaming::net::AllowAll;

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

    // levels: a recorded strip playing a steady 0.5 shows on its strip and the master
    let steady = weirdnet_media::waveform::Waveform::new(48_000, 2, vec![0.5; 48_000 * 2]).unwrap();
    desk.ctl.mixer.add_recorded("bed", &steady, 0).unwrap();
    desk.act(Action::Solo("dm".into()));
    desk.ctl.mixer.play_from(0);
    render(&mut audio, &mut desk, 20);
    let v = desk.view();
    let bed = v.strips.iter().find(|s| s.id == "bed").unwrap().level;
    assert!((bed - 0.5).abs() < 0.01, "bed level {bed}");
    assert!(v.master_level > 0.1, "master level {}", v.master_level);
    // stopped, the meters fall at 20 dB a second: after about 100 ms, 0.5 is near 0.4
    desk.ctl.mixer.stop();
    render(&mut audio, &mut desk, 3);
    std::thread::sleep(std::time::Duration::from_millis(100));
    desk.tick();
    let bed = desk.view().strips.iter().find(|s| s.id == "bed").unwrap().level;
    assert!(bed < 0.45 && bed > 0.2, "a falling meter: {bed}");

    // a 2 ms click between two reads still shows: the meters read everything the taps delivered
    desk.ctl.mixer.remove("bed").unwrap();
    let mut click = vec![0.0f32; 48_000 * 2];
    click[20_000 * 2..(20_000 + 96) * 2].fill(0.8);
    desk.ctl.mixer.add_recorded("tick", &weirdnet_media::waveform::Waveform::new(48_000, 2, click).unwrap(), 0).unwrap();
    desk.tick();
    desk.ctl.mixer.play_from(0);
    let mut buf = vec![0.0f32; 256 * 2];
    for _ in 0..120 {
        audio.render(&mut buf); // no tick in between: the click lands between two reads
    }
    desk.tick();
    let tick = desk.view().strips.iter().find(|s| s.id == "tick").unwrap().level;
    assert!(tick > 0.75, "the click's peak: {tick}");
    desk.ctl.mixer.stop();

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
        for f in ["mix.wav", "stems/dm.wav", "stems/keys.wav", "stems/tick.wav"] {
            assert!(out.join(dir).join(f).is_file(), "{dir}/{f}: {:?}", desk.view().message);
        }
    }
    for f in [ExportFormat::Flac, ExportFormat::Mp3, ExportFormat::Opus, ExportFormat::Wav] {
        desk.act(Action::NextFormat);
        assert_eq!(desk.view().format, f);
    }
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn a_gain_is_typed_slid_or_held_to_range_and_the_format_is_picked() {
    use controller_core::desk::{FADER_MIN_DB, FADER_STOPS, fader_stop_db, fader_stop_of, gain_text};
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let cfg = NodeConfig { listen: vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()], discovery: DiscoveryMode::Disabled, ..Default::default() };
    let node = Arc::new(Node::start(&WEIRDNET, Keypair::generate_ed25519(), cfg, Arc::new(H)).unwrap());
    let (control, _audio) = router(SinkConfig::new(48_000, 2));
    let mut ctl = Controller::start(node, control, Arc::new(AllowAll), monotonic(), rt.handle().clone(), Some(80.0)).unwrap();
    ctl.add_live("dm").unwrap();
    let mut desk = Desk::new(ctl, std::env::temp_dir().join("controller-typing-unused"), None);
    let gain = |d: &Desk<String, String>| d.view().strips.iter().find(|s| s.id == "dm").unwrap().gain_db;

    desk.act(Action::BeginTyping("dm".into()));
    assert_eq!(desk.view().typing, Some(("dm".to_string(), "0".to_string())));
    for k in ["backspace", "-", "1", "2", ".", "5", "x", "-", "enter"] {
        desk.act(Action::TypingKey(k.into()));
    }
    assert_eq!(gain(&desk), -12.5);
    assert_eq!(desk.view().typing, None);
    assert_eq!(desk.view().message.as_deref(), Some("dm -12.5 dB"));
    desk.act(Action::TypeGain("dm".into(), "20 dB".into()));
    assert_eq!(gain(&desk), FADER_MAX_DB);
    assert_eq!(desk.view().message.as_deref(), Some("dm limited to 6 dB (allowed -60 to 6)"));
    desk.act(Action::TypeGain("dm".into(), "loud".into()));
    assert_eq!(gain(&desk), FADER_MAX_DB, "not a number: unchanged");
    assert!(desk.view().message.unwrap().contains("is not a gain"));
    desk.act(Action::BeginTyping("dm".into()));
    desk.act(Action::TypingKey("escape".into()));
    assert_eq!((desk.view().typing, desk.view().message.as_deref()), (None, Some("Gain unchanged")));
    // a caret: the arrows move it, text goes in at it, Delete and Backspace take what is beside it, a click places it
    desk.act(Action::SetGain("dm".into(), -12.5));
    desk.act(Action::BeginTyping("dm".into()));
    assert_eq!(desk.view().typing.as_ref().map(|t| t.1.as_str()), Some("-12.5"));
    for k in ["left", "left", "left", "5"] {
        desk.act(Action::TypingKey(k.into()));
    }
    assert_eq!(desk.view().typing.as_ref().map(|t| t.1.as_str()), Some("-152.5"), "typed in the middle");
    for k in ["delete", "home", "delete"] {
        desk.act(Action::TypingKey(k.into()));
    }
    assert_eq!(desk.view().typing.as_ref().map(|t| t.1.as_str()), Some("15.5"), "Delete at the start takes the sign");
    desk.act(Action::TypingCaret(1, false));
    desk.act(Action::TypingKey("shift+end".into()));
    assert_eq!((desk.view().caret.at, desk.view().caret.anchor), (4, 1), "Shift+End selects to the end");
    desk.act(Action::TypingPaste("3x".into()));
    assert_eq!(desk.view().typing.as_ref().map(|t| t.1.as_str()), Some("13"), "paste replaces the selection with what fits");
    desk.act(Action::TypingKey("enter".into()));
    assert_eq!(desk.view().message.as_deref(), Some("dm limited to 6 dB (allowed -60 to 6)"));
    // the slider's stops: every 3 dB, the ends and 0 dB among them
    assert_eq!((FADER_STOPS, fader_stop_db(0), fader_stop_db(20), fader_stop_db(FADER_STOPS - 1)), (23, FADER_MIN_DB, 0.0, FADER_MAX_DB));
    assert_eq!((fader_stop_of(-12.5), fader_stop_of(100.0)), (16, 22));
    desk.act(Action::SetGain("dm".into(), fader_stop_db(18)));
    assert_eq!(gain(&desk), -6.0);
    assert_eq!((gain_text(-6.0), gain_text(3.25), gain_text(-0.001)), ("-6".into(), "3.25".into(), "0".into()));
    desk.act(Action::SetFormat(ExportFormat::Opus));
    assert_eq!(desk.view().format, ExportFormat::Opus);
    assert_eq!(desk.view().message.as_deref(), Some("Exports are Opus files"));
}
