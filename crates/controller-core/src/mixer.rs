//! The mixer (S3): a strip per source summed into a master, recorded and exported.
//!
//! It runs on a weirdnet-audio-engine router. Each strip is a router bus whose input is the strip's graph port (`ctl/<id>`). Its
//! output feeds the master bus, with the strip's gain, mute and solo, and a stem tap before the gain. The master's output feeds
//! the device and the master tap, and is the graph port `ctl/master>out`, so it can be routed on, for example to a monitor.
//!
//! Live strips are fed through the graph: remote links come through the remote executor, aligned to one whole delay. Recorded
//! strips play a waveform from the session position, delayed by the same whole delay, so they line up with what is live.
//!
//! The router's audio side runs wherever the app puts it (a device, or a clocked thread). Call [`Mixer::pump`] at least every
//! second, from any thread that owns the mixer. It moves what the taps hold into the take while recording, and discards it
//! otherwise.
use crate::export::{ExportFormat, encode};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use weirdnet_audio_engine::SinkConfig;
use weirdnet_audio_engine::router::{DEVICE, Route, RouterControl, RouterTap};
use weirdnet_audio_route::{Direction, PortFormat, PortId, PortInfo};
use weirdnet_media::ffmpeg::Exec;
use weirdnet_media::waveform::Waveform;

/// The controller's node in the graph.
pub const NODE: &str = "ctl";
/// The master bus input.
pub const MASTER: &str = "ctl/master";
/// The master output: a graph port.
pub const MASTER_OUT: &str = "ctl/master>out";
const MASTER_TAP: &str = "ctl/master>rec";
/// The master's limiter ceiling, dBFS: nothing leaves the master above full scale, so a loud sum is held down instead of
/// clipping in the device and the export.
pub const MASTER_CEILING_DB: f32 = 0.0;
/// Seconds of audio a tap holds between pumps.
const TAP_SECONDS: usize = 4;

/// The graph port of strip `id`.
pub fn strip_port(id: &str) -> PortId {
    PortId::new(&format!("{NODE}/{id}"))
}

fn out_of(id: &str) -> String {
    format!("{NODE}/{id}>out")
}

fn rec_of(id: &str) -> String {
    format!("{NODE}/{id}>rec")
}

fn file_of(id: &str) -> String {
    format!("{NODE}/{id}>file")
}

/// What feeds a strip.
#[derive(Clone, Debug, PartialEq)]
pub enum StripKind {
    /// The graph: another app's output, local or remote.
    Live,
    /// A waveform placed on the session timeline.
    Recorded {
        /// Its length, frames.
        frames: usize,
        /// Where it starts on the timeline, frames (negative starts inside it).
        offset_frames: i64,
    },
}

/// One strip as the UI shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct StripInfo {
    /// Its id (the port is `ctl/<id>`).
    pub id: String,
    /// Live or recorded.
    pub kind: StripKind,
    /// Fader, decibels.
    pub gain_db: f32,
    /// Muted.
    pub muted: bool,
    /// Soloed.
    pub solo: bool,
    /// The peak of the last blocks (linear), before the fader.
    pub level: f32,
}

/// A recording: the master and every strip's stem, interleaved stereo at the mixer's rate.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Take {
    /// Sample rate.
    pub sample_rate: u32,
    /// The master.
    pub master: Vec<f32>,
    /// Each strip's stem (before its fader), by strip id.
    pub stems: BTreeMap<String, Vec<f32>>,
}

impl Take {
    /// Its length, seconds.
    pub fn seconds(&self) -> f64 {
        self.master.len() as f64 / 2.0 / f64::from(self.sample_rate.max(1))
    }

    fn wave(&self, samples: &[f32]) -> Result<Waveform, String> {
        Waveform::new(self.sample_rate, 2, samples.to_vec()).map_err(|e| e.to_string())
    }

    /// Writes `mix.<ext>` and `stems/<id>.<ext>` to `dir`; returns the files written.
    pub fn export(&self, dir: &Path, format: ExportFormat, exec: Option<&dyn Exec>) -> Result<Vec<std::path::PathBuf>, String> {
        let stems = dir.join("stems");
        std::fs::create_dir_all(&stems).map_err(|e| format!("{}: {e}", stems.display()))?;
        let max = 4 << 30;
        let mut written = Vec::new();
        let mut put = |path: std::path::PathBuf, samples: &[f32]| -> Result<(), String> {
            let bytes = encode(exec, &self.wave(samples)?, format, max)?;
            std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            written.push(path);
            Ok(())
        };
        put(dir.join(format!("mix.{}", format.extension())), &self.master)?;
        for (id, s) in &self.stems {
            put(stems.join(format!("{id}.{}", format.extension())), s)?;
        }
        Ok(written)
    }
}

/// Play position for recorded strips, shared with their audio side.
#[derive(Default)]
struct Transport {
    playing: AtomicBool,
    generation: AtomicU64,
    from: AtomicU64,
}

/// What a tap has delivered: a count since it was made and the last second, so a recording can start every tap at the same block.
struct Log {
    tap: RouterTap,
    /// Samples read since the tap was made.
    total: u64,
    /// The newest samples; `recent[0]` is sample `total - recent.len()`.
    recent: Vec<f32>,
    /// While recording: everything from the take's start.
    keep: Option<Vec<f32>>,
    /// The peak of what was read since [`Mixer::meters`] last asked.
    peak: f32,
}

impl Log {
    fn new(tap: RouterTap) -> Log {
        Log { tap, total: 0, recent: Vec::new(), keep: None, peak: 0.0 }
    }

    fn drain(&mut self, scratch: &mut [f32], history: usize) {
        loop {
            let n = self.tap.read(scratch);
            if n == 0 {
                break;
            }
            self.total += n as u64;
            self.peak = scratch[..n].iter().fold(self.peak, |m, s| m.max(s.abs()));
            if let Some(k) = self.keep.as_mut() {
                k.extend_from_slice(&scratch[..n]);
            }
            self.recent.extend_from_slice(&scratch[..n]);
        }
        if self.recent.len() > history * 2 {
            self.recent.drain(..self.recent.len() - history);
        }
    }

    /// Starts keeping from sample `from` (within the history; earlier samples are lost and come out as silence).
    fn keep_from(&mut self, from: u64) {
        let first = self.total - self.recent.len() as u64;
        let mut k = Vec::new();
        if from < first {
            k.resize((first - from) as usize, 0.0);
        }
        let skip = from.saturating_sub(first) as usize;
        k.extend_from_slice(self.recent.get(skip..).unwrap_or(&[]));
        self.keep = Some(k);
    }
}

struct Strip {
    info: StripInfo,
    log: Log,
    /// Samples the master tap had delivered before this strip's tap got its first block (the largest difference seen when the
    /// master is drained first).
    behind: u64,
}

/// The mixer.
pub struct Mixer {
    router: Arc<Mutex<RouterControl>>,
    config: SinkConfig,
    strips: BTreeMap<String, Strip>,
    master: Log,
    delay_frames: u64,
    transport: Arc<Transport>,
    played_at: Option<(u64, u64)>,
    recording: bool,
    scratch: Vec<f32>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Mixer {
    /// A mixer on `router` (stereo), with recorded strips delayed by `delay_ms` to line up with live strips aligned to it.
    pub fn new(router: Arc<Mutex<RouterControl>>, delay_ms: f64) -> Result<Mixer, String> {
        let (config, master_tap) = {
            let mut r = lock(&router);
            let config = r.config();
            if config.channels != 2 {
                return Err("the mixer is stereo".into());
            }
            r.add_bus(MASTER, MASTER_OUT).map_err(err)?;
            r.set_limit(MASTER, Some(MASTER_CEILING_DB)).map_err(err)?;
            let tap = r.add_tap(MASTER_TAP, config.sample_rate as usize * TAP_SECONDS).map_err(err)?;
            r.connect(Route::new(MASTER_OUT, DEVICE)).map_err(err)?;
            r.connect(Route::new(MASTER_OUT, MASTER_TAP)).map_err(err)?;
            (config, tap)
        };
        let delay_frames = (delay_ms.max(0.0) * f64::from(config.sample_rate) / 1000.0).round() as u64;
        Ok(Mixer {
            router,
            config,
            strips: BTreeMap::new(),
            master: Log::new(master_tap),
            delay_frames,
            transport: Arc::new(Transport::default()),
            played_at: None,
            recording: false,
            scratch: vec![0.0; config.sample_rate as usize * 2],
        })
    }

    /// The router's format.
    pub fn config(&self) -> SinkConfig {
        self.config
    }

    /// The master output's graph port.
    pub fn master_port(&self) -> PortInfo {
        PortInfo::audio(NODE, "master>out", Direction::Out, PortFormat::STEREO)
    }

    fn add_strip(&mut self, id: &str, kind: StripKind) -> Result<(), String> {
        if id.is_empty() || id.contains(['/', '>', '<']) || id == "master" {
            return Err(format!("{id:?} is not a strip name (no slashes or angle brackets, not master)"));
        }
        if self.strips.contains_key(id) {
            return Err(format!("a strip {id} exists"));
        }
        let port = strip_port(id);
        let (out, rec) = (out_of(id), rec_of(id));
        let mut r = lock(&self.router);
        r.add_bus(port.as_str(), &out).map_err(err)?;
        let tap = match r.add_tap(&rec, self.config.sample_rate as usize * TAP_SECONDS) {
            Ok(t) => t,
            Err(e) => {
                let _ = r.remove(&out);
                return Err(e.to_string());
            }
        };
        if let Err(e) = r.connect(Route::new(&out, MASTER)).and_then(|()| r.connect(Route::new(&out, &rec))) {
            let _ = r.remove(&out);
            let _ = r.remove(&rec);
            return Err(e.to_string());
        }
        drop(r);
        let info = StripInfo { id: id.to_string(), kind, gain_db: 0.0, muted: false, solo: false, level: 0.0 };
        self.pump();
        let behind = self.master.total;
        self.strips.insert(id.to_string(), Strip { info, log: Log::new(tap), behind });
        Ok(())
    }

    /// A strip fed by the graph. Returns its graph port (an input).
    pub fn add_live(&mut self, id: &str) -> Result<PortInfo, String> {
        self.add_strip(id, StripKind::Live)?;
        Ok(PortInfo::audio(NODE, id, Direction::In, PortFormat::STEREO))
    }

    /// A strip playing `wave` (stereo at the mixer's rate) from timeline frame `offset_frames`.
    pub fn add_recorded(&mut self, id: &str, wave: &Waveform, offset_frames: i64) -> Result<(), String> {
        if wave.sample_rate() != self.config.sample_rate || wave.channels() != 2 {
            return Err(format!("{id}: the waveform must be stereo at {} Hz", self.config.sample_rate));
        }
        let samples: Arc<[f32]> = wave.samples().into();
        let frames = samples.len() / 2;
        self.add_strip(id, StripKind::Recorded { frames, offset_frames })?;
        let (transport, delay) = (self.transport.clone(), self.delay_frames as i64);
        let (mut generation, mut pos) = (u64::MAX, 0i64);
        let render = Box::new(move |out: &mut [f32]| {
            let playing = transport.playing.load(Ordering::Acquire);
            let g = transport.generation.load(Ordering::Acquire);
            if g != generation {
                generation = g;
                pos = transport.from.load(Ordering::Acquire) as i64;
            }
            for f in out.as_chunks_mut::<2>().0 {
                let at = pos - delay - offset_frames;
                *f = if playing && at >= 0 && (at as usize) < frames { [samples[at as usize * 2], samples[at as usize * 2 + 1]] } else { [0.0, 0.0] };
                if playing {
                    pos += 1;
                }
            }
        });
        let mut r = lock(&self.router);
        let file = file_of(id);
        let port = strip_port(id);
        r.add_source(&file, render).map_err(err)?;
        r.connect(Route::new(&file, port.as_str())).map_err(err)
    }

    /// Removes a strip.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let s = self.strips.remove(id).ok_or_else(|| format!("no strip {id}"))?;
        let mut r = lock(&self.router);
        if matches!(s.info.kind, StripKind::Recorded { .. }) {
            let _ = r.remove(&file_of(id));
        }
        let _ = r.remove(&rec_of(id));
        r.remove(&out_of(id)).map_err(err)
    }

    fn strip(&mut self, id: &str) -> Result<&mut Strip, String> {
        self.strips.get_mut(id).ok_or_else(|| format!("no strip {id}"))
    }

    /// Sets a strip's fader.
    pub fn set_gain(&mut self, id: &str, db: f32) -> Result<(), String> {
        let out = out_of(id);
        self.strip(id)?;
        lock(&self.router).connect(Route::new(&out, MASTER).gain_db(db)).map_err(err)?;
        self.strip(id)?.info.gain_db = db;
        Ok(())
    }

    /// Mutes or unmutes a strip (its stem too).
    pub fn set_muted(&mut self, id: &str, muted: bool) -> Result<(), String> {
        self.strip(id)?;
        lock(&self.router).set_muted(&out_of(id), muted).map_err(err)?;
        self.strip(id)?.info.muted = muted;
        Ok(())
    }

    /// Solos a strip: while any strip is soloed, only soloed strips reach the master.
    pub fn set_solo(&mut self, id: &str, solo: bool) -> Result<(), String> {
        self.strip(id)?;
        lock(&self.router).set_solo(&out_of(id), solo).map_err(err)?;
        self.strip(id)?.info.solo = solo;
        Ok(())
    }

    /// The strips, with their levels.
    pub fn strips(&self) -> Vec<StripInfo> {
        let r = lock(&self.router);
        self.strips.values().map(|s| StripInfo { level: r.level(&out_of(&s.info.id)).unwrap_or(0.0), ..s.info.clone() }).collect()
    }

    /// Every strip's peak (before its fader) and the master's, over everything the taps delivered since the last call: a meter
    /// that reads it misses no short peak, however seldom it reads. Pumps first.
    pub fn meters(&mut self) -> (BTreeMap<String, f32>, f32) {
        self.pump();
        let strips = self.strips.iter_mut().map(|(id, s)| (id.clone(), std::mem::take(&mut s.log.peak))).collect();
        (strips, std::mem::take(&mut self.master.peak))
    }

    /// The master's peak (linear).
    pub fn master_level(&self) -> f32 {
        lock(&self.router).level(MASTER_OUT).unwrap_or(0.0)
    }

    /// Plays recorded strips from timeline frame `from`.
    pub fn play_from(&mut self, from: u64) {
        self.transport.from.store(from, Ordering::Release);
        self.transport.generation.fetch_add(1, Ordering::AcqRel);
        self.transport.playing.store(true, Ordering::Release);
        self.played_at = Some((lock(&self.router).frames(), from));
    }

    /// Stops recorded strips where they are.
    pub fn stop(&mut self) {
        let at = self.position();
        self.transport.playing.store(false, Ordering::Release);
        self.transport.from.store(at, Ordering::Release);
        self.transport.generation.fetch_add(1, Ordering::AcqRel);
        self.played_at = None;
    }

    /// Whether recorded strips play.
    pub fn playing(&self) -> bool {
        self.played_at.is_some()
    }

    /// The timeline position, frames (about a block ahead of what is heard).
    pub fn position(&self) -> u64 {
        match self.played_at {
            Some((at, from)) => from + lock(&self.router).frames().saturating_sub(at),
            None => self.transport.from.load(Ordering::Acquire),
        }
    }

    /// Starts recording the master and every stem, all from the same block.
    pub fn record(&mut self) {
        self.pump();
        let from = self.master.total;
        self.master.keep_from(from);
        for s in self.strips.values_mut() {
            s.log.keep_from(from.saturating_sub(s.behind));
        }
        self.recording = true;
    }

    /// Whether it records.
    pub fn recording(&self) -> bool {
        self.recording
    }

    /// Stops recording and returns the take. Stems are cut or padded to the master's length.
    pub fn stop_recording(&mut self) -> Option<Take> {
        if !self.recording {
            return None;
        }
        self.pump();
        self.recording = false;
        let master = self.master.keep.take().unwrap_or_default();
        let stems = self
            .strips
            .iter_mut()
            .map(|(id, s)| {
                let mut v = s.log.keep.take().unwrap_or_default();
                v.resize(master.len(), 0.0);
                (id.clone(), v)
            })
            .collect();
        Some(Take { sample_rate: self.config.sample_rate, master, stems })
    }

    /// Moves what the taps hold into the take (or into a short history when not recording). Call at least every second.
    pub fn pump(&mut self) {
        let history = self.config.sample_rate as usize * 2;
        // the master first: a stem drained after it is never behind it, so the largest difference is the true one
        self.master.drain(&mut self.scratch, history);
        for s in self.strips.values_mut() {
            s.log.drain(&mut self.scratch, history);
            if s.log.total > 0 {
                s.behind = s.behind.max(self.master.total.saturating_sub(s.log.total));
            }
        }
    }
}
