//! SongNotes controller, desktop: the patch bay and mixer window over `controller_core::desk`.
//!
//! `controller [--live NAME=LINKFILE:PORT]... [--register ALLOW] [--align MS] [--out DIR]`. Each `--live` adds a live strip
//! `NAME` fed by another node's output `PORT` (node/name), found through the link file that node wrote (its peer id and
//! address, as `route_link send` and `click_source` write). `--register` appends this controller's peer id to a sender's allow
//! file. `--align` is the whole delay every received link is held to (default 80; 0 turns alignment off). `--out` is where
//! takes are exported (default `$XDG_DATA_HOME/songnotes/controller/takes`).
//!
//! Environment: `CONTROLLER_AUDIO` is `pipewire`, `none` (no device: the mixer runs on its own clock, silent) or unset (the
//! default device); `CONTROLLER_FFMPEG` is the ffmpeg for FLAC, MP3 and Opus; `CONTROLLER_LOG` prints each message the window
//! shows; `CONTROLLER_EXIT_AFTER_MS` quits after that long (for scripts).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod audio;
mod caret;
mod version;
mod x11_chromeless;

use controller_core::Controller;
use controller_core::desk::Desk;
use gpui::{App, Bounds, Focusable, WindowBounds, WindowDecorations, WindowOptions, prelude::*, px, size};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use weirdnet_audio_route::{Direction, PortFormat, PortId, PortInfo};
use weirdnet_net::{DiscoveryMode, Handler, Keypair, Multiaddr, Node, NodeConfig, PeerId, WEIRDNET};
use weirdnet_streaming::clock::monotonic;
use weirdnet_streaming::net::AllowAll;

const USAGE: &str = "usage: controller [--live NAME=LINKFILE:PORT]... [--register ALLOW] [--align MS] [--out DIR]";

struct Echo;
impl Handler<String, String> for Echo {
    fn request(&self, _: &PeerId, q: String) -> String {
        q
    }
}

struct Args {
    live: Vec<(String, PathBuf, String)>,
    register: Option<PathBuf>,
    align: f64,
    out: PathBuf,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    let mut a = Args { live: Vec::new(), register: None, align: 80.0, out: data.join("songnotes/controller/takes") };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| USAGE.to_string());
        match x.as_str() {
            "--live" => {
                let spec = value()?;
                let (name, rest) = spec.split_once('=').ok_or(USAGE)?;
                let (file, port) = rest.rsplit_once(':').ok_or(USAGE)?;
                a.live.push((name.to_string(), PathBuf::from(file), port.to_string()));
            }
            "--register" => a.register = Some(PathBuf::from(value()?)),
            "--align" => a.align = value()?.parse().map_err(|_| "--align takes milliseconds")?,
            "--out" => a.out = PathBuf::from(value()?),
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--version" => {
                println!("controller {}", version::LONG);
                std::process::exit(0);
            }
            _ => return Err(format!("unknown argument {x}\n{USAGE}")),
        }
    }
    Ok(a)
}

fn link(file: &std::path::Path) -> Result<(PeerId, Multiaddr), String> {
    let line = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut parts = line.split_whitespace();
    let peer = parts.next().ok_or("an empty link file")?.parse().map_err(|e| format!("peer id: {e:?}"))?;
    let addr = parts.next().ok_or("no address in the link file")?.parse().map_err(|e| format!("address: {e}"))?;
    Ok((peer, addr))
}

fn main() {
    if let Err(e) = run() {
        eprintln!("controller: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args = parse(&std::env::args().skip(1).collect::<Vec<_>>())?;
    let log = std::env::var_os("CONTROLLER_LOG").is_some();
    // the runtime lives as long as the process
    let rt = Box::leak(Box::new(tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| e.to_string())?));
    let _g = rt.enter();
    let cfg =
        NodeConfig { listen: vec!["/ip4/0.0.0.0/tcp/0".parse().expect("an address")], discovery: DiscoveryMode::Disabled, ..Default::default() };
    let node = Arc::new(Node::start(&WEIRDNET, Keypair::generate_ed25519(), cfg, Arc::new(Echo)).map_err(|e| e.to_string())?);
    if let Some(allow) = &args.register {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(allow).map_err(|e| format!("{}: {e}", allow.display()))?;
        writeln!(f, "{}", node.peer_id()).map_err(|e| e.to_string())?;
    }
    let (control, audio) = audio::start(audio::Output::parse(std::env::var("CONTROLLER_AUDIO").ok().as_deref()))?;
    let align = (args.align > 0.0).then_some(args.align);
    let mut ctl = Controller::start(node.clone(), control, Arc::new(AllowAll), monotonic(), rt.handle().clone(), align)?;
    let mut problems = Vec::new();
    for (name, file, port) in &args.live {
        let added = (|| {
            let (peer, addr) = link(file)?;
            let (node_id, port_name) = port.split_once('/').ok_or("PORT is node/name")?;
            ctl.add_remote_port(PortInfo::audio(node_id, port_name, Direction::Out, PortFormat::STEREO), peer, vec![addr])?;
            let input = ctl.add_live(name)?;
            ctl.connect(&PortId::new(port.as_str()), &input).map(|_| ())
        })();
        if let Err(e) = added {
            problems.push(format!("{name}: {e}"));
        }
    }
    let runner = weirdnet_media::ffmpeg::Runner::locate(Some("CONTROLLER_FFMPEG")).ok();
    let mut desk = Desk::new(ctl, args.out.clone(), runner.map(|r| Box::new(r) as Box<dyn weirdnet_media::ffmpeg::Exec>));
    if !problems.is_empty() {
        desk.say(problems.join("; "));
    }
    let status = format!(
        "{} Hz · {} · {} · takes in {}",
        audio.sample_rate,
        audio.description,
        align.map_or("not aligned".to_string(), |a| format!("aligned to {a} ms")),
        args.out.display()
    );
    println!("controller {} · {status}", node.peer_id());
    let exit_after = std::env::var("CONTROLLER_EXIT_AFTER_MS").ok().and_then(|v| v.parse::<u64>().ok());
    let tiling = app::tiling_detected(|k| std::env::var(k).ok());
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1100.0), px(700.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: window_titlebar(),
            window_decorations: Some(WindowDecorations::Client),
            window_min_size: Some(size(px(760.0), px(480.0))),
            app_id: Some("org.songnotes.controller".into()),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| app::ControllerView::new(desk, audio, status, tiling, log, exit_after, cx));
            window.set_window_title("SongNotes controller");
            window.focus(&view.focus_handle(cx), cx);
            view.update(cx, |v, cx| v.start(cx));
            view
        })
        .expect("open window");
        cx.activate(true);
        println!("window opened");
    });
    Ok(())
}

/// No system title bar: the app draws its own. On macOS the window keeps its native buttons, so they are moved off screen and the
/// app's buttons (top left, the traditional order) take their place.
fn window_titlebar() -> Option<gpui::TitlebarOptions> {
    #[cfg(target_os = "macos")]
    {
        Some(gpui::TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(gpui::point(gpui::px(-100.0), gpui::px(-100.0))),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}
