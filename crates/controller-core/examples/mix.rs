//! The S3 check, headless: the controller receives live sources from other processes or machines, aligns them, mixes,
//! records the master and the stems, exports them, and measures how well the sources line up.
//!
//! ```sh
//! cargo run --release -p controller-core --example mix -- --live dm=/tmp/dm-link:dm/out --live click=/tmp/click-link:click/out --register /tmp/dm-allow --align 80 --seconds 20 --out /tmp/ctl-take --format wav --check click:dm
//! ```
//!
//! `--align 0` turns alignment off, for comparison. `--check A:B` finds the onsets in stems A and B and prints how far each
//! onset of A is from the nearest of B (it exits with 4 when the median is more than 3 ms).
use controller_core::{Controller, ExportFormat};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use weirdnet_audio_engine::SinkConfig;
use weirdnet_audio_engine::router::{RouterAudio, router};
use weirdnet_audio_route::{Direction, NodeId, PortFormat, PortId, PortInfo};
use weirdnet_audio_stream::clock::monotonic;
use weirdnet_audio_stream::net::AllowAll;
use weirdnet_audio_stream::remote::LinkState;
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

fn device(mut audio: RouterAudio, rate: u32, block: usize, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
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

/// Onsets: where the peak of a 1 ms window jumps above four times the peak of the 20 ms before it, at least 50 ms apart.
fn onsets(stereo: &[f32], rate: u32) -> Vec<usize> {
    let w = (rate / 1000) as usize;
    let env: Vec<f32> = stereo.as_chunks::<2>().0.chunks(w).map(|c| c.iter().fold(0.0f32, |m, f| m.max(f[0].abs()))).collect();
    let mut v: Vec<usize> = Vec::new();
    for k in 20..env.len() {
        let before = env[k - 20..k].iter().fold(0.0f32, |m, x| m.max(*x));
        if env[k] > 0.05 && env[k] > 4.0 * before && v.last().is_none_or(|&l| k * w - l > 50 * w) {
            // the first sample in the window above half its peak
            let at = (k * w..(k + 1) * w).find(|&i| stereo[i * 2].abs() >= env[k] * 0.5).unwrap_or(k * w);
            v.push(at);
        }
    }
    v
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rate = 48_000;
    let align: f64 = arg(&args, "--align").and_then(|v| v.parse().ok()).unwrap_or(80.0);
    let seconds: f64 = arg(&args, "--seconds").and_then(|v| v.parse().ok()).unwrap_or(20.0);
    let out = arg(&args, "--out").unwrap_or_else(|| "/tmp/ctl-take".into());
    let format = arg(&args, "--format").map_or(Some(ExportFormat::Wav), |f| ExportFormat::from_name(&f)).ok_or("--format wav|flac|mp3|opus")?;
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| e.to_string())?;
    let _g = rt.enter();
    let cfg =
        NodeConfig { listen: vec!["/ip4/127.0.0.1/tcp/0".parse().expect("an address")], discovery: DiscoveryMode::Disabled, ..Default::default() };
    let node = Arc::new(Node::start(&WEIRDNET, Keypair::generate_ed25519(), cfg, Arc::new(H)).map_err(|e| e.to_string())?);
    if let Some(allow) = arg(&args, "--register") {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&allow).map_err(|e| e.to_string())?;
        writeln!(f, "{}", node.peer_id()).map_err(|e| e.to_string())?;
    }
    let (control, audio) = router(SinkConfig::new(rate, 2));
    let mut ctl = Controller::start(node.clone(), control, Arc::new(AllowAll), monotonic(), rt.handle().clone(), (align > 0.0).then_some(align))?;
    let stop = Arc::new(AtomicBool::new(false));
    let _dev = device(audio, rate, 256, stop.clone());
    for (i, a) in args.iter().enumerate() {
        if a != "--live" {
            continue;
        }
        let spec = args.get(i + 1).ok_or("--live NAME=LINKFILE:PORT")?;
        let (name, rest) = spec.split_once('=').ok_or("--live NAME=LINKFILE:PORT")?;
        let (file, port) = rest.rsplit_once(':').ok_or("--live NAME=LINKFILE:PORT")?;
        let line = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        let mut parts = line.split_whitespace();
        let peer: PeerId = parts.next().ok_or("an empty link file")?.parse().map_err(|e| format!("peer: {e:?}"))?;
        let addr: Multiaddr = parts.next().ok_or("no address")?.parse().map_err(|e| format!("address: {e}"))?;
        let (node_id, port_name) = port.split_once('/').ok_or("PORT is node/name")?;
        let info = PortInfo::audio(node_id, port_name, Direction::Out, PortFormat::STEREO);
        ctl.add_remote_port(info, peer, vec![addr])?;
        let input = ctl.add_live(name)?;
        ctl.connect(&PortId::new(port), &input)?;
        println!("{port} -> {input} (from {})", NodeId::new(node_id));
    }
    let align_text = if align > 0.0 { format!("aligned to {align} ms") } else { "not aligned".to_string() };
    println!("controller {} at {rate} Hz, {align_text}", node.peer_id());
    // wait until every link is live, then let the buffers settle
    let start = Instant::now();
    while !ctl.links().iter().all(|l| l.state == LinkState::Live) {
        if start.elapsed() > Duration::from_secs(20) {
            return Err(format!("links not live: {:?}", ctl.links().iter().map(|l| (l.from.to_string(), l.state.clone())).collect::<Vec<_>>()));
        }
        ctl.mixer.pump();
        std::thread::sleep(Duration::from_millis(50));
    }
    for _ in 0..60 {
        ctl.mixer.pump();
        std::thread::sleep(Duration::from_millis(50));
    }
    ctl.mixer.record();
    let rec = Instant::now();
    let mut next = 2.0;
    while rec.elapsed().as_secs_f64() < seconds {
        ctl.mixer.pump();
        std::thread::sleep(Duration::from_millis(50));
        if rec.elapsed().as_secs_f64() >= next {
            next += 2.0;
            for l in ctl.links() {
                println!(
                    "{:.0} s: {} {:?}, delay {:.1} ms (transit {:.1} ms, buffer {:.1} ms), aligned {:?}, trim {:.0} ppm",
                    rec.elapsed().as_secs_f64(),
                    l.from,
                    l.state,
                    l.delay_frames.map_or(f64::NAN, |d| f64::from(d) / 48.0),
                    l.transit_ms.unwrap_or(f64::NAN),
                    l.buffer_frames as f64 / 48.0,
                    l.aligned,
                    l.trim_ppm
                );
            }
        }
    }
    let take = ctl.mixer.stop_recording().ok_or("not recording")?;
    stop.store(true, Ordering::Relaxed);
    let runner = weirdnet_media::ffmpeg::Runner::locate(Some("CONTROLLER_FFMPEG")).ok();
    let files = take.export(std::path::Path::new(&out), format, runner.as_ref().map(|r| r as &dyn weirdnet_media::ffmpeg::Exec))?;
    println!("recorded {:.1} s; wrote {}", take.seconds(), files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", "));
    if let Some(check) = arg(&args, "--check") {
        let (a, b) = check.split_once(':').ok_or("--check A:B")?;
        let (sa, sb) = (take.stems.get(a).ok_or("no such stem")?, take.stems.get(b).ok_or("no such stem")?);
        let (oa, ob) = (onsets(sa, rate), onsets(sb, rate));
        let mut gaps: Vec<f64> =
            oa.iter().filter_map(|&x| ob.iter().map(|&y| y as f64 - x as f64).min_by(|p, q| p.abs().total_cmp(&q.abs()))).map(|g| g / 48.0).collect();
        gaps.sort_by(f64::total_cmp);
        if gaps.is_empty() {
            return Err(format!("no onsets to compare ({} in {a}, {} in {b})", oa.len(), ob.len()));
        }
        let q = |p: f64| gaps[((gaps.len() - 1) as f64 * p).round() as usize];
        println!(
            "{a} against {b}: {} onsets in {a}, {} in {b}; {b} minus {a}: median {:.2} ms, 10th to 90th percentile {:.2} to {:.2} ms",
            oa.len(),
            ob.len(),
            q(0.5),
            q(0.1),
            q(0.9)
        );
        if q(0.5).abs() > 3.0 {
            std::process::exit(4);
        }
    }
    Ok(())
}
