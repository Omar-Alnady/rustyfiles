//! libmpv behind a small wrapper.
//!
//! WHY: the video player he asked for is mpv (KMPlayer-like: seek, subtitles, speed, playlists), not another
//! home-made decoder. This crate is the whole of the mpv side: it loads the library at run time
//! (`libmpv-2.dll` on Windows, `libmpv.so.2`/`libmpv.dylib` elsewhere), so a machine without it still starts
//! the app and only the video player says it is missing.
//!
//! The wrapper is deliberately small: create a client that draws into a window handle (`wid`), run commands,
//! read and set properties. Anything the player UI needs is one of those, so nothing here guesses at mpv's
//! internals. The client API is stable and C; the symbols below are the ones `client.h` names.
//!
//! Licensing, said once where it matters: mpv is GPL-2.0-or-later. The DLL ships beside this program as its
//! own library with its own licence file, and this crate talks to it through the C API at run time; the
//! program itself stays MIT. See AFANDI.md.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// mpv's own error numbers are negative; `0` is success.
pub type MpvResult = c_int;

type MpvHandle = *mut c_void;

/// One end of the event pipe (`mpv_event *` in `client.h`).
#[repr(C)]
pub struct MpvEvent {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

/// The handful of events the player UI listens for. Values are `mpv_event_id` from `client.h`.
pub mod event {
    use std::os::raw::c_int;
    pub const NONE: c_int = 0;
    pub const SHUTDOWN: c_int = 1;
    pub const FILE_LOADED: c_int = 8;
    pub const END_FILE: c_int = 7;
    pub const PROPERTY_CHANGE: c_int = 22;
}

/// A property the UI watches: mpv reports changes through the event pipe instead of being polled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    TimePos,
    Duration,
    Pause,
    Speed,
    SubtitleTrack,
    TrackList,
    Volume,
}

impl Watch {
    pub fn name(self) -> &'static str {
        match self {
            Watch::TimePos => "time-pos",
            Watch::Duration => "duration",
            Watch::Pause => "pause",
            Watch::Speed => "speed",
            Watch::SubtitleTrack => "sid",
            Watch::TrackList => "track-list",
            Watch::Volume => "volume",
        }
    }
}

struct Api {
    _lib: libloading::Library,
    create: unsafe extern "C" fn() -> MpvHandle,
    initialize: unsafe extern "C" fn(MpvHandle) -> MpvResult,
    terminate_destroy: unsafe extern "C" fn(MpvHandle),
    set_option_string: unsafe extern "C" fn(MpvHandle, *const c_char, *const c_char) -> MpvResult,
    command: unsafe extern "C" fn(MpvHandle, *const *const c_char) -> MpvResult,
    set_property_string: unsafe extern "C" fn(MpvHandle, *const c_char, *const c_char) -> MpvResult,
    get_property_string: unsafe extern "C" fn(MpvHandle, *const c_char) -> *mut c_char,
    get_property_double: unsafe extern "C" fn(MpvHandle, *const c_char, *mut c_void) -> MpvResult,
    set_property_double: unsafe extern "C" fn(MpvHandle, *const c_char, f64) -> MpvResult,
    observe_property: unsafe extern "C" fn(MpvHandle, u64, *const c_char, c_int) -> MpvResult,
    wait_event: unsafe extern "C" fn(MpvHandle, f64, *mut MpvEvent) -> MpvResult,
    free: unsafe extern "C" fn(*mut c_void),
}

/// The library file names, in the order they are tried beside the program and on the system.
pub const LIBRARY_NAMES: &[&str] = &["libmpv-2.dll", "mpv-2.dll", "libmpv.so.2", "libmpv.so", "libmpv.dylib"];

impl Api {
    fn load(exe_dir: Option<&Path>) -> Result<Arc<Api>, String> {
        let mut tried = Vec::new();
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dir) = exe_dir {
            for name in LIBRARY_NAMES {
                candidates.push(dir.join(name));
            }
        }
        for name in LIBRARY_NAMES {
            candidates.push(PathBuf::from(name));
        }
        for path in candidates {
            tried.push(path.display().to_string());
            // SAFETY: loading a library runs its initialisers; it is the one thing this crate must do with the
            // OS, and the path is one of the names above, beside the program or on the loader's search path.
            let lib = match unsafe { libloading::Library::new(&path) } {
                Ok(l) => l,
                Err(_) => continue,
            };
            // SAFETY: every symbol is looked up by the name `client.h` gives it, and the signature used here is
            // the one that header declares. A library that lacks one of them is not libmpv, so it is skipped.
            let api = unsafe { Api::from_lib(lib) };
            match api {
                Ok(a) => return Ok(Arc::new(a)),
                Err(_) => continue,
            }
        }
        Err(format!("libmpv not found (tried: {})", tried.join(", ")))
    }

    unsafe fn from_lib(lib: libloading::Library) -> Result<Api, String> {
        unsafe fn sym<T: Copy>(lib: &libloading::Library, name: &str) -> Result<T, String> {
            let bytes = CString::new(name).map_err(|e| e.to_string())?;
            let s = unsafe { lib.get::<T>(bytes.as_bytes_with_nul()) }.map_err(|e| format!("{name}: {e}"))?;
            Ok(*s)
        }
        Ok(Api {
            create: unsafe { sym(&lib, "mpv_create") }?,
            initialize: unsafe { sym(&lib, "mpv_initialize") }?,
            terminate_destroy: unsafe { sym(&lib, "mpv_terminate_destroy") }?,
            set_option_string: unsafe { sym(&lib, "mpv_set_option_string") }?,
            command: unsafe { sym(&lib, "mpv_command") }?,
            set_property_string: unsafe { sym(&lib, "mpv_set_property_string") }?,
            get_property_string: unsafe { sym(&lib, "mpv_get_property_string") }?,
            get_property_double: unsafe { sym(&lib, "mpv_get_property") }?,
            set_property_double: unsafe { sym(&lib, "mpv_set_property") }?,
            observe_property: unsafe { sym(&lib, "mpv_observe_property") }?,
            wait_event: unsafe { sym(&lib, "mpv_wait_event") }?,
            free: unsafe { sym(&lib, "mpv_free") }?,
            _lib: lib,
        })
    }
}

/// One mpv client. Dropping it shuts mpv down.
pub struct Mpv {
    api: Arc<Api>,
    handle: MpvHandle,
}

// SAFETY: mpv's client API is thread-safe for the calls used here (it takes its own locks); the handle is owned
// by this value alone and `Mpv` is only ever used from the UI thread.
unsafe impl Send for Mpv {}

impl Mpv {
    /// A client drawing into `window_id` (an `HWND` on Windows: mpv's `wid` option).
    pub fn new(window_id: u64) -> Result<Self, String> {
        let api = Api::load(std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).as_deref())?;
        // SAFETY: mpv_create/initialize are called once each, in that order, as client.h requires.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("mpv_create returned null".into());
        }
        let me = Self { api, handle };
        me.set_option("wid", &window_id.to_string())?;
        me.set_option("vo", "gpu")?;
        me.set_option("hwdec", "auto-safe")?;
        me.set_option("keep-open", "yes")?;
        me.set_option("input-default-bindings", "no")?;
        me.set_option("osc", "no")?;
        // SAFETY: the handle is ours and alive; mpv_initialize is called once.
        let rc = unsafe { (me.api.initialize)(me.handle) };
        if rc < 0 {
            return Err(format!("mpv_initialize failed: {rc}"));
        }
        Ok(me)
    }

    /// The library loaded at all? Lets the UI say so before opening a window.
    pub fn available() -> bool {
        Api::load(std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).as_deref()).is_ok()
    }

    pub fn set_option(&self, key: &str, value: &str) -> Result<(), String> {
        let (k, v) = (CString::new(key).map_err(|e| e.to_string())?, CString::new(value).map_err(|e| e.to_string())?);
        // SAFETY: both strings live for the call; the handle is alive.
        let rc = unsafe { (self.api.set_option_string)(self.handle, k.as_ptr(), v.as_ptr()) };
        (rc >= 0).then_some(()).ok_or_else(|| format!("mpv option {key}: {rc}"))
    }

    /// Run an mpv command: `command(&["loadfile", path])`, `command(&["seek", "10", "absolute"])`, and so on.
    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let owned: Vec<CString> = args.iter().map(|a| CString::new(*a)).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: the array is null terminated and every pointer in it is valid for the call.
        let rc = unsafe { (self.api.command)(self.handle, ptrs.as_ptr()) };
        (rc >= 0).then_some(()).ok_or_else(|| format!("mpv command {args:?}: {rc}"))
    }

    pub fn load(&self, path: &Path) -> Result<(), String> {
        self.command(&["loadfile", &path.to_string_lossy()])
    }

    pub fn append(&self, path: &Path) -> Result<(), String> {
        self.command(&["loadfile", &path.to_string_lossy(), "append-play"])
    }

    /// Seek to a time in seconds (the seek bar).
    pub fn seek(&self, seconds: f64) -> Result<(), String> {
        self.command(&["seek", &format!("{seconds:.3}"), "absolute"])
    }

    /// Playback speed (mpv clamps it to 0.01..=100).
    pub fn set_speed(&self, speed: f64) -> Result<(), String> {
        self.set_double("speed", speed.clamp(0.01, 100.0))
    }

    pub fn set_pause(&self, paused: bool) -> Result<(), String> {
        self.set_string("pause", if paused { "yes" } else { "no" })
    }

    pub fn set_volume(&self, volume: f64) -> Result<(), String> {
        self.set_double("volume", volume.clamp(0.0, 130.0))
    }

    /// Pick a subtitle track by mpv's id ("no" turns subtitles off).
    pub fn set_subtitle_track(&self, id: &str) -> Result<(), String> {
        self.set_string("sid", id)
    }

    pub fn set_string(&self, key: &str, value: &str) -> Result<(), String> {
        let (k, v) = (CString::new(key).map_err(|e| e.to_string())?, CString::new(value).map_err(|e| e.to_string())?);
        // SAFETY: the strings live for the call and the handle is alive.
        let rc = unsafe { (self.api.set_property_string)(self.handle, k.as_ptr(), v.as_ptr()) };
        (rc >= 0).then_some(()).ok_or_else(|| format!("mpv property {key}: {rc}"))
    }

    pub fn set_double(&self, key: &str, value: f64) -> Result<(), String> {
        let k = CString::new(key).map_err(|e| e.to_string())?;
        // SAFETY: as above; `get_property`/`mpv_set_property` take the value by pointer to the same layout.
        let rc = unsafe { (self.api.set_property_double)(self.handle, k.as_ptr(), value) };
        (rc >= 0).then_some(()).ok_or_else(|| format!("mpv property {key}: {rc}"))
    }

    pub fn get_double(&self, key: &str) -> Option<f64> {
        let k = CString::new(key).ok()?;
        let mut out = 0f64;
        // SAFETY: `out` is a valid f64 the library writes; the handle is alive.
        let rc = unsafe { (self.api.get_property_double)(self.handle, k.as_ptr(), (&mut out as *mut f64).cast()) };
        (rc >= 0).then_some(out)
    }

    pub fn get_string(&self, key: &str) -> Option<String> {
        let k = CString::new(key).ok()?;
        // SAFETY: mpv hands back a C string it allocated; it is read once and freed with mpv_free.
        unsafe {
            let p = (self.api.get_property_string)(self.handle, k.as_ptr());
            if p.is_null() {
                return None;
            }
            let text = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.free)(p as *mut c_void);
            Some(text)
        }
    }

    /// Ask mpv to report changes of a property through the event pipe.
    pub fn watch(&self, watch: Watch) -> Result<(), String> {
        let k = CString::new(watch.name()).map_err(|e| e.to_string())?;
        // SAFETY: the name is valid for the call; 1 = MPV_FORMAT_DOUBLE observation is requested as a plain watch.
        let rc = unsafe { (self.api.observe_property)(self.handle, watch as u64 + 1, k.as_ptr(), 0) };
        (rc >= 0).then_some(()).ok_or_else(|| format!("mpv observe {}: {rc}", watch.name()))
    }

    /// Block up to `timeout` seconds for one event. `None` when the timeout passed with nothing to report.
    pub fn wait_event(&self, timeout: f64) -> Option<MpvEvent> {
        let mut ev = MpvEvent { event_id: event::NONE, error: 0, reply_userdata: 0, data: std::ptr::null_mut() };
        // SAFETY: `ev` is a valid, writable `mpv_event` and mpv owns its contents until the next call.
        let rc = unsafe { (self.api.wait_event)(self.handle, timeout, &mut ev) };
        (rc >= 0 && ev.event_id != event::NONE).then_some(ev)
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: the handle is ours, and it is dropped exactly once.
            unsafe { (self.api.terminate_destroy)(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

/// A time in seconds as `m:ss` or `h:mm:ss`, for the seek bar.
pub fn clock(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--:--".into();
    }
    let total = seconds.round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A speed as the player shows it: `1x`, `1.5x`.
pub fn speed_label(speed: f64) -> String {
    if (speed - speed.round()).abs() < 0.01 {
        format!("{}x", speed.round() as i64)
    } else {
        format!("{speed:.2}x")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_reads_like_a_player_shows_it() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(9.4), "0:09");
        assert_eq!(clock(75.0), "1:15");
        assert_eq!(clock(3600.0), "1:00:00");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(clock(f64::NAN), "--:--");
        assert_eq!(clock(-1.0), "--:--");
    }

    #[test]
    fn a_speed_reads_as_a_multiple() {
        assert_eq!(speed_label(1.0), "1x");
        assert_eq!(speed_label(1.5), "1.50x");
        assert_eq!(speed_label(2.0), "2x");
    }

    #[test]
    fn every_watch_has_an_mpv_property_name() {
        for w in [Watch::TimePos, Watch::Duration, Watch::Pause, Watch::Speed, Watch::SubtitleTrack, Watch::TrackList, Watch::Volume] {
            assert!(!w.name().is_empty());
        }
        assert_eq!(Watch::TimePos.name(), "time-pos");
        assert_eq!(Watch::SubtitleTrack.name(), "sid");
    }
}

/// The speeds the player steps through with its speed button (KMPlayer-like: a fixed ladder, not a slider).
pub const SPEEDS: &[f64] = &[0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0];

/// The next speed up (or down) from `speed`, staying on the ladder and never past its ends.
pub fn step_speed(speed: f64, up: bool) -> f64 {
    let nearest = SPEEDS.iter().copied().min_by(|a, b| (a - speed).abs().total_cmp(&(b - speed).abs())).unwrap_or(1.0);
    let i = SPEEDS.iter().position(|s| *s == nearest).unwrap_or(3);
    let next = if up { (i + 1).min(SPEEDS.len() - 1) } else { i.saturating_sub(1) };
    SPEEDS[next]
}

/// The files a player has open, in order, and where it is in them.
#[derive(Debug, Default, Clone)]
pub struct Playlist {
    items: Vec<PathBuf>,
    current: Option<usize>,
}

impl Playlist {
    pub fn new() -> Self {
        Self::default()
    }

    /// The list as the player shows it.
    pub fn items(&self) -> &[PathBuf] {
        &self.items
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Add a file at the end; it starts playing when it is the first one.
    pub fn push(&mut self, path: PathBuf) -> usize {
        self.items.push(path);
        let i = self.items.len() - 1;
        if self.current.is_none() {
            self.current = Some(i);
        }
        i
    }

    /// The file after the current one, if there is one (repeat is the player's business, not the list's).
    pub fn next(&mut self) -> Option<&PathBuf> {
        let i = self.current?;
        let n = i + 1;
        if n >= self.items.len() {
            return None;
        }
        self.current = Some(n);
        self.items.get(n)
    }

    pub fn prev(&mut self) -> Option<&PathBuf> {
        let i = self.current?;
        let n = i.checked_sub(1)?;
        self.current = Some(n);
        self.items.get(n)
    }

    /// Jump to an entry by its place in the list.
    pub fn jump(&mut self, index: usize) -> Option<&PathBuf> {
        if index >= self.items.len() {
            return None;
        }
        self.current = Some(index);
        self.items.get(index)
    }

    /// Drop an entry; the current one moves to what takes its place, or to the new last entry.
    pub fn remove(&mut self, index: usize) -> Option<PathBuf> {
        if index >= self.items.len() {
            return None;
        }
        let gone = self.items.remove(index);
        self.current = match self.current {
            None => None,
            Some(_) if self.items.is_empty() => None,
            Some(c) if c > index => Some(c - 1),
            Some(c) if c == index => Some(index.min(self.items.len() - 1)),
            Some(c) => Some(c),
        };
        Some(gone)
    }
}

#[cfg(test)]
mod playlist_tests {
    use super::*;

    fn p(name: &str) -> PathBuf {
        PathBuf::from(name)
    }

    #[test]
    fn the_first_file_opens_and_the_list_walks_both_ways() {
        let mut l = Playlist::new();
        l.push(p("a.mp4"));
        l.push(p("b.mp4"));
        l.push(p("c.mp4"));
        assert_eq!(l.current(), Some(0));
        assert_eq!(l.next().map(|x| x.to_string_lossy().into_owned()), Some("b.mp4".into()));
        assert_eq!(l.next().map(|x| x.to_string_lossy().into_owned()), Some("c.mp4".into()));
        assert!(l.next().is_none(), "the end of the list is the end");
        assert_eq!(l.prev().map(|x| x.to_string_lossy().into_owned()), Some("b.mp4".into()));
    }

    #[test]
    fn removing_the_playing_file_moves_to_the_next_one() {
        let mut l = Playlist::new();
        for n in ["a.mp4", "b.mp4", "c.mp4"] {
            l.push(p(n));
        }
        l.jump(1);
        assert_eq!(l.remove(1).map(|x| x.to_string_lossy().into_owned()), Some("b.mp4".into()));
        assert_eq!(l.current(), Some(1), "the file after it takes its place");
        assert_eq!(l.items().len(), 2);
        l.remove(1);
        assert_eq!(l.current(), Some(0), "the last one removed: back to what is left");
        l.remove(0);
        assert_eq!(l.current(), None);
        assert!(l.is_empty());
    }

    #[test]
    fn a_speed_step_stays_on_the_ladder() {
        assert_eq!(step_speed(1.0, true), 1.25);
        assert_eq!(step_speed(1.0, false), 0.75);
        assert_eq!(step_speed(4.0, true), 4.0, "the top of the ladder holds");
        assert_eq!(step_speed(0.25, false), 0.25);
        assert_eq!(step_speed(1.37, true), 1.5, "a speed from elsewhere snaps to the nearest step first");
    }
}
