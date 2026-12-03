//! A test source for the S3 check: clicks on the drum machine's beats, made on this process's own clock and sent over its own
//! path, so the controller has two sources to line up.
//!
//! It measures the drum machine's clock, listens to its stream for a kick and places it with the stream's `epoch_ns`, and clicks at that
//! moment plus whole beats, by its own clock. Sent with `--hold MS`, its path is that much longer than the drum machine's.
//!
//! ```sh
//! cargo run --release -p controller-core --example click_source -- --follow /tmp/dm-link --register /tmp/dm-allow --link /tmp/click-link --bpm 100 --hold 25
//! ```
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use weirdnet_audio_engine::SinkConfig;
use weirdnet_audio_engine::router::{RouterAudio, router};
use weirdnet_audio_route::{ConnectOptions, Direction, Executor, Graph, NodeId, PortFormat, PortId, PortInfo};
use weirdnet_audio_stream::clock::{ClockFn, ClockSample, measure, monotonic};
use weirdnet_audio_stream::net::{AllowAll, Subscriber};
use weirdnet_audio_stream::remote::{EPOCH_PARAM, Peers, RemoteExecutor, RemoteOptions};
use weirdnet_audio_stream::{StreamEvent, StreamId, SubscribeOptions};
use weirdnet_net::{DiscoveryMode, Handler, Keypair, Multiaddr, Node, NodeConfig, PeerId, WEIRDNET};

struct H;
impl Handler<String, String> for H {
    fn request(&self, _: &PeerId, q: String) -> String {
        q
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// Renders `audio` in blocks at `rate`, as a device would, until `stop`.
pub fn device(mut audio: RouterAudio, rate: u32, block: usize, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = vec![0.0f32; block * 2];
        let start = Instant::now();
        let mut done = 0u64;
        while !stop.load(Ordering::Relaxed) {
            audio.render(&mut buf);
            done += block as u64;
            if let Some(wait) = Duration::from_secs_f64(done as f64 / f64::from(rate)).checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
        }
    })
}

fn link(path: &str) -> Result<(PeerId, Multiaddr), String> {
    let line = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut parts = line.split_whitespace();
    let peer = parts.next().ok_or("an empty link file")?.parse().map_err(|e| format!("peer: {e:?}"))?;
    let addr = parts.next().ok_or("no address in the link file")?.parse().map_err(|e| format!("address: {e}"))?;
    Ok((peer, addr))
}

/// Hits, as (frame, peak): where the peak of a 1 ms window jumps above four times the peak of the 20 ms before it, at
/// least 50 ms apart.
fn hits(x: &[f32], rate: u32) -> Vec<(usize, f32)> {
    let w = (rate / 1000) as usize;
    let env: Vec<f32> = x.chunks(w).map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs()))).collect();
    let mut v: Vec<(usize, f32)> = Vec::new();
    for k in 20..env.len() {
        let before = env[k - 20..k].iter().fold(0.0f32, |m, s| m.max(*s));
        if env[k] > 0.05 && env[k] > 4.0 * before && v.last().is_none_or(|l| k * w - l.0 > 50 * w) {
            let at = (k * w..((k + 1) * w).min(x.len())).find(|&i| x[i].abs() >= env[k] * 0.5).unwrap_or(k * w);
            let peak = env[k..(k + 30).min(env.len())].iter().fold(0.0f32, |m, s| m.max(*s));
            v.push((at, peak));
        }
    }
    v
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let follow = arg(&args, "--follow").ok_or("--follow LINKFILE (the drum machine's)")?;
    let out_link = arg(&args, "--link").unwrap_or_else(|| "/tmp/click-link".into());
    let bpm: f64 = arg(&args, "--bpm").and_then(|v| v.parse().ok()).unwrap_or(100.0);
    let hold: f64 = arg(&args, "--hold").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let seconds: f64 = arg(&args, "--seconds").and_then(|v| v.parse().ok()).unwrap_or(f64::INFINITY);
    let rate = 48_000;
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| e.to_string())?;
    let _g = rt.enter();
    let cfg =
        NodeConfig { listen: vec!["/ip4/127.0.0.1/tcp/0".parse().expect("an address")], discovery: DiscoveryMode::Disabled, ..Default::default() };
    let node = Arc::new(Node::start(&WEIRDNET, Keypair::generate_ed25519(), cfg, Arc::new(H)).map_err(|e| e.to_string())?);
    if let Some(allow) = arg(&args, "--register") {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&allow).map_err(|e| e.to_string())?;
        writeln!(f, "{}", node.peer_id()).map_err(|e| e.to_string())?;
    }
    let (dm_peer, dm_addr) = link(&follow)?;
    let clock = monotonic();
    // the drum machine's clock minus this one, from the exchange with the shortest round trip
    let mut best: Option<ClockSample> = None;
    for _ in 0..5 {
        let s = rt.block_on(measure(&node, dm_peer, std::slice::from_ref(&dm_addr), &clock, 16)).map_err(|e| e.to_string())?;
        if best.is_none_or(|b| s.rtt_ns < b.rtt_ns) {
            best = Some(s);
        }
    }
    let offset = best.expect("measured").offset_ns;
    let mut sub = None;
    for _ in 0..50 {
        match rt.block_on(Subscriber::connect(&node, dm_peer, std::slice::from_ref(&dm_addr), &StreamId::new("dm/out"), SubscribeOptions::default()))
        {
            Ok(s) => {
                sub = Some(s);
                break;
            }
            Err(e) => {
                eprintln!("waiting for dm/out: {e}");
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    let mut sub = sub.ok_or("dm/out never answered")?;
    let period = 60.0 / bpm;
    // The drum machine was playing before its stream started, so its stream's first sample is not a beat: listen for 3 s
    // and find its loudest hits (its kicks, on the beats). The frame of the first one, on the stream's epoch, is a beat.
    let mut epoch = sub.info().param(EPOCH_PARAM).and_then(|v| v.parse::<u64>().ok());
    let (mut left, mut start_pts) = (Vec::new(), None);
    let listen = std::time::Instant::now();
    while listen.elapsed() < Duration::from_secs(3) {
        match rt.block_on(async { tokio::time::timeout(Duration::from_millis(500), sub.next()).await }) {
            Ok(Some(StreamEvent::Frame(f))) => {
                let start = *start_pts.get_or_insert(f.pts);
                let s = f.f32_samples();
                left.resize((f.pts - start) as usize, 0.0);
                left.extend(s.chunks(2).map(|c| c[0]));
            }
            Ok(Some(StreamEvent::InfoChanged(info))) => epoch = info.param(EPOCH_PARAM).and_then(|v| v.parse().ok()).or(epoch),
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    drop(sub);
    let dm_epoch = epoch.ok_or("dm/out has no epoch_ns")?;
    let hits = hits(&left, rate);
    let loudest = hits.iter().fold(0.0f32, |m, h| m.max(h.1));
    let kick = hits.iter().find(|h| h.1 >= loudest * 0.6).ok_or("no hits heard on dm/out")?;
    let kick_frame = start_pts.unwrap_or(0) as i128 + kick.0 as i128;
    let first = dm_epoch as i128 + kick_frame * 1_000_000_000 / i128::from(rate) - i128::from(offset);
    println!(
        "following the drum machine's beats: a kick at its stream frame {kick_frame}, {:.3} s on this clock, a beat every {period:.3} s",
        first as f64 / 1e9
    );

    let (mut control, audio) = router(SinkConfig::new(rate, 2));
    let source_clock: ClockFn = clock.clone();
    let mut last: Option<i64> = None;
    let mut ring = 0usize;
    control
        .add_source(
            "click/out",
            Box::new(move |out: &mut [f32]| {
                let now = source_clock() as i128;
                for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                    let t = (now + i as i128 * 1_000_000_000 / i128::from(rate) - first) as f64 / 1e9;
                    let beat = (t / period).floor() as i64;
                    if last.is_some_and(|l| l != beat) && t >= 0.0 {
                        ring = 96;
                    }
                    last = Some(beat);
                    let v = if ring > 0 { 0.8 * ring as f32 / 96.0 } else { 0.0 };
                    ring = ring.saturating_sub(1);
                    *f = [v, v];
                }
            }),
        )
        .map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let _dev = device(audio, rate, 256, stop.clone());
    let peers: Arc<dyn Peers> = Arc::new(|_: &NodeId| None);
    let opts = RemoteOptions { send_hold_ms: hold, ..Default::default() };
    let mut exec = RemoteExecutor::start(node.clone(), Arc::new(Mutex::new(control)), peers, Arc::new(AllowAll), clock, rt.handle().clone(), opts)
        .map_err(|e| e.to_string())?;
    let mut g = Graph::new();
    g.add_port(PortInfo::audio("click", "out", Direction::Out, PortFormat::STEREO)).map_err(|e| e.to_string())?;
    g.add_port(PortInfo::audio("ctl", "click", Direction::In, PortFormat::STEREO)).map_err(|e| e.to_string())?;
    g.connect(&PortId::new("click/out"), &PortId::new("ctl/click"), ConnectOptions::default()).map_err(|e| e.to_string())?;
    exec.apply(&g).map_err(|e| e.to_string())?;
    let addr = node.reachable_addrs().into_iter().find(|a| !a.contains("p2p-circuit")).ok_or("no address")?;
    std::fs::write(&out_link, format!("{} {addr}\n", node.peer_id())).map_err(|e| e.to_string())?;
    println!("sending click/out ({hold} ms held) as {} at {addr}; link file {out_link}", node.peer_id());
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < seconds {
        std::thread::sleep(Duration::from_millis(500));
    }
    stop.store(true, Ordering::Relaxed);
    Ok(())
}
