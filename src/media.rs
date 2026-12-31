//! Windows system media transport controls and a read-only YouTube caption
//! fallback. WinRT sessions, metadata and image streams stay on the worker.
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, RecvTimeoutError, Sender},
};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Metadata,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::DataReader,
    Win32::{
        Foundation::{E_ABORT, HWND, LPARAM},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowTextW, IsWindowVisible},
    },
    core::{BOOL, Interface, Result, RuntimeType},
};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

const SCAN_INTERVAL: Duration = Duration::from_millis(850);
const TICKS_PER_SECOND: f64 = 10_000_000.0;

#[derive(Default, Clone)]
pub struct Info {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub can_seek: bool,
    pub cover: Option<Arc<Vec<u8>>>,
    pub title_only: bool,
    pub can_toggle: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub automatic: bool,
    pub choices: Vec<String>,
}

#[derive(Default)]
struct Snapshot {
    info: Info,
    updated: f64,
    rate: f64,
}

impl Snapshot {
    fn at(&self, now: f64) -> Info {
        let mut info = self.info.clone();
        if info.playing {
            info.position += (now - self.updated).max(0.0) * self.rate;
        }
        info.position = info.position.clamp(0.0, info.duration);
        info
    }
}

fn unix_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

enum Command {
    Active(bool),
    Switch,
    Toggle,
    Skip(i32),
    Seek(f64),
}

pub struct Media {
    enabled: AtomicBool,
    tx: Sender<Command>,
    latest: Arc<Mutex<Option<Snapshot>>>,
}

impl Default for Media {
    fn default() -> Self {
        Self::new()
    }
}

impl Media {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(None));
        let output = latest.clone();
        let _ = thread::Builder::new()
            .name("Media remote".into())
            .spawn(move || {
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
                    run(rx, &output);
                    unsafe { RoUninitialize() };
                }
            });
        Self {
            enabled: AtomicBool::new(false),
            tx,
            latest,
        }
    }

    pub fn active(&self, on: bool) {
        if self.enabled.swap(on, Ordering::Relaxed) != on {
            if !on {
                *self.latest.lock().unwrap() = None;
            }
            let _ = self.tx.send(Command::Active(on));
        }
    }

    pub fn info(&self) -> Option<Info> {
        if !self.enabled.load(Ordering::Relaxed) {
            return None;
        }
        self.latest
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.at(unix_seconds()))
    }

    pub fn switch(&self) {
        let _ = self.tx.send(Command::Switch);
    }

    pub fn toggle(&self) {
        let _ = self.tx.send(Command::Toggle);
    }

    pub fn skip(&self, delta: i32) {
        let _ = self.tx.send(Command::Skip(delta));
    }

    pub fn seek(&self, seconds: f64) {
        if seconds.is_finite() {
            let _ = self.tx.send(Command::Seek(seconds));
        }
    }
}

fn run(rx: Receiver<Command>, latest: &Mutex<Option<Snapshot>>) {
    let mut manager = None;
    let mut preferred = None;
    let mut cover = Cover::default();
    // Dropping the sender wakes either waiting state. No UI thread join.
    while let Ok(command) = rx.recv() {
        if !matches!(command, Command::Active(true)) {
            continue;
        }
        loop {
            let selected = scan(&mut manager, &mut preferred, &mut cover);
            let (snapshot, target) = selected.unzip();
            *latest.lock().unwrap() = snapshot;
            match rx.recv_timeout(SCAN_INTERVAL) {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) | Ok(Command::Active(true)) => {}
                Ok(Command::Active(false)) => break,
                Ok(Command::Switch) => {
                    if let Some(s) = latest.lock().unwrap().as_ref() {
                        preferred = next_source(&s.info.choices, preferred.as_deref());
                    }
                }
                Ok(command) => {
                    if let Some(session) = target.flatten() {
                        let _ = send(&session, command);
                    }
                }
            }
        }
        *latest.lock().unwrap() = None;
        manager = None;
        cover = Cover::default();
    }
}

// A closing browser tab can leave an async request pending. Bound the wait
// and fetch the result here, so even non-agile streams stay on this worker.
fn wait<T: RuntimeType>(op: IAsyncOperation<T>) -> Result<T> {
    let (tx, rx) = mpsc::channel();
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        let _ = tx.send(());
        Ok(())
    }))?;
    if rx.recv_timeout(Duration::from_secs(2)).is_err() {
        let _ = op.Cancel();
        return Err(E_ABORT.into());
    }
    op.GetResults()
}

fn send(session: &Session, command: Command) -> Result<bool> {
    let playback = session.GetPlaybackInfo()?;
    let controls = playback.Controls()?;
    let op = match command {
        Command::Skip(delta) if delta > 0 && controls.IsNextEnabled()? => {
            session.TrySkipNextAsync()?
        }
        Command::Skip(delta) if delta < 0 && controls.IsPreviousEnabled()? => {
            session.TrySkipPreviousAsync()?
        }
        Command::Seek(seconds) if controls.IsPlaybackPositionEnabled()? => {
            let end = session.GetTimelineProperties()?.EndTime()?.Duration;
            if end <= 0 {
                return Ok(false);
            }
            let ticks = (seconds * TICKS_PER_SECOND).round() as i64;
            session.TryChangePlaybackPositionAsync(ticks.clamp(0, end))?
        }
        Command::Toggle if controls.IsPlayPauseToggleEnabled()? => {
            session.TryTogglePlayPauseAsync()?
        }
        Command::Toggle => match playback.PlaybackStatus()? {
            Status::Playing if controls.IsPauseEnabled()? => session.TryPauseAsync()?,
            Status::Paused if controls.IsPlayEnabled()? => session.TryPlayAsync()?,
            _ => return Ok(false),
        },
        _ => return Ok(false),
    };
    wait(op)
}

fn source_name(id: &str) -> String {
    let lower = id.to_lowercase();
    for (key, name) in [
        ("youtube", "YouTube"),
        ("chrome", "Chrome"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("webview", "WebView"),
        ("msedge", "Edge"),
        ("microsoftedge", "Edge"),
        ("vivaldi", "Vivaldi"),
        ("spotify", "Spotify"),
        ("yandex", "Яндекс Музыка"),
        ("ymusic", "Яндекс Музыка"),
        ("яндекс", "Яндекс Музыка"),
    ] {
        if lower.contains(key) {
            return name.into();
        }
    }
    if lower.ends_with(".exe") {
        id[..id.len() - 4].into()
    } else {
        id.into()
    }
}

fn browser(source: &str) -> bool {
    matches!(
        source,
        "Chrome" | "Firefox" | "Brave" | "Edge" | "YouTube" | "Vivaldi"
    ) || source.to_ascii_lowercase().starts_with("opera")
}

fn priority(info: &Info) -> u8 {
    if info.title_only {
        return 5;
    }
    let app = match info.source.as_str() {
        "Spotify" => 3,
        "Яндекс Музыка" => 2,
        _ => 0,
    };
    app + if info.playing { 10 } else { 0 }
}

fn next_source(choices: &[String], preferred: Option<&str>) -> Option<String> {
    let index = choices
        .iter()
        .position(|name| Some(name.as_str()) == preferred);
    choices.get(index.map_or(0, |i| i + 1)).cloned()
}

#[derive(Default)]
struct Candidate {
    snapshot: Snapshot,
    session: Option<Session>,
    metadata: Option<Metadata>,
    current: bool,
}

fn choose(mut candidates: Vec<Candidate>, preferred: &mut Option<String>) -> Option<Candidate> {
    let mut choices: Vec<_> = candidates
        .iter()
        .map(|c| c.snapshot.info.source.clone())
        .collect();
    choices.sort();
    choices.dedup();
    if preferred
        .as_ref()
        .is_some_and(|name| !choices.contains(name))
    {
        *preferred = None;
    }
    candidates.sort_by_key(|c| {
        let info = &c.snapshot.info;
        std::cmp::Reverse((
            preferred.as_ref() == Some(&info.source),
            priority(info),
            c.current,
        ))
    });
    let mut best = candidates.into_iter().next()?;
    best.snapshot.info.choices = choices;
    best.snapshot.info.automatic = preferred.is_none();
    Some(best)
}

fn scan(
    manager: &mut Option<Manager>,
    preferred: &mut Option<String>,
    cover: &mut Cover,
) -> Option<(Snapshot, Option<Session>)> {
    let mut candidates = Vec::new();
    if manager.is_none() {
        *manager = Manager::RequestAsync().and_then(wait).ok();
    }
    if let Some(m) = manager {
        if let Ok(sessions) = m.GetSessions()
            && let Ok(count) = sessions.Size()
        {
            let active = m.GetCurrentSession().ok();
            // A session can disappear during enumeration. Use fallible indexing
            // instead of the WinRT iterator, which unwraps First().
            for i in 0..count {
                let Ok(session) = sessions.GetAt(i) else {
                    continue;
                };
                let current = active
                    .as_ref()
                    .is_some_and(|s| s.as_raw() == session.as_raw());
                if let Ok(Some(candidate)) = describe(session, current) {
                    candidates.push(candidate);
                }
            }
        } else {
            *manager = None;
        }
    }
    if let Some(tab) = find_tab() {
        let title = tab.title.to_lowercase();
        if let Some(matching) = candidates
            .iter_mut()
            .filter(|c| {
                let info = &c.snapshot.info;
                browser(&info.source) && info.title.trim().to_lowercase() == title
            })
            .max_by_key(|c| (c.current, c.snapshot.info.playing))
        {
            matching.snapshot.info.source = tab.source;
        } else {
            candidates.push(Candidate {
                snapshot: Snapshot {
                    info: tab,
                    ..Default::default()
                },
                ..Default::default()
            });
        }
    }
    let mut best = choose(candidates, preferred)?;
    if let Some(metadata) = best.metadata {
        cover.load(&mut best.snapshot.info, &metadata);
    }
    Some((best.snapshot, best.session))
}

fn describe(session: Session, current: bool) -> Result<Option<Candidate>> {
    let playback = session.GetPlaybackInfo()?;
    let playing = match playback.PlaybackStatus()? {
        Status::Playing => true,
        Status::Paused => false,
        _ => return Ok(None),
    };
    let metadata = wait(session.TryGetMediaPropertiesAsync()?)?;
    let mut info = Info {
        title: metadata.Title()?.to_string_lossy(),
        artist: metadata.Artist().unwrap_or_default().to_string_lossy(),
        source: source_name(&session.SourceAppUserModelId()?.to_string_lossy()),
        playing,
        ..Default::default()
    };
    let mut updated = unix_seconds();
    if let Ok(timeline) = session.GetTimelineProperties() {
        info.duration = timeline.EndTime()?.Duration.max(0) as f64 / TICKS_PER_SECOND;
        info.position = timeline.Position()?.Duration as f64 / TICKS_PER_SECOND;
        if let Ok(timestamp) = timeline.LastUpdatedTime() {
            // WinRT DateTime starts in 1601; ignore unset or implausibly old dates.
            let seconds = timestamp.UniversalTime as f64 / TICKS_PER_SECOND - 11_644_473_600.0;
            if seconds >= 946_684_800.0 {
                updated = seconds;
            }
        }
    }
    if let Ok(controls) = playback.Controls() {
        info.can_seek =
            info.duration > 0.0 && controls.IsPlaybackPositionEnabled().unwrap_or(false);
        info.can_toggle = controls.IsPlayPauseToggleEnabled().unwrap_or(false)
            || if playing {
                controls.IsPauseEnabled()
            } else {
                controls.IsPlayEnabled()
            }
            .unwrap_or(false);
        info.can_next = controls.IsNextEnabled().unwrap_or(false);
        info.can_previous = controls.IsPreviousEnabled().unwrap_or(false);
    }
    let rate = playback
        .PlaybackRate()
        .and_then(|r| r.Value())
        .unwrap_or(1.0);
    let rate = if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        0.0
    };
    Ok(Some(Candidate {
        snapshot: Snapshot {
            info,
            updated,
            rate,
        },
        session: Some(session),
        metadata: Some(metadata),
        current,
    }))
}

#[derive(Default)]
struct Cover {
    key: [String; 4],
    bytes: Option<Arc<Vec<u8>>>,
}

impl Cover {
    fn load(&mut self, info: &mut Info, metadata: &Metadata) {
        let album = metadata.AlbumTitle().unwrap_or_default().to_string_lossy();
        let key = [
            info.source.clone(),
            info.title.clone(),
            info.artist.clone(),
            album,
        ];
        if key != self.key {
            self.key = key;
            self.bytes = None;
        }
        if self.bytes.is_none() {
            self.bytes = Self::read(metadata).ok().map(Arc::new);
        }
        info.cover = self.bytes.clone();
    }

    fn read(metadata: &Metadata) -> Result<Vec<u8>> {
        let stream = wait(metadata.Thumbnail()?.OpenReadAsync()?)?;
        let size = stream.Size()?;
        if !(1..=8 * 1024 * 1024).contains(&size) {
            return Err(E_ABORT.into());
        }
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        if wait(reader.LoadAsync(size as u32)?)? != size as u32 {
            return Err(E_ABORT.into());
        }
        let mut data = vec![0u8; size as usize];
        reader.ReadBytes(&mut data)?;
        let _ = reader.Close();
        let _ = stream.Close();
        Ok(data)
    }
}

// Only the selected tab's public caption is available without a media session.
fn caption(text: &str) -> Option<Info> {
    let (mut title, tail) = text.rsplit_once(" - YouTube")?;
    let (source, suffix) = match tail.strip_prefix(" Music") {
        Some(rest) => ("YouTube Music", rest),
        None => ("YouTube", tail),
    };
    if !suffix.is_empty() {
        let brand = suffix
            .strip_prefix(" - ")
            .or_else(|| suffix.strip_prefix(" — "))?;
        if !matches!(
            brand,
            "Google Chrome" | "Mozilla Firefox" | "Brave" | "Opera" | "Vivaldi"
        ) {
            let edge = brand
                .strip_suffix("Edge")?
                .trim_end_matches([' ', '\u{200b}'])
                .strip_suffix("Microsoft")?;
            if !edge.is_empty() && !(1..=100).contains(&edge.strip_suffix(" - ")?.chars().count()) {
                return None;
            }
        }
    }
    if let Some((count, rest)) = title.strip_prefix('(').and_then(|s| s.split_once(") "))
        && !count.is_empty()
        && count.bytes().all(|b| b.is_ascii_digit())
    {
        title = rest;
    }
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    Some(Info {
        source: source.into(),
        title: title.into(),
        title_only: true,
        ..Default::default()
    })
}

fn find_tab() -> Option<Info> {
    unsafe extern "system" fn visit(window: HWND, param: LPARAM) -> BOOL {
        let mut buf = [0u16; 1024];
        if unsafe { IsWindowVisible(window) }.as_bool() {
            let count = unsafe { GetClassNameW(window, &mut buf) } as usize;
            let class = String::from_utf16_lossy(&buf[..count]);
            if matches!(class.as_str(), "Chrome_WidgetWin_1" | "MozillaWindowClass") {
                let count = unsafe { GetWindowTextW(window, &mut buf) } as usize;
                if let Some(info) = caption(&String::from_utf16_lossy(&buf[..count])) {
                    // EnumWindows calls us synchronously with the pointer below.
                    unsafe { *(param.0 as *mut Option<Info>) = Some(info) };
                    return false.into();
                }
            }
        }
        true.into()
    }
    let mut found = None;
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut found as isize)) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_captions_are_read_only() {
        let tab = caption("(3) Artist - Track - YouTube - Google Chrome").unwrap();
        assert_eq!(tab.title, "Artist - Track");
        assert!(tab.title_only && !tab.can_toggle && !tab.can_seek);
        let music = caption("Track - YouTube Music — Mozilla Firefox").unwrap();
        assert_eq!(music.source, "YouTube Music");
        assert!(caption("Track - YouTube - Personal - Microsoft\u{200b} Edge").is_some());
        assert!(caption("YouTube - Google Chrome").is_none());
        assert!(caption("Track - YouTube - Unknown").is_none());
    }

    #[test]
    fn source_priority_and_switching() {
        fn candidate(id: &str, playing: bool) -> Candidate {
            let mut candidate = Candidate::default();
            candidate.snapshot.info.source = source_name(id);
            candidate.snapshot.info.playing = playing;
            candidate
        }
        let mut tab = Candidate::default();
        tab.snapshot.info = caption("Track - YouTube").unwrap();
        let mut preferred = None;
        let best = choose(vec![tab, candidate("Spotify.exe", false)], &mut preferred).unwrap();
        assert!(best.snapshot.info.title_only);
        let sources = || {
            vec![
                candidate("ymusic", true),
                candidate("Spotify.exe", true),
                candidate("chrome.exe", true),
            ]
        };
        let best = choose(sources(), &mut preferred).unwrap();
        assert_eq!(best.snapshot.info.source, "Spotify");
        assert!(best.snapshot.info.automatic);
        let choices = best.snapshot.info.choices;
        assert_eq!(choices, ["Chrome", "Spotify", "Яндекс Музыка"]);
        preferred = next_source(&choices, None);
        let best = choose(sources(), &mut preferred).unwrap();
        assert_eq!(best.snapshot.info.source, "Chrome");
        assert!(!best.snapshot.info.automatic);
        assert!(next_source(&choices, Some("Яндекс Музыка")).is_none());
        let best = choose(vec![candidate("YandexMusic", true)], &mut preferred).unwrap();
        assert!(best.snapshot.info.automatic && preferred.is_none());
    }

    #[test]
    fn position_uses_rate_and_stays_in_range() {
        let mut s = Snapshot {
            info: Info {
                position: 12.0,
                duration: 30.0,
                playing: true,
                ..Default::default()
            },
            rate: 1.5,
            updated: 100.0,
        };
        assert_eq!(s.at(90.0).position, 12.0);
        assert_eq!(s.at(102.0).position, 15.0);
        assert_eq!(s.at(145.0).position, 30.0);
        s.info.playing = false;
        assert_eq!(s.at(145.0).position, 12.0);
    }
}
