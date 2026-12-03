//! C5: patch bay edits follow the collab project's rights (from the host, then the stored
//! certificate), and a locked edit changes nothing.
use controller_core::Patchbay;
use controller_core::collab::EditError;
use weirdnet_audio_route::{Direction, PortFormat, PortId, PortInfo};
use weirdnet_songnotes::perm::{ROUTE_CONNECT, ROUTE_MANAGE, ROUTE_PUBLISH};
use weirdnet_songnotes::stage::{CERT_TTL_MS, Cert, Source, Stage};
use weirdnet_songnotes::{Decision, Explained, Keypair, Panel, Permission, Person, ProjectId, ProjectView, RoleId, Standing, Step, UserId};

fn view(host: &UserId, me: &UserId, connect: Decision) -> ProjectView {
    let right = |p: &str, d| Explained { who: me.clone(), permission: Permission::new(p), decision: d, chain: vec![Step::DefaultDeny] };
    ProjectView {
        project: ProjectId::new("p1"),
        title: "Jam".into(),
        host: host.clone(),
        standing: Standing::Member(RoleId::new("engineer")),
        people: vec![
            Person { user: host.clone(), role: RoleId::new("host"), apps: vec![] },
            Person { user: me.clone(), role: RoleId::new("engineer"), apps: vec![] },
        ],
        audit: vec![],
        consent_requests: vec![],
        grants: vec![],
        rights: vec![right(ROUTE_PUBLISH, Decision::Allowed), right(ROUTE_CONNECT, connect), right(ROUTE_MANAGE, Decision::Denied)],
        at_ms: 0,
    }
}

#[test]
fn patch_bay_edits_follow_the_project_rights() {
    let host = Keypair::generate_ed25519();
    let (h, me) = (UserId::of_keypair(&host), UserId::of_keypair(&Keypair::generate_ed25519()));
    let mut st = Stage::new("controller", me.clone(), ProjectId::new("p1"), h.clone());
    let (out, inp) =
        (PortInfo::audio("dm1", "master", Direction::Out, PortFormat::STEREO), PortInfo::audio("monitor", "in-1", Direction::In, PortFormat::STEREO));
    let mut b = Patchbay::new();

    // nothing heard yet: locked, with Open in Collab
    match b.add_port_in(&st, 1_000, out.clone()) {
        Err(EditError::Locked(l)) => assert_eq!(l.open.panel, Panel::Collab),
        other => panic!("expected locked, got {other:?}"),
    }
    assert!(b.graph().ports().next().is_none(), "a locked edit changes nothing");

    // the host allows publishing; connecting needs the owner's consent
    let v = view(&h, &me, Decision::NeedsConsent { owner: h.clone() });
    st.apply_view(v.clone(), 1_000);
    b.add_port_in(&st, 1_000, out.clone()).unwrap();
    b.add_port_in(&st, 1_000, inp.clone()).unwrap();
    let (from, to): (PortId, PortId) = (out.id.clone(), inp.id.clone());
    match b.connect_in(&st, 1_000, &from, &to) {
        Err(EditError::Locked(l)) => assert_eq!((l.owner, l.open.panel), (Some(h.clone()), Panel::Stage)),
        other => panic!("expected needs consent, got {other:?}"),
    }
    assert_eq!(b.graph().ports().count(), 2, "the refused connection changed nothing");

    // consent given: the host's next view allows it; the certificate keeps it after the host is gone
    let v = view(&h, &me, Decision::Allowed);
    st.apply_view(v.clone(), 2_000);
    st.apply_cert(Cert::issue(&host, &v, &me, 2_000, CERT_TTL_MS).unwrap(), 2_000).unwrap();
    let mut b = Patchbay::new();
    b.add_port_in(&st, 2_000, out.clone()).unwrap();
    b.add_port_in(&st, 2_000, inp.clone()).unwrap();
    let c = b.connect_in(&st, 2_000, &from, &to).unwrap();
    st.lost_host();
    assert_eq!(st.source(3_000), Source::Stored);
    // managing routes is the host's (denied for an engineer here)
    assert!(matches!(b.disconnect_in(&st, 3_000, &c), Err(EditError::Locked(_))));
    assert!(matches!(b.set_in(&st, 3_000, &c, -6.0, true), Err(EditError::Locked(_))));
    // once the certificate expires, everything locks
    assert!(matches!(b.connect_in(&st, 2_000 + CERT_TTL_MS + 1, &from, &to), Err(EditError::Locked(_))));
}
