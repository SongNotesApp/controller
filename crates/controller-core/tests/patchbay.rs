use controller_core::Patchbay;
use weirdnet_audio_route::*;

fn allow(_: &PortInfo, _: &PortInfo) -> Result<(), String> {
    Ok(())
}

fn bay() -> Patchbay {
    let mut b = Patchbay::new();
    b.add_port(PortInfo::audio("dm1", "master", Direction::Out, PortFormat::STEREO)).unwrap();
    b.add_port(PortInfo::audio("monitor", "in-1", Direction::In, PortFormat::STEREO)).unwrap();
    b.add_port(PortInfo::audio("dm1", "stream-in", Direction::In, PortFormat::STEREO)).unwrap();
    b
}

#[test]
fn edits_undo_and_redo() {
    let mut b = bay();
    let (from, to) = (PortId::new("dm1/master"), PortId::new("monitor/in-1"));
    let c = b.connect(&from, &to, &allow).unwrap();
    b.set(&c, -6.0, true).unwrap();
    assert_eq!(b.graph().connection(&c).unwrap().gain_db, -6.0);
    assert!(b.undo());
    assert_eq!(b.graph().connection(&c).unwrap().gain_db, 0.0);
    assert!(b.undo());
    assert!(b.graph().connection(&c).is_none());
    assert!(b.redo());
    assert!(b.graph().connection(&c).is_some());
    // a new edit clears the redo history
    b.disconnect(&c).unwrap();
    assert!(!b.redo());
    assert!(b.undo());
    assert!(b.graph().connection(&c).is_some());
}

#[test]
fn a_refused_edit_changes_nothing() {
    let mut b = bay();
    let deny = |_: &PortInfo, _: &PortInfo| Err("needs the owner's consent".to_string());
    let before = b.graph().to_records();
    assert_eq!(
        b.connect(&PortId::new("dm1/master"), &PortId::new("monitor/in-1"), &deny),
        Err(RouteError::Denied("needs the owner's consent".into()))
    );
    assert_eq!(b.connect(&PortId::new("dm1/master"), &PortId::new("dm1/stream-in"), &allow), Err(RouteError::Cycle));
    assert_eq!(b.graph().to_records(), before);
    // the history holds only the three port additions
    assert!(b.undo() && b.undo() && b.undo());
    assert!(!b.undo());
    assert_eq!(b.graph().ports().count(), 0);
}
