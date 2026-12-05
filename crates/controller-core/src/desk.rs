//! The desk: what the controller window shows and what its clicks do, with no window. The GPUI shell draws a [`DeskView`]
//! and sends [`Action`]s; every rule is here and tested here.
//!
//! The patch bay is two columns: sources (outputs) and inputs. Pick one, then one of the other kind, and they are connected;
//! picking the same one again lets go. Each connection lists its link's state and delay. Strips have a fader (nudged in
//! decibels, slid along its stops, or typed), mute and solo; the master has a level. The export format is picked from a list. Record takes the master and every stem; Export writes the last take.
use crate::export::ExportFormat;
use crate::mixer::{MASTER_OUT, StripInfo, Take};
use crate::session::Controller;
use songnotes_theme::edit::{self, Caret, Outcome, Rules};
use std::path::{Path, PathBuf};
use std::time::Instant;
use weirdnet_audio_route::{ConnectionId, Direction, PortId};
use weirdnet_media::ffmpeg::Exec;
use weirdnet_net::Message;
use weirdnet_streaming::remote::{LinkReport, LinkState};

/// The faders' range, decibels.
pub const FADER_MIN_DB: f32 = -60.0;
/// The faders' top, decibels.
pub const FADER_MAX_DB: f32 = 6.0;

/// The fader's slider stops: every 3 dB from the bottom to the top (0 dB is a stop).
pub const FADER_STOPS: usize = ((FADER_MAX_DB - FADER_MIN_DB) / 3.0) as usize + 1;

/// The fader value at slider stop `k` (0 is the bottom).
pub fn fader_stop_db(k: usize) -> f32 {
    (FADER_MIN_DB + 3.0 * k as f32).min(FADER_MAX_DB)
}

/// The slider stop nearest `db`.
pub fn fader_stop_of(db: f32) -> usize {
    (((db.clamp(FADER_MIN_DB, FADER_MAX_DB) - FADER_MIN_DB) / 3.0).round() as usize).min(FADER_STOPS - 1)
}

/// The longest typed gain ("-59.75").
/// What the gain field takes: a signed number.
const GAIN_RULES: Rules = Rules::number(7, true);

/// A remote link as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkRow {
    /// Waiting, live or denied.
    pub state: LinkState,
    /// The whole delay through it, milliseconds.
    pub delay_ms: Option<f64>,
    /// The network part, milliseconds.
    pub transit_ms: Option<f64>,
    /// Whether it holds the session's alignment (`None` when alignment is off).
    pub aligned: Option<bool>,
}

impl LinkRow {
    fn of(r: &LinkReport, rate: u32) -> LinkRow {
        LinkRow {
            state: r.state.clone(),
            delay_ms: r.delay_frames.map(|d| f64::from(d) * 1000.0 / f64::from(rate)),
            transit_ms: r.transit_ms,
            aligned: r.aligned,
        }
    }

    /// One line for the window: "live · 80.1 ms (net 3.2) · aligned", or "denied (why)".
    pub fn text(&self) -> String {
        let mut s = match &self.state {
            LinkState::Waiting(_) => "waiting".to_string(),
            LinkState::Live => "live".to_string(),
            LinkState::Denied(why) => format!("denied ({why})"),
        };
        if let Some(d) = self.delay_ms {
            s.push_str(&format!(" · {d:.1} ms"));
            if let Some(t) = self.transit_ms {
                s.push_str(&format!(" (net {t:.1})"));
            }
        }
        match self.aligned {
            Some(true) => s.push_str(" · aligned"),
            Some(false) => s.push_str(" · not aligned"),
            None => {}
        }
        s
    }
}

/// A port in one of the patch bay's columns.
#[derive(Clone, Debug, PartialEq)]
pub struct PortRow {
    /// Its id.
    pub id: PortId,
    /// What to call it.
    pub label: String,
    /// Picked, waiting for the other end.
    pub picked: bool,
    /// How many connections it has.
    pub connections: usize,
}

/// A connection.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionRow {
    /// Its id.
    pub id: ConnectionId,
    /// "dm/out → ctl/dm".
    pub label: String,
    /// Its link, when it crosses to another node.
    pub link: Option<LinkRow>,
}

/// Everything the window draws.
#[derive(Clone, Debug, PartialEq)]
pub struct DeskView {
    /// Outputs: other nodes' ports and the master.
    pub sources: Vec<PortRow>,
    /// Inputs: the strips' inputs and other nodes' inputs.
    pub inputs: Vec<PortRow>,
    /// The connections.
    pub connections: Vec<ConnectionRow>,
    /// The strips; each level is its peak held and falling (see [`METER_FALL_DB_PER_S`]).
    pub strips: Vec<StripInfo>,
    /// The master's peak (linear), held the same way.
    pub master_level: f32,
    /// Seconds recorded so far while recording.
    pub recording: Option<f64>,
    /// Whether there is a take to export.
    pub has_take: bool,
    /// The export format.
    pub format: ExportFormat,
    /// The last message (an error or what happened).
    pub message: Option<String>,
    /// The strip whose gain is being typed, and the text so far.
    pub typing: Option<(String, String)>,
    /// The caret in the typed text and the other end of the selection (see `songnotes_theme::edit`).
    pub caret: Caret,
}

/// What a click asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Picks a port (see the module docs).
    Pick(PortId),
    /// Removes a connection.
    Disconnect(ConnectionId),
    /// Moves a strip's fader by decibels.
    Nudge(String, f32),
    /// Sets a strip's fader, decibels.
    SetGain(String, f32),
    /// Mutes or unmutes a strip.
    Mute(String),
    /// Solos or unsolos a strip.
    Solo(String),
    /// Starts recording, or stops and keeps the take.
    Record,
    /// Writes the last take.
    Export,
    /// The next export format.
    NextFormat,
    /// Picks the export format from the list.
    SetFormat(ExportFormat),
    /// Opens a strip's gain for typing (holding its value now).
    BeginTyping(String),
    /// A key while the gain is being typed, as a chord (`"shift+left"`, `"ctrl+a"`): digits, one point and a leading minus or plus
    /// type at the caret; the arrows, "home", "end", "backspace" and "delete" move and remove as in any field; "enter" applies and
    /// "escape" cancels; anything else is ignored.
    TypingKey(String),
    /// Puts the caret at a character of the typed gain (a click); true keeps the selection's other end (a Shift-click).
    TypingCaret(usize, bool),
    /// Types pasted text into the gain at the caret.
    TypingPaste(String),
    /// Leaves the typed gain unchanged.
    CancelTyping,
    /// Sets a strip's gain from a whole text, decibels (held to the fader's range, with a message saying so).
    TypeGain(String, String),
    /// Undoes the last patch bay edit.
    Undo,
}

/// The controller's window state.
pub struct Desk<Q: Message, R: Message> {
    /// The controller.
    pub ctl: Controller<Q, R>,
    picked: Option<PortId>,
    take: Option<Take>,
    takes: u32,
    since: Option<Instant>,
    format: ExportFormat,
    out: PathBuf,
    exec: Option<Box<dyn Exec>>,
    message: Option<String>,
    typing: Option<(String, String)>,
    caret: Caret,
    // meters: the peak, held and falling at METER_FALL_DB_PER_S
    held: std::collections::BTreeMap<String, f32>,
    master_held: f32,
    ticked: Option<Instant>,
}

/// How fast a meter falls after a peak, decibels a second.
pub const METER_FALL_DB_PER_S: f32 = 20.0;

fn label(id: &PortId) -> String {
    if id.as_str() == MASTER_OUT { "master".to_string() } else { id.as_str().to_string() }
}

impl<Q: Message, R: Message> Desk<Q, R> {
    /// A desk on `ctl` that exports into `out` (each take in its own folder), through `exec` for the compressed formats.
    pub fn new(ctl: Controller<Q, R>, out: PathBuf, exec: Option<Box<dyn Exec>>) -> Self {
        Desk {
            ctl,
            picked: None,
            take: None,
            takes: 0,
            since: None,
            format: ExportFormat::Wav,
            out,
            exec,
            message: None,
            typing: None,
            caret: Caret::default(),
            held: Default::default(),
            master_held: 0.0,
            ticked: None,
        }
    }

    /// Sets the message line.
    pub fn say(&mut self, m: impl Into<String>) {
        self.message = Some(m.into());
    }

    /// Moves recorded audio along and the meters; call it often (every few tens of milliseconds).
    pub fn tick(&mut self) {
        let (peaks, master) = self.ctl.mixer.meters();
        let now = Instant::now();
        let dt = self.ticked.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        self.ticked = Some(now);
        let fall = 10f32.powf(-METER_FALL_DB_PER_S * dt / 20.0);
        self.held.retain(|id, _| peaks.contains_key(id));
        for (id, p) in peaks {
            let h = self.held.entry(id).or_insert(0.0);
            *h = p.max(*h * fall);
        }
        self.master_held = master.max(self.master_held * fall);
    }

    /// What to draw.
    pub fn view(&self) -> DeskView {
        let g = self.ctl.patchbay.graph();
        let links = self.ctl.links();
        let rate = self.ctl.mixer.config().sample_rate;
        let count = |id: &PortId| g.connections().filter(|c| &c.from == id || &c.to == id).count();
        let row = |id: &PortId| PortRow { id: id.clone(), label: label(id), picked: self.picked.as_ref() == Some(id), connections: count(id) };
        // sorted by id, the master last
        let column = |d: Direction| {
            let mut v: Vec<PortRow> = g.ports().filter(|p| p.dir == d).map(|p| row(&p.id)).collect();
            v.sort_by_key(|r| (r.id.as_str() == MASTER_OUT, r.id.as_str().to_string()));
            v
        };
        let (sources, inputs) = (column(Direction::Out), column(Direction::In));
        let connections = g
            .connections()
            .map(|c| ConnectionRow {
                id: c.id.clone(),
                label: format!("{} → {}", label(&c.from), label(&c.to)),
                link: links.iter().find(|l| l.connection == c.id).map(|l| LinkRow::of(l, rate)),
            })
            .collect();
        DeskView {
            sources,
            inputs,
            connections,
            strips: self
                .ctl
                .mixer
                .strips()
                .into_iter()
                .map(|s| StripInfo { level: self.held.get(&s.id).map_or(s.level, |h| h.max(s.level)), ..s })
                .collect(),
            master_level: self.ctl.mixer.master_level().max(self.master_held),
            recording: self.since.map(|s| s.elapsed().as_secs_f64()),
            has_take: self.take.is_some(),
            format: self.format,
            message: self.message.clone(),
            typing: self.typing.clone(),
            caret: self.caret,
        }
    }

    /// Does what a click asks. Errors go to the message line.
    pub fn act(&mut self, a: Action) {
        if let Err(e) = self.try_act(a) {
            self.message = Some(e);
        }
    }

    fn try_act(&mut self, a: Action) -> Result<(), String> {
        match a {
            Action::Pick(id) => self.pick(id)?,
            Action::Disconnect(id) => {
                self.ctl.disconnect(&id)?;
                self.message = Some("Disconnected".into());
            }
            Action::Nudge(id, db) => {
                let now = self.ctl.mixer.strips().into_iter().find(|s| s.id == id).ok_or("no such strip")?.gain_db;
                self.ctl.mixer.set_gain(&id, (now + db).clamp(FADER_MIN_DB, FADER_MAX_DB))?;
            }
            Action::SetGain(id, db) => self.ctl.mixer.set_gain(&id, db.clamp(FADER_MIN_DB, FADER_MAX_DB))?,
            Action::Mute(id) => {
                let s = self.ctl.mixer.strips().into_iter().find(|s| s.id == id).ok_or("no such strip")?;
                self.ctl.mixer.set_muted(&id, !s.muted)?;
            }
            Action::Solo(id) => {
                let s = self.ctl.mixer.strips().into_iter().find(|s| s.id == id).ok_or("no such strip")?;
                self.ctl.mixer.set_solo(&id, !s.solo)?;
            }
            Action::Record => {
                if self.ctl.mixer.recording() {
                    self.since = None;
                    let take = self.ctl.mixer.stop_recording().ok_or("not recording")?;
                    self.message = Some(format!("Recorded {:.1} s; Export writes it", take.seconds()));
                    self.take = Some(take);
                } else {
                    self.ctl.mixer.record();
                    self.since = Some(Instant::now());
                    self.message = Some("Recording".into());
                }
            }
            Action::Export => {
                let take = self.take.as_ref().ok_or("Nothing recorded yet")?;
                self.takes += 1;
                let dir = next_dir(&self.out, self.takes);
                let files = take.export(&dir, self.format, self.exec.as_deref())?;
                self.message = Some(format!("Wrote {} files to {}", files.len(), dir.display()));
            }
            Action::SetFormat(f) => {
                self.format = f;
                self.message = Some(format!("Exports are {} files", f.label()));
            }
            Action::BeginTyping(id) => {
                let now = self.ctl.mixer.strips().into_iter().find(|s| s.id == id).ok_or("no such strip")?.gain_db;
                let text = gain_text(now);
                self.caret = Caret::end_of(&text);
                self.typing = Some((id, text));
                self.message = Some("Type a gain in dB, Enter to apply, Escape to cancel".into());
            }
            Action::TypingKey(key) => self.typing_key(&key)?,
            Action::TypingCaret(at, extend) => {
                if let Some((_, text)) = &self.typing {
                    self.caret.set(text, at, extend);
                }
            }
            Action::TypingPaste(pasted) => {
                if let Some((_, text)) = self.typing.as_mut() {
                    self.caret.paste(text, &pasted, &GAIN_RULES);
                }
            }
            Action::CancelTyping => {
                if self.typing.take().is_some() {
                    self.message = Some("Gain unchanged".into());
                }
            }
            Action::TypeGain(id, text) => self.type_gain(&id, &text)?,
            Action::NextFormat => {
                self.format = match self.format {
                    ExportFormat::Wav => ExportFormat::Flac,
                    ExportFormat::Flac => ExportFormat::Mp3,
                    ExportFormat::Mp3 => ExportFormat::Opus,
                    ExportFormat::Opus => ExportFormat::Wav,
                };
            }
            Action::Undo => {
                self.picked = None;
                let done = self.ctl.undo()?;
                self.message = Some(if done { "Undone".into() } else { "Nothing to undo".into() });
            }
        }
        Ok(())
    }

    fn typing_key(&mut self, key: &str) -> Result<(), String> {
        let Some((id, text)) = self.typing.as_mut() else { return Ok(()) };
        match edit::key(text, &mut self.caret, key, &GAIN_RULES) {
            Outcome::Escape => {
                self.typing = None;
                self.message = Some("Gain unchanged".into());
            }
            Outcome::Enter => {
                let (id, text) = (id.clone(), text.clone());
                self.type_gain(&id, &text)?;
                self.typing = None;
            }
            Outcome::Edited | Outcome::Ignored => {}
        }
        Ok(())
    }

    /// Sets strip `id`'s gain from `text` in decibels. Text that is not a number is refused (an error, the field stays open).
    fn type_gain(&mut self, id: &str, text: &str) -> Result<(), String> {
        let t = text.trim().trim_end_matches("dB").trim();
        let db: f32 = t
            .parse()
            .ok()
            .filter(|v: &f32| v.is_finite())
            .ok_or_else(|| format!("'{}' is not a gain; type decibels from {FADER_MIN_DB} to {FADER_MAX_DB}, such as -6", text.trim()))?;
        let held = db.clamp(FADER_MIN_DB, FADER_MAX_DB);
        self.ctl.mixer.set_gain(id, held)?;
        self.message = Some(if held != db {
            format!("{id} limited to {} dB (allowed {FADER_MIN_DB} to {FADER_MAX_DB})", gain_text(held))
        } else {
            format!("{id} {} dB", gain_text(held))
        });
        Ok(())
    }

    fn pick(&mut self, id: PortId) -> Result<(), String> {
        let g = self.ctl.patchbay.graph();
        let dir = g.port(&id).ok_or("no such port")?.dir;
        let Some(prev) = self.picked.take() else {
            self.picked = Some(id);
            return Ok(());
        };
        if prev == id {
            return Ok(());
        }
        let prev_dir = g.port(&prev).ok_or("no such port")?.dir;
        if prev_dir == dir {
            self.picked = Some(id);
            return Ok(());
        }
        let (from, to) = if dir == Direction::In { (prev, id) } else { (id, prev) };
        self.ctl.connect(&from, &to)?;
        self.message = Some(format!("Connected {} → {}", label(&from), label(&to)));
        Ok(())
    }
}

/// A gain as the typed field shows it: "-6", "3.5" (to a hundredth, no trailing zeros).
pub fn gain_text(db: f32) -> String {
    let s = format!("{:.2}", (db * 100.0).round() / 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// `out/take-N`, the first N from `start` whose folder does not exist yet.
fn next_dir(out: &Path, start: u32) -> PathBuf {
    (start..).map(|n| out.join(format!("take-{n}"))).find(|d| !d.exists()).expect("a free folder")
}
