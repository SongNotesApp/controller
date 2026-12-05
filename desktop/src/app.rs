//! The GPUI view: a chromeless window with a title bar, a toolbar (record, export, the format list, undo), the patch bay
//! (sources, inputs, connections) and the mixer strips (a typed gain, − and +, a fader slider, mute and solo). It draws a [`DeskView`] and sends [`Action`]s; the rules are in
//! `controller_core::desk`.

use crate::audio::Audio;
use crate::caret::{caret_text, chord, index_at};
use controller_core::ExportFormat;
use controller_core::StripKind;
use controller_core::desk::{Action, Desk, DeskView, FADER_STOPS, PortRow, fader_stop_db, fader_stop_of};
use gpui::{
    App, Context, CursorStyle, Div, FocusHandle, Focusable, Image, ImageFormat, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, SharedString, Stateful, Styled, Window, anchored, deferred, div, img, point, prelude::*, px,
    rgb,
};
use songnotes_theme::edit::Caret;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// The logo slot (`branding/icon.svg` at the repo root), drawn at the start of the title bar. See `branding/README.md`.
fn logo() -> Arc<Image> {
    static LOGO: LazyLock<Arc<Image>> =
        LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Svg, include_bytes!("../../branding/icon.svg").to_vec())));
    LOGO.clone()
}

const BAR: f32 = 32.0;
// The colours are the shared SongNotes theme tokens (vendor/songnotes-theme), named here for what they do in this window.
use songnotes_theme as theme;
const BG: u32 = theme::INK;
const BAR_BG: u32 = theme::BAR;
const PANEL: u32 = theme::PANEL;
const BUTTON: u32 = theme::SURFACE;
const HOVER: u32 = theme::SURFACE_HI;
const TEXT: u32 = theme::TEXT;
const DIM: u32 = theme::TEXT_DIM;
const PICKED: u32 = theme::LIT;
const ON: u32 = theme::ACCENT_ON;
const MUTE: u32 = theme::WARN;
const REC: u32 = theme::REC;
const METER: u32 = theme::JADE;
const LIVE: u32 = theme::JADE;
const WAIT: u32 = theme::WARN;
const FIELD: u32 = theme::FIELD;
const FOCUS: u32 = theme::PLAYHEAD;

/// Whether the session runs under a tiling window manager (only close is drawn then; the manager owns size and place).
pub fn tiling_detected(get: impl Fn(&str) -> Option<String>) -> bool {
    const TILING: [&str; 11] = ["hyprland", "sway", "i3", "bspwm", "niri", "river", "awesome", "dwm", "qtile", "xmonad", "herbstluftwm"];
    let desktop = get("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    TILING.iter().any(|t| desktop.split(':').any(|d| d == *t))
        || ["HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "I3SOCK", "NIRI_SOCKET"].iter().any(|v| get(v).is_some())
}

/// A peak as a meter fill, 0 to 1 over −60 to 0 dBFS.
fn meter(level: f32) -> f32 {
    if level <= 0.0 { 0.0 } else { ((20.0 * level.log10() + 60.0) / 60.0).clamp(0.0, 1.0) }
}

pub struct ControllerView {
    desk: Desk<String, String>,
    _audio: Audio,
    status: String,
    tiling: bool,
    log: bool,
    exit_after: Option<u64>,
    focus: FocusHandle,
    bar_pressed: bool,
    said: Option<String>,
    /// The format list is open.
    formats_open: bool,
    /// Where the open gain field's text was last laid out (for a click that places the caret).
    field_bounds: gpui::Bounds<gpui::Pixels>,
}

impl Focusable for ControllerView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ControllerView {
    pub fn new(
        desk: Desk<String, String>,
        audio: Audio,
        status: String,
        tiling: bool,
        log: bool,
        exit_after: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Self {
        ControllerView {
            desk,
            _audio: audio,
            status,
            tiling,
            log,
            exit_after,
            focus: cx.focus_handle(),
            bar_pressed: false,
            said: None,
            formats_open: false,
            field_bounds: Default::default(),
        }
    }

    /// Ticks the desk and redraws about thirty times a second.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        crate::x11_chromeless::apply();
        let began = Instant::now();
        cx.spawn(async move |this, cx| {
            let mut n = 0u32;
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                n = n.wrapping_add(1);
                let quit = this
                    .update(cx, |this, cx| {
                        if n <= 3 {
                            crate::x11_chromeless::apply();
                        }
                        this.desk.tick();
                        cx.notify();
                        this.exit_after.is_some_and(|ms| began.elapsed() >= Duration::from_millis(ms))
                    })
                    .unwrap_or(true);
                if quit {
                    cx.update(|cx| cx.quit());
                    break;
                }
            }
        })
        .detach();
    }

    fn act(&mut self, a: Action) {
        self.desk.act(a);
    }

    // ---- small parts -------------------------------------------------------------------------------------------------------

    fn button(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        color: Option<u32>,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self) + 'static,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .px_2()
            .py(px(3.0))
            .rounded_md()
            .text_sm()
            .bg(rgb(color.unwrap_or(BUTTON)))
            .text_color(rgb(color.map_or(TEXT, theme::text_on)))
            .hover(|s| s.opacity(0.85))
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    act(this);
                    cx.notify();
                }),
            )
            .child(label.into())
    }

    fn control(&self, label: &'static str, cx: &mut Context<Self>, act: fn(&mut Window, &mut App)) -> impl IntoElement {
        div()
            .id(label)
            .w(px(40.0))
            .h(px(BAR))
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(TEXT))
            .hover(|s| s.bg(rgb(HOVER)))
            .cursor(CursorStyle::PointingHand)
            .window_control_area(match label {
                "–" => gpui::WindowControlArea::Min,
                "□" => gpui::WindowControlArea::Max,
                _ => gpui::WindowControlArea::Close,
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    act(window, cx);
                }),
            )
            .child(label)
    }

    /// The title bar buttons, as (before the logo, after the title): the traditional order on macOS (close, minimize, maximize, at the
    /// left), minimize, maximize and close at the right elsewhere.
    fn window_buttons(&self, minimize: bool, maximize: bool, close: bool, cx: &mut Context<Self>) -> (Vec<gpui::AnyElement>, Vec<gpui::AnyElement>) {
        let mut v: Vec<gpui::AnyElement> = vec![];
        if cfg!(target_os = "macos") {
            if close {
                v.push(self.control("×", cx, |_, cx| cx.quit()).into_any_element());
            }
            if minimize {
                v.push(self.control("–", cx, |w, _| w.minimize_window()).into_any_element());
            }
            if maximize {
                v.push(self.control("□", cx, |w, _| w.zoom_window()).into_any_element());
            }
            (v, vec![])
        } else {
            if minimize {
                v.push(self.control("–", cx, |w, _| w.minimize_window()).into_any_element());
            }
            if maximize {
                v.push(self.control("□", cx, |w, _| w.zoom_window()).into_any_element());
            }
            if close {
                v.push(self.control("×", cx, |_, cx| cx.quit()).into_any_element());
            }
            (vec![], v)
        }
    }

    fn panel(title: &str) -> Div {
        div().flex().flex_col().gap_1().p_2().rounded_md().bg(rgb(PANEL)).child(div().text_sm().text_color(rgb(DIM)).child(title.to_string()))
    }

    // ---- the sections ------------------------------------------------------------------------------------------------------

    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut bar = div()
            .id("bar")
            .window_control_area(gpui::WindowControlArea::Drag)
            .w_full()
            .h(px(BAR))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .bg(rgb(BAR_BG))
            // the move starts on the first drag motion (see the root), not on the press, so a double click still arrives on X11
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, _| {
                    if ev.click_count == 2 {
                        this.bar_pressed = false;
                        window.zoom_window();
                    } else {
                        this.bar_pressed = true;
                    }
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.bar_pressed = false));
        let (lead, trail) = self.window_buttons(!self.tiling, !self.tiling, true, cx);
        bar = bar.children(lead);
        let bar = bar
            .child(img(logo()).flex_none().ml(px(8.0)).size(px(18.0)))
            .child(div().flex_none().pl(px(8.0)).text_color(rgb(DIM)).child("SongNotes controller"))
            .child(version_label())
            .child(div().flex_1());
        bar.children(trail)
    }

    fn toolbar(&self, v: &DeskView, cx: &mut Context<Self>) -> impl IntoElement {
        let rec = match v.recording {
            Some(s) => format!("● Stop  {s:.1} s"),
            None => "● Record".to_string(),
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .child(self.button("rec", rec, v.recording.map(|_| REC), cx, |this| this.act(Action::Record)))
            .child(self.button("export", "Export", if v.has_take { Some(ON) } else { None }, cx, |this| this.act(Action::Export)))
            .child(self.formats(v, cx))
            .child(self.button("undo", "Undo", None, cx, |this| this.act(Action::Undo)))
            .child(div().flex_1().text_sm().text_color(rgb(DIM)).child(v.message.clone().unwrap_or_default()))
    }

    /// The export format as a list: the button shows the current one and opens the list under it.
    fn formats(&self, v: &DeskView, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d =
            div().flex().flex_col().child(self.button("format", format!("{} ▾", v.format.label()), self.formats_open.then_some(ON), cx, |this| {
                this.act(Action::CancelTyping);
                this.formats_open = !this.formats_open;
            }));
        if self.formats_open {
            let mut list =
                div().flex().flex_col().min_w(px(72.0)).p_1().gap(px(2.0)).rounded_md().bg(rgb(BAR_BG)).border_1().border_color(rgb(BUTTON));
            for (i, f) in ExportFormat::ALL.into_iter().enumerate() {
                list = list.child(self.button(("format-item", i), f.label(), (f == v.format).then_some(ON), cx, move |this| {
                    this.formats_open = false;
                    this.act(Action::SetFormat(f));
                }));
            }
            d = d.child(deferred(anchored().offset(point(px(0.0), px(26.0))).snap_to_window().child(list)).with_priority(1));
        }
        d
    }

    /// A strip's gain: click to type decibels (Enter applies, Escape or a click elsewhere cancels).
    fn gain_field(&self, id: &str, db: f32, typing: Option<&str>, caret: Caret, cx: &mut Context<Self>) -> impl IntoElement {
        let strip = id.to_string();
        let text: gpui::AnyElement = match typing {
            Some(t) => div()
                .flex()
                .flex_row()
                .child(caret_text(t, caret, cx, |this: &mut Self, b| this.field_bounds = b))
                .child(div().child(" dB"))
                .into_any_element(),
            None => div().child(format!("{:+.1} dB", db)).into_any_element(),
        };
        let open = typing.map(str::to_string);
        let mut f = div()
            .id(SharedString::from(format!("gain-{id}")))
            .px_1()
            .rounded_md()
            .text_sm()
            .text_color(rgb(TEXT))
            .cursor(CursorStyle::IBeam)
            .child(text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.formats_open = false;
                    match &open {
                        Some(t) => this.act(Action::TypingCaret(index_at(t, ev.position.x, this.field_bounds, window), ev.modifiers.shift)),
                        None => this.act(Action::BeginTyping(strip.clone())),
                    }
                    cx.notify();
                }),
            );
        if typing.is_some() {
            f = f.bg(rgb(FIELD)).border_1().border_color(rgb(FOCUS));
        }
        f
    }

    /// A strip's fader as a slider: click or drag along its stops (every 3 dB).
    fn fader(&self, id: &str, db: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let at = fader_stop_of(db);
        let mut track = div().flex().flex_row().items_center().w(px(FADER_STOPS as f32 * 3.5)).h(px(16.0));
        for k in 0..FADER_STOPS {
            let (a, b) = (id.to_string(), id.to_string());
            track = track.child(
                div()
                    .id(SharedString::from(format!("fader-{id}-{k}")))
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .child(div().w_full().h(px(if k == at { 14.0 } else { 6.0 })).bg(rgb(if k <= at { ON } else { BUTTON })))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.act(Action::SetGain(a.clone(), fader_stop_db(k)));
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                        if ev.pressed_button == Some(MouseButton::Left) {
                            this.act(Action::SetGain(b.clone(), fader_stop_db(k)));
                            cx.notify();
                        }
                    })),
            );
        }
        track
    }

    fn port(&self, p: &PortRow, cx: &mut Context<Self>) -> impl IntoElement {
        let id = p.id.clone();
        let label = if p.connections > 0 { format!("{}  ·{}", p.label, p.connections) } else { p.label.clone() };
        self.button(SharedString::from(format!("port-{}", p.id.as_str())), label, p.picked.then_some(PICKED), cx, move |this| {
            this.act(Action::Pick(id.clone()))
        })
    }

    fn patchbay(&self, v: &DeskView, cx: &mut Context<Self>) -> impl IntoElement {
        let mut sources = Self::panel("Sources");
        for p in &v.sources {
            sources = sources.child(self.port(p, cx));
        }
        let mut inputs = Self::panel("Inputs");
        for p in &v.inputs {
            inputs = inputs.child(self.port(p, cx));
        }
        let mut conns = Self::panel("Connections");
        if v.connections.is_empty() {
            conns = conns.child(div().text_sm().text_color(rgb(DIM)).child("Pick a source and an input to connect them"));
        }
        for c in &v.connections {
            let id = c.id.clone();
            let (text, color) = match &c.link {
                Some(l) => (l.text(), if matches!(l.state, weirdnet_streaming::remote::LinkState::Live) { LIVE } else { WAIT }),
                None => ("local".to_string(), DIM),
            };
            conns =
                conns.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(rgb(TEXT)).child(c.label.clone()))
                        .child(div().flex_1().text_xs().text_color(rgb(color)).child(text))
                        .child(self.button(SharedString::from(format!("x-{}", c.id.0)), "×", None, cx, move |this| {
                            this.act(Action::Disconnect(id.clone()))
                        })),
                );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(460.0))
            .flex_none()
            .child(div().flex().flex_row().gap_2().child(sources.flex_1()).child(inputs.flex_1()))
            .child(conns)
    }

    fn meter_bar(level: f32) -> impl IntoElement {
        const H: f32 = 160.0;
        div()
            .relative()
            .w(px(10.0))
            .h(px(H))
            .flex_none()
            .rounded_sm()
            .bg(rgb(BUTTON))
            .child(div().absolute().bottom_0().left_0().w(px(10.0)).h(px(H * meter(level))).rounded_sm().bg(rgb(METER)))
    }

    fn strips(&self, v: &DeskView, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div().flex().flex_row().gap_2().items_start();
        for s in &v.strips {
            let kind = match s.kind {
                StripKind::Live => "live",
                StripKind::Recorded { .. } => "recorded",
            };
            let (a, b, c, d, e) = (s.id.clone(), s.id.clone(), s.id.clone(), s.id.clone(), s.id.clone());
            row = row.child(
                Self::panel(&s.id)
                    .w(px(96.0))
                    .items_center()
                    .child(div().text_xs().text_color(rgb(DIM)).child(kind))
                    .child(Self::meter_bar(s.level))
                    .child(self.gain_field(&s.id, s.gain_db, v.typing.as_ref().filter(|(t, _)| *t == s.id).map(|(_, x)| x.as_str()), v.caret, cx))
                    .child(self.fader(&s.id, s.gain_db, cx))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .child(self.button(SharedString::from(format!("dn-{}", s.id)), "−", None, cx, move |this| {
                                this.act(Action::Nudge(a.clone(), -1.0))
                            }))
                            .child(self.button(SharedString::from(format!("up-{}", s.id)), "+", None, cx, move |this| {
                                this.act(Action::Nudge(b.clone(), 1.0))
                            })),
                    )
                    .child(self.button(SharedString::from(format!("zero-{}", s.id)), "0 dB", None, cx, move |this| {
                        this.act(Action::SetGain(e.clone(), 0.0))
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .child(self.button(SharedString::from(format!("m-{}", s.id)), "M", s.muted.then_some(MUTE), cx, move |this| {
                                this.act(Action::Mute(c.clone()))
                            }))
                            .child(self.button(SharedString::from(format!("s-{}", s.id)), "S", s.solo.then_some(ON), cx, move |this| {
                                this.act(Action::Solo(d.clone()))
                            })),
                    ),
            );
        }
        row.child(Self::panel("master").w(px(96.0)).items_center().child(Self::meter_bar(v.master_level)))
    }
}

impl Render for ControllerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let v = self.desk.view();
        if self.log && v.message != self.said {
            if let Some(m) = &v.message {
                println!("message: {m}");
            }
            self.said = v.message.clone();
        }
        div()
            .id("root")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, _| {
                if this.bar_pressed && ev.pressed_button == Some(MouseButton::Left) {
                    this.bar_pressed = false;
                    window.start_window_move();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.bar_pressed = false))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.formats_open = false;
                    this.act(Action::CancelTyping);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let k = &ev.keystroke;
                let m = &k.modifiers;
                let ctrl = m.control || m.platform;
                // a typed character as itself ("+" is shift and "="), a named key by its name; Ctrl or Cmd with it, a chord
                let key = chord(&k.key, k.key_char.as_deref(), ctrl, m.shift, m.alt);
                let view = this.desk.view();
                if let Some((_, text)) = view.typing.as_ref() {
                    match (ctrl, k.key.as_str()) {
                        (true, "c" | "x") => {
                            if let Some(sel) = view.caret.selection(text) {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(sel));
                                if k.key == "x" {
                                    this.act(Action::TypingKey("delete".into()));
                                }
                            }
                        }
                        (true, "v") => {
                            if let Some(pasted) = cx.read_from_clipboard().and_then(|c| c.text()) {
                                this.act(Action::TypingPaste(pasted));
                            }
                        }
                        _ => this.act(Action::TypingKey(key)),
                    }
                } else if key == "escape" {
                    this.formats_open = false;
                }
                cx.notify();
            }))
            .child(self.title_bar(cx))
            .child(self.toolbar(&v, cx))
            .child(
                div().id("main").flex_1().flex().flex_row().gap_2().p_2().overflow_y_scroll().child(self.patchbay(&v, cx)).child(self.strips(&v, cx)),
            )
            .child(div().px_2().py_1().text_xs().text_color(rgb(DIM)).bg(rgb(BAR_BG)).child(self.status.clone()))
    }
}

/// The small version text by the title, with the About tooltip (see `version`).
fn version_label() -> impl IntoElement {
    div()
        .id("version")
        .flex_none()
        .pl(px(8.0))
        .pr(px(12.0))
        .text_xs()
        .text_color(rgb(DIM))
        .child(crate::version::LABEL)
        .tooltip(|_, cx| cx.new(|_| Tip(format!("About: SongNotes controller {}", crate::version::ABOUT).into())).into())
}

/// A tooltip in the theme's colours.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(BAR_BG))
            .border_1()
            .border_color(rgb(theme::LINE))
            .text_xs()
            .text_color(rgb(TEXT))
            .child(self.0.clone())
    }
}
