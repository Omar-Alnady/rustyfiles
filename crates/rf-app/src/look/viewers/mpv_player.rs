//! The video player he asked for: mpv, embedded (KMPlayer-like: seek, subtitles, speed, playlist).
//!
//! mpv draws into its own child window (`wid`), so the picture is mpv's and everything around it - the transport
//! row, the time, the speed and subtitle buttons - is drawn by us in the same window, above that child. The
//! wrapper lives in `rf-mpv`; when the library is not beside the program this viewer steps aside and the
//! program's own player opens the file instead (`viewers::all`).

use std::path::PathBuf;
use std::time::Duration;

use gpui::*;
use rf_mpv::{Mpv, Playlist, Watch, clock, speed_label, step_speed};
use rf_ui::tokens::icon;
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, v_flex};

use super::super::viewer::{Prepared, Probe, Viewer};
use crate::t;
use crate::theme::Palette;

/// The transport row's height: the child window stops above it.
const BAR_H: f32 = 46.0;
/// How often the player looks at mpv for a new position (mpv reports changes itself; this is the paint beat).
const TICK: Duration = Duration::from_millis(120);
/// How far the arrow keys jump.
const STEP: f64 = 5.0;

pub struct MpvPlayerViewer {
    view: Option<Entity<MpvView>>,
}

impl Default for MpvPlayerViewer {
    fn default() -> Self {
        Self { view: None }
    }
}

impl Viewer for MpvPlayerViewer {
    fn name(&self) -> &'static str {
        "mpv"
    }

    fn priority(&self) -> i32 {
        // above the program's own video viewer (-3), which stays for machines without libmpv
        -2
    }

    fn can_handle(&self, f: &Probe) -> bool {
        // (audio and video both: mpv plays music as well as films)
        const VIDEO: &[&str] = &["mp4", "mkv", "avi", "mov", "webm", "m4v", "wmv", "flv", "ts", "m2ts", "mpg", "mpeg", "ogv", "3gp"];
        // (music stays with the program's own player for now: its card, cover and lyrics beat a bare mpv)
        VIDEO.contains(&f.ext.as_str()) && Mpv::available()
    }

    fn prepare(&mut self, f: &Probe, cx: &mut App) -> Prepared {
        let path = f.path.clone();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.view = Some(cx.new(|cx| MpvView::new(path, cx)));
        let mut p = Prepared::new((960.0, 540.0), name);
        // the transport row is ours, so the window must not hide its title bar under the picture
        p.drag_by_body = false;
        p
    }

    fn render(&mut self, _window: &mut Window, _cx: &mut App) -> AnyElement {
        self.view.as_ref().map_or_else(|| div().into_any_element(), |v| v.clone().into_any_element())
    }

    fn on_key(&mut self, key: &str, _mods: &Modifiers, _window: &mut Window, cx: &mut App) -> bool {
        let Some(v) = self.view.clone() else { return false };
        v.update(cx, |v, cx| match key {
            "space" => v.toggle_pause(cx),
            "right" => v.seek_by(STEP, cx),
            "left" => v.seek_by(-STEP, cx),
            _ => return,
        });
        true
    }

    fn cleanup(&mut self) {
        self.view = None;
    }
}

/// One open file: the mpv client, the child window it draws in, and what the transport row shows.
pub struct MpvView {
    path: PathBuf,
    mpv: Option<Mpv>,
    child: Option<isize>,
    child_rect: [i32; 4],
    playlist: Playlist,
    time: f64,
    duration: f64,
    paused: bool,
    speed: f64,
    subtitles: SubtitleChoice,
    error: Option<String>,
    _tick: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SubtitleChoice {
    /// Let mpv pick a subtitle track for the file, as it does by itself.
    Auto,
    Off,
    /// The first subtitle track of the file, if it has one.
    First,
}

impl MpvView {
    fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut playlist = Playlist::new();
        playlist.push(path.clone());
        let mut me = Self {
            path,
            mpv: None,
            child: None,
            child_rect: [0, 0, 0, 0],
            playlist,
            time: 0.0,
            duration: 0.0,
            paused: false,
            speed: 1.0,
            subtitles: SubtitleChoice::Auto,
            error: None,
            _tick: None,
        };
        me.start(cx);
        me
    }

    /// Make the client once the child window exists: mpv needs somewhere to draw before it opens a file.
    fn start(&mut self, cx: &mut Context<Self>) {
        let tick = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(TICK).await;
            let alive = this.update(cx, |v, cx| {
                v.pump();
                cx.notify();
            });
            if alive.is_err() {
                break;
            }
        });
        self._tick = Some(tick);
    }

    /// Take what mpv has to say (position, duration, whether it is playing) and keep the row in step.
    fn pump(&mut self) {
        let Some(mpv) = &self.mpv else { return };
        while mpv.wait_event(0.0).is_some() {}
        self.time = mpv.get_double("time-pos").unwrap_or(self.time);
        self.duration = mpv.get_double("duration").unwrap_or(self.duration);
        self.paused = mpv.get_string("pause").map(|s| s == "yes").unwrap_or(self.paused);
        self.speed = mpv.get_double("speed").unwrap_or(self.speed);
    }

    /// The child window the picture lives in, made the first time the viewer is drawn.
    fn ensure_child(&mut self, window: &mut Window) -> Option<isize> {
        if let Some(c) = self.child {
            return Some(c);
        }
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(h) = HasWindowHandle::window_handle(window) else { return None };
        let RawWindowHandle::Win32(w) = h.as_raw() else { return None };
        let parent = w.hwnd.get();
        let (vw, vh) = {
            let s = window.viewport_size();
            (f32::from(s.width), f32::from(s.height))
        };
        let rect = [0, 0, vw.max(1.0) as i32, (vh - BAR_H).max(1.0) as i32];
        let child = rf_win::window::create_child(parent, rect)?;
        self.child = Some(child);
        self.child_rect = rect;
        match Mpv::new(child as u64) {
            Ok(mpv) => {
                let _ = mpv.watch(Watch::TimePos);
                let _ = mpv.watch(Watch::Duration);
                let _ = mpv.load(&self.path);
                self.mpv = Some(mpv);
            }
            Err(e) => self.error = Some(e),
        }
        Some(child)
    }

    fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if let Some(mpv) = &self.mpv {
            let _ = mpv.set_pause(!self.paused);
            self.paused = !self.paused;
        }
        cx.notify();
    }

    fn seek_by(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if let Some(mpv) = &self.mpv {
            let target = (self.time + seconds).clamp(0.0, self.duration.max(0.0));
            let _ = mpv.seek(target);
            self.time = target;
        }
        cx.notify();
    }

    fn seek_to_fraction(&mut self, fraction: f32, cx: &mut Context<Self>) {
        if let (Some(mpv), true) = (&self.mpv, self.duration > 0.0) {
            let target = (fraction as f64 * self.duration).clamp(0.0, self.duration);
            let _ = mpv.seek(target);
            self.time = target;
        }
        cx.notify();
    }

    fn cycle_speed(&mut self, up: bool, cx: &mut Context<Self>) {
        let next = step_speed(self.speed, up);
        if let Some(mpv) = &self.mpv {
            let _ = mpv.set_speed(next);
        }
        self.speed = next;
        cx.notify();
    }

    fn cycle_subtitles(&mut self, cx: &mut Context<Self>) {
        self.subtitles = match self.subtitles {
            SubtitleChoice::Auto => SubtitleChoice::Off,
            SubtitleChoice::Off => SubtitleChoice::First,
            SubtitleChoice::First => SubtitleChoice::Auto,
        };
        if let Some(mpv) = &self.mpv {
            let _ = match self.subtitles {
                SubtitleChoice::Auto => mpv.set_subtitle_track("auto"),
                SubtitleChoice::Off => mpv.set_subtitle_track("no"),
                SubtitleChoice::First => mpv.set_subtitle_track("1"),
            };
        }
        cx.notify();
    }

    fn next_file(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.playlist.next().cloned() {
            self.open(path, cx);
        }
    }

    fn prev_file(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.playlist.prev().cloned() {
            self.open(path, cx);
        }
    }

    fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(mpv) = &self.mpv {
            let _ = mpv.load(&path);
        }
        self.path = path;
        self.time = 0.0;
        self.duration = 0.0;
        cx.notify();
    }
}

impl Drop for MpvView {
    fn drop(&mut self) {
        // mpv is declared before `child`, so it is shut down first; the child window then goes with it. Without
        // this the preview's child would stay on screen as a black rectangle over the file list.
        if let Some(child) = self.child.take() {
            rf_win::window::destroy_child(child);
        }
    }
}

impl Render for MpvView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::dark();
        let child = self.ensure_child(window);
        if let Some(c) = child {
            let s = window.viewport_size();
            let rect = [0, 0, f32::from(s.width).max(1.0) as i32, (f32::from(s.height) - BAR_H).max(1.0) as i32];
            if rect != self.child_rect {
                rf_win::window::place_child(c, rect);
                self.child_rect = rect;
            }
        }
        let played = if self.duration > 0.0 { (self.time / self.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let row = h_flex()
            .id("mpv-row")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(BAR_H))
            .px_3()
            .gap_3()
            .items_center()
            .bg(p.bar_bg)
            .border_t_1()
            .border_color(p.divider)
            .child(
                div()
                    .id("mpv-play")
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .hover(|s| s.bg(p.hover))
                    .child(Icon::new(if self.paused { L::Play } else { L::Pause }).size(icon::MD).text_color(p.text))
                    .on_click(cx.listener(|v, _, _, cx| v.toggle_pause(cx))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(format!("{} / {}", clock(self.time), clock(self.duration))),
            )
            .child(
                div()
                    .id("mpv-speed")
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .hover(|s| s.bg(p.hover))
                    .text_xs()
                    .text_color(p.text)
                    .child(speed_label(self.speed))
                    .on_click(cx.listener(|v, _, _, cx| v.cycle_speed(true, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(|v, _, _, cx| v.cycle_speed(false, cx))),
            )
            .child(
                div()
                    .id("mpv-sub")
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .hover(|s| s.bg(p.hover))
                    .text_xs()
                    .text_color(if self.subtitles == SubtitleChoice::Off { p.text_tertiary } else { p.text })
                    .child("CC")
                    .on_click(cx.listener(|v, _, _, cx| v.cycle_subtitles(cx))),
            )
            .child(
                div()
                    .id("mpv-next")
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .hover(|s| s.bg(p.hover))
                    .child(Icon::new(L::SkipForward).size(icon::MD).text_color(p.text_secondary))
                    .on_click(cx.listener(|v, _, _, cx| v.next_file(cx))),
            );

        // the seek strip runs the whole width just above the row: a click's window x over the viewport width is
        // exactly where he pointed, with no nested element to measure
        let vw = f32::from(window.viewport_size().width).max(1.0);
        let seek = div()
            .id("mpv-seek")
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(BAR_H))
            .h(px(6.))
            .bg(p.divider)
            .relative()
            .child(div().absolute().left_0().top_0().bottom_0().w(relative(played)).bg(p.accent))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, ev: &MouseDownEvent, _, cx| {
                v.seek_to_fraction(f32::from(ev.position.x) / vw, cx);
            }));

        v_flex()
            .size_full()
            .relative()
            .bg(p.content_bg)
            .child(seek)
            .when_some(self.error.clone(), |d, e| {
                d.child(div().absolute().top(px(12.)).left(px(12.)).text_sm().text_color(p.danger).child(e))
            })
            .child(row)
    }
}
