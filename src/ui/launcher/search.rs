//! The start page and the default search: apps, open windows, files, settings pages, math.

use super::*;

/// Most results kept in a list.
pub(super) const MAX_RESULTS: usize = 60;

/// Files only join the list from this many characters on.
pub(super) const FILE_MIN_CHARS: usize = 2;

/// Ranking penalties: an app beats a settings page or file that matches as well.
pub(super) const SETTINGS_PENALTY: i32 = 60;

pub(super) const FILE_PENALTY: i32 = 250;

/// An open window beats launching the same app again.
pub(super) const WINDOW_BONUS: i32 = 40;

/// Matches on a keyword count less than matches on the name.
pub(super) const KEYWORD_PENALTY: i32 = 100;

/// Ranking bonus for results you open often.
pub(super) fn usage_bonus(s: &Shell, key: &str) -> i32 {
    s.launch_count(key).min(50) as i32 * 8
}

/// Settings pages: name, extra search words, `ms-settings:` page.
pub(super) const SETTINGS: &[(&str, &str, &str)] = &[
    ("Display", "screen resolution brightness monitor scale hdr refresh rate", "display"),
    ("Night light", "blue light warm evening", "nightlight"),
    ("Graphics", "gpu performance preference", "display-advancedgraphics"),
    ("Sound", "audio speakers headphones microphone output input", "sound"),
    ("Volume mixer", "app volume audio", "apps-volume"),
    ("Notifications", "alerts banners toast", "notifications"),
    ("Focus", "do not disturb concentrate", "focus"),
    ("Power & battery", "sleep energy saver screen timeout", "powersleep"),
    ("Storage", "disk space cleanup storage sense drives", "storagesense"),
    ("Multitasking", "snap windows alt tab desktops", "multitasking"),
    ("Clipboard", "history copy paste", "clipboard"),
    ("Remote Desktop", "rdp remote access", "remotedesktop"),
    ("Troubleshoot", "fix problems", "troubleshoot"),
    ("Recovery", "reset reinstall advanced startup", "recovery"),
    ("Activation", "product key license", "activation"),
    ("About", "pc name specs device version system info", "about"),
    ("Bluetooth & devices", "pair headphones controller", "bluetooth"),
    ("Printers & scanners", "print", "printers"),
    ("Mouse", "pointer cursor scroll speed", "mousetouchpad"),
    ("Touchpad", "trackpad gestures", "devices-touchpad"),
    ("Pen & Windows Ink", "stylus", "pen"),
    ("AutoPlay", "usb removable", "autoplay"),
    ("Network & internet", "connection status", "network-status"),
    ("Wi-Fi", "wireless wlan networks", "network-wifi"),
    ("Ethernet", "lan cable", "network-ethernet"),
    ("VPN", "virtual private network", "network-vpn"),
    ("Mobile hotspot", "share internet tethering", "network-mobilehotspot"),
    ("Proxy", "network proxy", "network-proxy"),
    ("Airplane mode", "flight", "network-airplanemode"),
    ("Personalization", "appearance customize", "personalization"),
    ("Background", "wallpaper desktop image", "personalization-background"),
    ("Colors", "accent dark mode light mode transparency", "colors"),
    ("Themes", "appearance", "themes"),
    ("Lock screen", "screensaver", "lockscreen"),
    ("Fonts", "typeface", "fonts"),
    ("Start", "start menu", "personalization-start"),
    ("Taskbar", "system tray", "taskbar"),
    ("Installed apps", "uninstall programs remove software", "appsfeatures"),
    ("Default apps", "browser file associations open with", "defaultapps"),
    ("Startup apps", "autostart boot login", "startupapps"),
    ("Optional features", "add features", "optionalfeatures"),
    ("Your info", "account microsoft profile picture", "yourinfo"),
    ("Sign-in options", "password pin windows hello fingerprint face", "signinoptions"),
    ("Email & accounts", "mail", "emailandaccounts"),
    ("Backup", "onedrive sync", "backup"),
    ("Date & time", "clock time zone", "dateandtime"),
    ("Language & region", "locale format display language", "regionlanguage"),
    ("Typing", "autocorrect suggestions touch keyboard", "typing"),
    ("Keyboard", "input language layout hot keys", "keyboard"),
    ("Speech", "voice recognition", "speech"),
    ("Gaming", "game mode game bar xbox", "gaming-gamemode"),
    ("Accessibility", "ease of access", "easeofaccess"),
    ("Text size", "font size bigger", "easeofaccess-display"),
    ("Privacy & security", "permissions", "privacy"),
    ("Camera permissions", "webcam privacy", "privacy-webcam"),
    ("Microphone permissions", "mic privacy", "privacy-microphone"),
    ("Location", "gps privacy", "privacy-location"),
    ("Windows Security", "defender antivirus firewall virus", "windowsdefender"),
    ("Windows Update", "updates upgrade patch", "windowsupdate"),
    ("For developers", "developer mode sudo terminal", "developers"),
];

pub(super) fn best(query: &str, name: &str, keywords: &str) -> Option<i32> {
    let name_score = crate::sys::apps::score(query, name);
    let kw_score = keywords
        .split(' ')
        .filter_map(|k| crate::sys::apps::score(query, k))
        .filter(|s| *s >= 600)
        .max()
        .map(|s| s - KEYWORD_PENALTY);
    name_score.max(kw_score)
}

/// A file matches if the name matches the query, or every typed word.
pub(super) fn file_score(query: &str, name: &str) -> Option<i32> {
    crate::sys::apps::score(query, name).or_else(|| {
        let n = name.to_lowercase();
        query.to_lowercase().split_whitespace().all(|w| n.contains(w)).then_some(150)
    })
}

pub(super) fn app_item(a: &crate::sys::apps::AppEntry, label: Option<&str>) -> Item {
    Item {
        title: label.map(str::to_string).unwrap_or_else(|| a.name.clone()),
        subtitle: "App".into(),
        glyph: match &a.icon {
            Some(i) => Glyph::Image(i.clone()),
            None => Glyph::Letter(a.name.chars().next().unwrap_or('?')),
        },
        action: Action::App(a.id.clone()),
        usage_key: Some(a.id.clone()),
    }
}

/// A start page entry: an app by its Start menu name, or a path
/// ("Label | path" names it).
pub(super) fn home_item(s: &Shell, spec: &str) -> Option<Item> {
    let (label, target) = match spec.split_once('|') {
        Some((l, t)) => (Some(l.trim()), t.trim()),
        None => (None, spec.trim()),
    };
    let is_path =
        target.contains(":\\") || target.starts_with('~') || target.starts_with('%') || target.starts_with("\\\\");
    if !is_path {
        let a = s.apps.iter().find(|a| a.name.eq_ignore_ascii_case(target))?;
        return Some(app_item(a, label));
    }
    let path = crate::config::expand_path(target);
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return None;
    }
    let is_dir = p.is_dir();
    let name = label
        .map(str::to_string)
        .unwrap_or_else(|| p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    Some(Item {
        title: name,
        subtitle: if is_dir { "Folder" } else { "App" }.into(),
        glyph: Glyph::Thumb(path.clone()),
        action: Action::File(path.clone()),
        usage_key: Some(path),
    })
}

impl Overlay {
    pub(super) fn home(&self, s: &Shell) -> Results {
        let mut items = Vec::new();
        let mut sections = Vec::new();
        for g in &s.cfg.launcher_home {
            let start = items.len();
            items.extend(g.items.iter().filter_map(|spec| home_item(s, spec)));
            if items.len() > start {
                sections.push((g.title.clone(), start..items.len()));
            }
        }
        let start = items.len();
        for m in Mode::EXTRA.into_iter().filter(|m| m.available(s)) {
            items.push(Item {
                title: m.label().into(),
                subtitle: m.prefix().into(),
                glyph: Glyph::Icon(m.icon()),
                action: Action::Mode(m),
                usage_key: None,
            });
        }
        sections.push(("Modes".into(), start..items.len()));
        let busy = s.apps.is_empty().then_some("Indexing apps…");
        Results { layout: Layout::Home(sections), items, note: None, busy }
    }

    pub(super) fn search_results(&self, s: &Shell, q: &str) -> Results {
        let mut out = Vec::new();
        if let Some(v) = calc::eval(q) {
            let text = calc::format(v);
            out.push(Item {
                title: format!("= {text}"),
                subtitle: format!("{q}  ·  Calculator"),
                glyph: Glyph::Icon(ic::CALCULATOR),
                action: Action::Copy(text),
                usage_key: None,
            });
        }
        let mut scored: Vec<(i32, Item)> = Vec::new();
        for w in &s.windows {
            if w.title.trim().is_empty() {
                continue;
            }
            let sc = crate::sys::apps::score(q, &w.app_name).max(crate::sys::apps::score(q, &w.title).map(|x| x - 40));
            if let Some(sc) = sc {
                scored.push((
                    sc + WINDOW_BONUS,
                    Item {
                        title: w.title.clone(),
                        subtitle: format!("{}  ·  Open window", w.app_name),
                        glyph: match w.icon_color.as_ref().or(w.icon.as_ref()) {
                            Some(i) => Glyph::Image(i.clone()),
                            None => Glyph::Icon(ic::APPS),
                        },
                        action: Action::Window(w.hwnd),
                        usage_key: None,
                    },
                ));
            }
        }
        for a in &s.apps {
            if let Some(sc) = crate::sys::apps::score(q, &a.name) {
                scored.push((sc + usage_bonus(s, &a.id), app_item(a, None)));
            }
        }
        for (name, keywords, page) in SETTINGS {
            if let Some(sc) = best(q, name, keywords) {
                let uri = format!("ms-settings:{page}");
                scored.push((
                    sc - SETTINGS_PENALTY + usage_bonus(s, &uri),
                    Item {
                        title: (*name).into(),
                        subtitle: "Settings".into(),
                        glyph: Glyph::Icon(ic::SETTINGS),
                        action: Action::Open(uri.clone()),
                        usage_key: Some(uri),
                    },
                ));
            }
        }
        // Results for an earlier prefix of the query stay until the newer ones arrive.
        let (files_q, files) = &s.files;
        if q.chars().count() >= FILE_MIN_CHARS
            && !files_q.is_empty()
            && q.to_lowercase().starts_with(&files_q.to_lowercase())
        {
            for f in files {
                if let Some(sc) = file_score(q, &f.name) {
                    // the shallower, the likelier it's what you mean
                    let depth = f.folder.matches('\\').count() as i32;
                    scored.push((
                        sc - FILE_PENALTY - depth * 6 + usage_bonus(s, &f.path),
                        Item {
                            title: f.name.clone(),
                            subtitle: f.folder.clone(),
                            glyph: match &f.icon {
                                Some(i) => Glyph::Image(i.clone()),
                                None => Glyph::Icon(if f.is_dir { ic::FOLDER } else { ic::DOCUMENT }),
                            },
                            action: Action::File(f.path.clone()),
                            usage_key: Some(f.path.clone()),
                        },
                    ));
                }
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.to_lowercase().cmp(&b.1.title.to_lowercase())));
        out.extend(scored.into_iter().map(|(_, i)| i));
        out.truncate(MAX_RESULTS);
        let mut r = Results::list(out);
        if !self.launcher.files_asked.is_empty() && s.files.0 != self.launcher.files_asked {
            r.busy = Some("Searching files…");
        }
        if r.items.is_empty() {
            r.note = Some(format!("No results for “{q}”"));
        }
        r
    }
}
