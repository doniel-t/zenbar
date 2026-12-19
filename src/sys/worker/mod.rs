//! The worker thread: runs the UI's commands and keeps the UI's picture of
//! the system up to date.
//!
//! Each round it waits up to 50 ms for a command or an OS event, handles
//! everything that arrived, then runs the periodic jobs that are due (each
//! sends an update only when its value changed). Anything that can block for
//! long (PrintWindow, launches, clipboard images, web requests) runs on its
//! own thread instead, so the bar never stalls.

mod commands;
mod ime;
mod placement;
mod timer;

use super::events::OsEvent;
use super::shell::{self, Hwnd};
use super::*;
use std::time::{Duration, Instant};
use timer::{Every, Last};

/// How long the loop waits for something to happen before running its jobs.
const ROUND: Duration = Duration::from_millis(50);

/// Runs the worker loop (never returns).
pub(super) fn run(
    updates: flume::Sender<Update>,
    cmds: flume::Receiver<Cmd>,
    os: flume::Receiver<OsEvent>,
    hide_taskbar: bool,
    services: Services,
) {
    let mut worker = Worker::new(updates, hide_taskbar, services);
    loop {
        for event in wait(&cmds, &os) {
            match event {
                Event::Command(c) => worker.on_command(c),
                Event::Os(e) => worker.on_os_event(e),
            }
        }
        worker.tick(Instant::now());
    }
}

/// The other threads the worker hands slow work to.
pub(super) struct Services {
    pub file_search: flume::Sender<String>,
    pub extras: extras::Services,
    pub snapshots: flume::Sender<snapshot::Request>,
}

enum Event {
    Command(Cmd),
    Os(OsEvent),
}

/// Waits for the first command or OS event (or the end of the round), then
/// takes everything else that's queued too.
fn wait(cmds: &flume::Receiver<Cmd>, os: &flume::Receiver<OsEvent>) -> Vec<Event> {
    let first = flume::Selector::new()
        .recv(cmds, |c| c.ok().map(Event::Command))
        .recv(os, |e| e.ok().map(Event::Os))
        .wait_timeout(ROUND)
        .ok()
        .flatten();
    let mut events: Vec<Event> = first.into_iter().collect();
    events.extend(cmds.try_iter().map(Event::Command));
    events.extend(os.try_iter().map(Event::Os));
    events
}

struct Worker {
    updates: flume::Sender<Update>,
    services: Services,
    hide_taskbar: bool,
    /// zenbar's own windows (never listed, never "active").
    own: Vec<Hwnd>,
    placements: placement::Placements,
    ime: ime::Ime,

    // windows on the taskbar
    tracker: windows_list::WindowTracker,
    windows: Every,
    /// When a window event asked for a refresh (bursts are coalesced).
    windows_dirty_at: Option<Instant>,
    last_windows_refresh: Instant,
    /// Apps were asked to re-send their badges (once, at start).
    requested_overlays: bool,
    active: Hwnd,
    flashing: Vec<Hwnd>,
    /// Monitors with a fullscreen app in front.
    fullscreen: Vec<isize>,
    /// Snapshots for minimized-window previews: the window that just lost
    /// focus right away, the focused one shortly after and then periodically.
    snapshot: Every,
    snapshot_focused_at: Option<Instant>,

    // everything else the bar shows
    desktops: Every,
    last_desktops: Last<desktops::Desktops>,
    stats: Every,
    sampler: stats::StatsSampler,
    last_volume: Last<Option<stats::Volume>>,
    throughput: Every,
    meter: netstats::ThroughputMeter,
    wifi: Every,
    /// The network panel is open (Wi-Fi is only scanned then).
    wifi_wanted: bool,
    keyboard: Every,
    last_keyboard: Last<keyboard::Keyboard>,
    disk: Every,
    network: Every,
    last_network: Last<network::Net>,
    mixer: Every,
    sessions: mixer::Mixer,
    last_mixer: Last<Vec<mixer::AppVolume>>,
    media: Every,
    watcher: media::MediaWatcher,
    last_media: Option<media::Media>,
    /// When the monitor layout changed (acted on once it settles).
    display_changed_at: Option<Instant>,
    taskbar: Every,
}

impl Worker {
    fn new(updates: flume::Sender<Update>, hide_taskbar: bool, services: Services) -> Self {
        let secs = Duration::from_secs;
        let ms = Duration::from_millis;
        Worker {
            updates,
            services,
            hide_taskbar,
            own: Vec::new(),
            placements: Default::default(),
            ime: Default::default(),
            tracker: windows_list::WindowTracker::new(),
            windows: Every::new(secs(2)),
            windows_dirty_at: None,
            last_windows_refresh: Instant::now(),
            requested_overlays: false,
            active: 0,
            flashing: Vec::new(),
            fullscreen: Vec::new(),
            snapshot: Every::starting_in(secs(4), secs(4)),
            snapshot_focused_at: None,
            desktops: Every::new(ms(200)),
            last_desktops: Last::new(),
            stats: Every::new(secs(1)),
            sampler: stats::StatsSampler::new(),
            last_volume: Last::new(),
            throughput: Every::new(secs(1)),
            meter: netstats::ThroughputMeter::new(),
            wifi: Every::new(secs(4)),
            wifi_wanted: false,
            keyboard: Every::new(ms(400)),
            last_keyboard: Last::new(),
            disk: Every::new(secs(30)),
            network: Every::new(secs(2)),
            last_network: Last::new(),
            mixer: Every::new(secs(1)),
            sessions: mixer::Mixer::new(),
            last_mixer: Last::new(),
            media: Every::new(secs(1)),
            watcher: media::MediaWatcher::new(),
            last_media: None,
            display_changed_at: None,
            taskbar: Every::new(secs(2)),
        }
    }

    fn send(&self, update: Update) {
        let _ = self.updates.send(update);
    }

    /// Something worth refreshing the window list for happened.
    fn windows_changed(&mut self) {
        self.windows_dirty_at.get_or_insert(Instant::now());
    }

    // ------------------------------------------------------------ OS events

    fn on_os_event(&mut self, event: OsEvent) {
        match event {
            OsEvent::Flash(h) => {
                if h != 0 && h != self.active && !self.flashing.contains(&h) {
                    self.flashing.push(h);
                    self.send(Update::Flashing(self.flashing.clone()));
                }
            }
            OsEvent::OverlayIcon(h, icon) => self.send(Update::OverlayIcon(h, icon)),
            OsEvent::OverlayDescription(h, text) => self.send(Update::OverlayDescription(h, text)),
            OsEvent::TrayChanged => self.send(Update::Tray(tray::snapshot())),
            OsEvent::DisplayChanged => self.display_changed_at = Some(Instant::now()),
            OsEvent::Foreground => self.foreground_changed(),
            OsEvent::ForegroundMoved => self.update_fullscreen(),
            OsEvent::WindowsChanged => self.windows_changed(),
        }
    }

    fn foreground_changed(&mut self) {
        let previous = self.active;
        self.update_active();
        if self.active != previous {
            if previous != 0 {
                let _ = self.services.snapshots.send(snapshot::Request::capture(previous));
            }
            self.snapshot_focused_at = Some(Instant::now() + Duration::from_millis(700));
        }
        self.ime.focus_changed(&self.own);
        // a window that asked for attention got it
        let fg = windows_list::foreground();
        if self.flashing.contains(&fg) {
            self.flashing.retain(|h| *h != fg);
            self.send(Update::Flashing(self.flashing.clone()));
        }
        self.windows_changed();
        self.update_fullscreen();
    }

    /// Tells the UI about a new foreground window (never one of zenbar's own).
    fn update_active(&mut self) {
        let fg = windows_list::foreground();
        if fg != 0 && !self.own.contains(&fg) && fg != self.active {
            self.active = fg;
            self.send(Update::Active(fg));
        }
    }

    fn update_fullscreen(&mut self) {
        let fs = super::fullscreen::fullscreen_monitors(&self.own);
        if fs != self.fullscreen {
            self.fullscreen = fs.clone();
            self.send(Update::Fullscreen(fs));
        }
    }

    // ------------------------------------------------------------ periodic jobs

    fn tick(&mut self, now: Instant) {
        self.placements.tick(now);
        self.refresh_windows(now);
        self.ime.tick(now, &self.own);
        self.take_snapshots(now);

        if self.desktops.due(now) {
            let d = desktops::query();
            if self.last_desktops.changed(&d) {
                self.send(Update::Desktops(d));
                self.windows_changed(); // windows on other desktops are hidden
            }
        }
        if self.stats.due(now) {
            let s = self.sampler.sample();
            self.send(Update::Stats(s));
            let v = stats::volume();
            if self.last_volume.changed(&v) {
                self.send(Update::Volume(v));
            }
            self.update_fullscreen();
        }
        if self.throughput.due(now) {
            let t = self.meter.sample();
            self.send(Update::Throughput(t));
        }
        if self.wifi_wanted && self.wifi.due(now) {
            self.send(Update::Wifi(netstats::networks()));
            netstats::scan();
        }
        if self.keyboard.due(now) {
            let k = keyboard::query(self.ime.on);
            if self.last_keyboard.changed(&k) {
                self.send(Update::Keyboard(k));
            }
        }
        if self.disk.due(now) {
            self.send(Update::Disk(sensors::disk()));
        }
        if self.network.due(now) {
            let n = network::query();
            if self.last_network.changed(&n) {
                self.send(Update::Network(n));
            }
        }
        if self.mixer.due(now) {
            let m = self.sessions.sessions();
            if self.last_mixer.changed(&m) {
                self.send(Update::Mixer(m));
            }
        }
        if self.media.due(now) {
            let m = self.watcher.poll();
            if media::worth_sending(self.last_media.as_ref(), m.as_ref()) {
                self.last_media.clone_from(&m);
                self.send(Update::Media(m));
            }
        }
        // monitor layout changed: wait for it to settle, then tell the UI
        if self.display_changed_at.is_some_and(|t| now.duration_since(t) > Duration::from_millis(1500)) {
            self.display_changed_at = None;
            self.send(Update::DisplayChanged);
        }
        if self.hide_taskbar && self.taskbar.due(now) {
            shell::enforce_taskbar_hidden(); // Explorer shows it again after restarts
        }
    }

    /// Re-lists the taskbar's windows: soon after a window event (bursts of
    /// title changes are coalesced), and every 2 s anyway.
    fn refresh_windows(&mut self, now: Instant) {
        let debounced = self.windows_dirty_at.is_some_and(|t| now.duration_since(t) > Duration::from_millis(25))
            && now.duration_since(self.last_windows_refresh) > Duration::from_millis(200);
        if !(debounced || self.windows.due(now)) {
            return;
        }
        self.windows_dirty_at = None;
        self.last_windows_refresh = now;
        self.windows.again_in(Duration::from_secs(2));
        let list = self.tracker.list(&self.own);
        if !self.requested_overlays && !self.own.is_empty() {
            // apps re-send badges they set before zenbar started
            self.requested_overlays = true;
            taskband::request_existing(&list.iter().map(|w| w.hwnd).collect::<Vec<_>>());
        }
        self.send(Update::Windows(list));
        self.update_active();
    }

    fn take_snapshots(&mut self, now: Instant) {
        let focused_due = self.snapshot_focused_at.is_some_and(|t| now >= t);
        if !(focused_due || self.snapshot.due(now)) {
            return;
        }
        self.snapshot_focused_at = None;
        self.snapshot.again_in(Duration::from_secs(4));
        // not while the focused window is a fullscreen app (game / video)
        if self.active != 0 && !self.fullscreen.contains(&shell::monitor_of(self.active).handle) {
            let _ = self.services.snapshots.send(snapshot::Request::capture(self.active));
        }
    }
}
