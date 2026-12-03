//! The mixer on a router rendered by hand: stems and the master start on the same block, faders, mute and solo.
use controller_core::Mixer;
use std::sync::{Arc, Mutex};
use weirdnet_audio_engine::SinkConfig;
use weirdnet_audio_engine::router::{RouterAudio, router};
use weirdnet_media::waveform::Waveform;

fn impulse_at(frame: usize, len: usize) -> Waveform {
    let mut s = vec![0.0f32; len * 2];
    s[frame * 2] = 1.0;
    s[frame * 2 + 1] = 1.0;
    Waveform::new(48_000, 2, s).unwrap()
}

fn render(audio: &mut RouterAudio, mixer: &mut Mixer, blocks: usize) {
    let mut buf = vec![0.0f32; 256 * 2];
    for i in 0..blocks {
        audio.render(&mut buf);
        if i % 3 == 0 {
            mixer.pump();
        }
    }
}

fn peaks(s: &[f32]) -> Vec<(usize, f32)> {
    s.as_chunks::<2>().0.iter().enumerate().filter(|(_, f)| f[0].abs() > 0.01).map(|(i, f)| (i, f[0])).collect()
}

#[test]
fn stems_and_master_line_up_and_the_strip_controls_work() {
    let (control, mut audio) = router(SinkConfig::new(48_000, 2));
    let r = Arc::new(Mutex::new(control));
    let mut m = Mixer::new(r.clone(), 10.0).unwrap();
    m.add_recorded("a", &impulse_at(1000, 20_000), 0).unwrap();
    render(&mut audio, &mut m, 7);
    // added later, so its tap starts later than the master's
    m.add_recorded("b", &impulse_at(1000, 20_000), 500).unwrap();
    render(&mut audio, &mut m, 5);
    m.set_gain("b", -6.0206).unwrap();
    m.record();
    render(&mut audio, &mut m, 2);
    m.play_from(0);
    render(&mut audio, &mut m, 40);
    let take = m.stop_recording().unwrap();
    let (pa, pb, pm) = (peaks(&take.stems["a"]), peaks(&take.stems["b"]), peaks(&take.master));
    assert_eq!(pa.len(), 1, "{pa:?}");
    assert_eq!(pb.len(), 1, "{pb:?}");
    // a plays 10 ms (480 frames) after play plus 1000; b 500 frames later; stems are before the fader
    assert_eq!(pb[0].0 - pa[0].0, 500);
    assert!((pb[0].1 - 1.0).abs() < 1e-6);
    assert_eq!(pm.len(), 2, "{pm:?}");
    assert_eq!(pm[0].0, pa[0].0, "the master and the stems start on the same block");
    assert!((pm[0].1 - 1.0).abs() < 1e-6 && (pm[1].1 - 0.5).abs() < 1e-3, "{pm:?}");
    assert_eq!(take.master.len(), take.stems["a"].len());

    // mute a, then solo b, then solo a as well
    m.stop();
    m.set_muted("a", true).unwrap();
    m.record();
    m.play_from(0);
    render(&mut audio, &mut m, 40);
    let t = m.stop_recording().unwrap();
    assert_eq!(peaks(&t.master).len(), 1, "a is muted");
    m.stop();
    m.set_muted("a", false).unwrap();
    m.set_solo("b", true).unwrap();
    m.record();
    m.play_from(0);
    render(&mut audio, &mut m, 40);
    let t = m.stop_recording().unwrap();
    let pm = peaks(&t.master);
    assert_eq!(pm.len(), 1, "only b is soloed: {pm:?}");
    assert!((pm[0].1 - 0.5).abs() < 1e-3);
    assert_eq!(m.strips().len(), 2);
    m.remove("a").unwrap();
    assert_eq!(m.strips().len(), 1);
    assert!(m.add_recorded("bad/name", &impulse_at(0, 10), 0).is_err());
}

#[test]
fn the_master_never_goes_above_full_scale() {
    let (control, mut audio) = router(SinkConfig::new(48_000, 2));
    let r = Arc::new(Mutex::new(control));
    let mut m = Mixer::new(r.clone(), 0.0).unwrap();
    // two full-scale tones in phase: their sum is 2.0, which would clip
    let tone = |len: usize| {
        let s: Vec<f32> = (0..len)
            .flat_map(|i| {
                let v = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin();
                [v, v]
            })
            .collect();
        Waveform::new(48_000, 2, s).unwrap()
    };
    m.add_recorded("a", &tone(48_000), 0).unwrap();
    m.add_recorded("b", &tone(48_000), 0).unwrap();
    m.record();
    m.play_from(0);
    render(&mut audio, &mut m, 120);
    let take = m.stop_recording().unwrap();
    let peak = take.master.iter().fold(0.0f32, |p, s| p.max(s.abs()));
    let stem = take.stems["a"].iter().fold(0.0f32, |p, s| p.max(s.abs()));
    assert!(stem > 0.99, "the stems are full scale: {stem}");
    assert!(peak <= 1.0 + 1e-6, "the master is limited: {peak}");
    assert!(peak > 0.9, "and still loud: {peak}");
}
