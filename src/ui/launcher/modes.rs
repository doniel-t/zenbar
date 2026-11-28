//! The prefix modes: `>` commands, `:r` reaction images, `:c` clipboard history, `:j` Japanese.

use super::*;

pub(super) fn ago(unix: i64) -> String {
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    match (now - unix).max(0) {
        d if d < 60 => "just now".into(),
        d if d < 3600 => format!("{} min ago", d / 60),
        d if d < 86400 => format!("{} h ago", d / 3600),
        d => format!("{} d ago", d / 86400),
    }
}

impl Overlay {
    pub(super) fn reaction_results(&self, s: &Shell, q: &str) -> Results {
        let mut r = Results { layout: Layout::Gallery(Default::default()), items: Vec::new(), note: None, busy: None };
        let Some(list) = &s.reactions else {
            r.busy = Some("Loading images…");
            r.note = Some("Loading reaction images…".into());
            return r;
        };
        let ql = q.to_lowercase();
        let mut scored: Vec<(i32, usize)> = list
            .iter()
            .enumerate()
            .filter_map(|(i, x)| {
                let sc = if q.is_empty() {
                    Some(0)
                } else {
                    crate::sys::apps::score(q, &x.name)
                        .or_else(|| crate::sys::apps::score(q, &x.folder).map(|s| s - 80))
                        .or_else(|| {
                            let hay = format!("{} {}", x.folder, x.name).to_lowercase();
                            ql.split_whitespace().all(|w| hay.contains(w)).then_some(100)
                        })
                };
                sc.map(|sc| (sc + usage_bonus(s, &x.path), i))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let aspects: Vec<f32> = scored.iter().map(|(_, i)| list[*i].aspect).collect();
        r.layout = Layout::Gallery(super::super::launcher_view::masonry(&aspects));
        r.items = scored
            .into_iter()
            .map(|(_, i)| {
                let x = &list[i];
                Item {
                    title: x.name.clone(),
                    subtitle: if x.folder.is_empty() {
                        x.ext.to_uppercase()
                    } else {
                        format!("{}  ·  {}", x.folder, x.ext.to_uppercase())
                    },
                    glyph: Glyph::Thumb(x.path.clone()),
                    action: Action::Reaction(x.path.clone()),
                    usage_key: Some(x.path.clone()),
                }
            })
            .collect();
        if r.items.is_empty() {
            r.note = Some(if list.is_empty() {
                format!("No images in {}", crate::config::expand_path(&s.cfg.reaction_dir))
            } else {
                format!("No images match “{q}”")
            });
        }
        r
    }

    pub(super) fn clip_results(&self, s: &Shell, q: &str) -> Results {
        let mut r = Results::list(Vec::new());
        match &s.clip_history {
            None => {
                r.busy = Some("Loading…");
                r.note = Some("Loading the clipboard history…".into());
            }
            Some(Err(e)) if !e.contains("is off") => r.note = Some(e.clone()),
            Some(Err(e)) => {
                r.items.push(Item {
                    title: "Turn on clipboard history".into(),
                    subtitle: format!("{e}  ·  opens Settings › Clipboard"),
                    glyph: Glyph::Icon(ic::SETTINGS),
                    action: Action::Open("ms-settings:clipboard".into()),
                    usage_key: None,
                });
            }
            Some(Ok(list)) => {
                let ql = q.to_lowercase();
                r.items = list
                    .iter()
                    .filter(|e| q.is_empty() || e.text.as_ref().is_some_and(|t| t.to_lowercase().contains(&ql)))
                    .map(|e| {
                        let (title, detail) = match &e.text {
                            Some(t) => {
                                let one_line: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
                                let short: String = one_line.chars().take(160).collect();
                                (short, format!("{} characters", t.chars().count()))
                            }
                            None => ("Image".to_string(), "Picture".to_string()),
                        };
                        Item {
                            title,
                            subtitle: format!("{}  ·  {detail}", ago(e.time)),
                            glyph: match &e.image {
                                Some(i) => Glyph::Image(i.clone()),
                                None => Glyph::Icon(ic::PASTE),
                            },
                            action: Action::Clip(e.id.clone()),
                            usage_key: None,
                        }
                    })
                    .collect();
                if r.items.is_empty() {
                    r.note = Some(if list.is_empty() {
                        "The clipboard history is empty".into()
                    } else {
                        format!("Nothing matches “{q}”")
                    });
                }
            }
        }
        r
    }

    pub(super) fn japanese_results(&self, s: &Shell, q: &str) -> Results {
        let mut items = Vec::new();
        let config_file = crate::config::dir().join("config.toml").to_string_lossy().into_owned();
        let has_key = !s.cfg.deepl_key.trim().is_empty();
        let translated = !has_key || s.translation.0 == q;
        if has_key && s.translation.0 == q {
            match &s.translation.1 {
                Some(Ok(t)) if !t.text.is_empty() => {
                    items.push(Item {
                        title: t.text.clone(),
                        subtitle: format!("Translation  ·  {} → {}  ·  DeepL", t.from, t.to.trim_end_matches("-US")),
                        glyph: Glyph::Icon(ic::GLOBE),
                        action: Action::Copy(t.text.clone()),
                        usage_key: None,
                    });
                    // how the Japanese side reads
                    if !t.words.is_empty() {
                        let roma = kana::romaji_sentence(&t.words);
                        let reading: String = t.words.iter().map(|(_, r)| r.as_str()).collect::<Vec<_>>().join(" ");
                        items.push(Item {
                            title: roma.clone(),
                            subtitle: format!("Romaji  ·  {reading}"),
                            glyph: Glyph::Icon(ic::CHARACTERS),
                            action: Action::Copy(roma),
                            usage_key: None,
                        });
                    }
                }
                Some(Err(e)) => items.push(Item {
                    title: "Couldn't translate".into(),
                    subtitle: e.clone(),
                    glyph: Glyph::Icon(ic::GLOBE),
                    action: Action::Open(config_file.clone()),
                    usage_key: None,
                }),
                _ => {}
            }
        }
        if let Some(h) = kana::hiragana(q) {
            let k = kana::katakana(&h);
            items.push(Item {
                title: h.clone(),
                subtitle: "Hiragana".into(),
                glyph: Glyph::Letter('あ'),
                action: Action::Copy(h),
                usage_key: None,
            });
            items.push(Item {
                title: k.clone(),
                subtitle: "Katakana".into(),
                glyph: Glyph::Letter('ア'),
                action: Action::Copy(k),
                usage_key: None,
            });
        }
        let answered = s.jisho.0 == q;
        if answered {
            for w in &s.jisho.1 {
                let title = if w.reading.is_empty() || w.reading == w.word {
                    w.word.clone()
                } else {
                    format!("{}  【{}】", w.word, w.reading)
                };
                let mut sub = w.meanings.join("; ");
                if w.common {
                    sub.push_str("  ·  common");
                }
                if let Some(j) = &w.jlpt {
                    sub.push_str(&format!("  ·  {j}"));
                }
                items.push(Item {
                    title,
                    subtitle: sub,
                    glyph: Glyph::Letter(w.word.chars().next().unwrap_or('?')),
                    action: Action::Word { word: w.word.clone(), reading: w.reading.clone() },
                    usage_key: None,
                });
            }
        }
        if !has_key && !q.is_empty() {
            items.push(Item {
                title: "Add a DeepL key for translations".into(),
                subtitle: "deepl_key in config.toml  ·  free at deepl.com/pro-api".into(),
                glyph: Glyph::Icon(ic::GLOBE),
                action: Action::Open(config_file),
                usage_key: None,
            });
        }
        let mut r = Results::list(items);
        if q.is_empty() {
            r.note = Some(
                if has_key {
                    "Type a word or sentence to translate and look up"
                } else {
                    "Type a word in English, romaji or Japanese"
                }
                .into(),
            );
        } else if !answered || !translated {
            r.busy = Some("Looking up…");
        } else if r.items.is_empty() {
            r.note = Some(format!("No entries for “{q}”"));
        }
        r
    }

    pub(super) fn command_results(&self, s: &Shell, q: &str) -> Vec<Item> {
        let mut all: Vec<(&'static str, String, &'static str, &'static str, Command)> = vec![
            (
                "Dashboard",
                "Open dashboard".into(),
                "calendar weather clock date home",
                ic::DASHBOARD,
                Command::Open(Popout::Dashboard),
            ),
            (
                "Dashboard",
                "Open now playing".into(),
                "media music player spotify",
                ic::MUSIC,
                Command::Open(Popout::Media),
            ),
            (
                "Dashboard",
                "Open performance".into(),
                "cpu ram memory gpu disk stats usage",
                ic::PERFORMANCE,
                Command::Open(Popout::Performance),
            ),
            ("Volume", "Open volume mixer".into(), "sound audio apps", ic::VOL_3, Command::Open(Popout::Volume)),
            ("Volume", "Mute / unmute".into(), "sound audio silence", ic::VOL_MUTE, Command::ToggleMute),
            (
                "Network",
                "Open network panel".into(),
                "wifi wi-fi internet ethernet throughput",
                ic::WIFI,
                Command::Open(Popout::Network),
            ),
            (
                "caelum",
                "Open caelum settings".into(),
                "preferences taskbar config tray",
                ic::SETTINGS,
                Command::Open(Popout::Settings),
            ),
            ("Power", "Open power menu".into(), "shutdown restart", ic::POWER, Command::Open(Popout::Power)),
            ("Media", "Play / pause".into(), "music song resume stop", ic::PLAY, Command::Media(MediaCmd::PlayPause)),
            ("Media", "Next track".into(), "music song skip forward", ic::NEXT, Command::Media(MediaCmd::Next)),
            ("Media", "Previous track".into(), "music song back", ic::PREV, Command::Media(MediaCmd::Prev)),
            ("Power", "Lock".into(), "screen away", ic::LOCK, Command::Power(PowerAction::Lock)),
            ("Power", "Sleep".into(), "suspend standby", ic::SLEEP, Command::Power(PowerAction::Sleep)),
            ("Power", "Sign out".into(), "log off logout", ic::SIGN_OUT, Command::Power(PowerAction::SignOut)),
            ("Power", "Restart".into(), "reboot", ic::RESTART, Command::Power(PowerAction::Restart)),
            (
                "Power",
                "Shut down".into(),
                "shutdown power off turn off",
                ic::POWER,
                Command::Power(PowerAction::Shutdown),
            ),
            ("Desktops", "Next desktop".into(), "virtual workspace right", ic::DESKTOPS, Command::DesktopDelta(1)),
            ("Desktops", "Previous desktop".into(), "virtual workspace left", ic::DESKTOPS, Command::DesktopDelta(-1)),
        ];
        for i in 0..s.desktops.count {
            all.push((
                "Desktops",
                format!("Switch to desktop {}", i + 1),
                "virtual workspace go",
                ic::DESKTOPS,
                Command::Desktop(i),
            ));
        }
        for t in Theme::ALL {
            all.push((
                "Theme",
                format!("Theme: {}", t.label()),
                "color scheme appearance look",
                ic::THEME,
                Command::Theme(t),
            ));
        }
        for lang in &s.keyboard.langs {
            all.push((
                "Keyboard",
                format!("Input language: {} ({})", lang.name, lang.layout),
                "keyboard layout switch language",
                ic::KEYBOARD,
                Command::Language(lang.hkl),
            ));
        }
        if let Some(jp) = s.keyboard.langs.iter().find(|l| l.ime) {
            let on = !(s.keyboard.ime_on && crate::sys::keyboard::is_japanese(s.keyboard.current));
            let label = if on { "Japanese input: switch to あ" } else { "Japanese input: switch to A" };
            all.push((
                "Keyboard",
                label.into(),
                "ime japanese hiragana kana toggle",
                ic::KEYBOARD,
                Command::Ime { hkl: jp.hkl, on },
            ));
        }
        all.extend([
            (
                "caelum",
                "Toggle translucent bar on this screen".to_string(),
                "transparent blur bar",
                ic::THEME,
                Command::ToggleTranslucent,
            ),
            ("caelum", "Restart caelum".into(), "reload relaunch", ic::RESTART, Command::RestartCaelum),
            ("caelum", "Quit caelum".into(), "exit close stop", ic::CLOSE, Command::QuitCaelum),
        ]);

        let current_theme = theme::current();
        let mut scored: Vec<(i32, usize, Item)> = all
            .into_iter()
            .enumerate()
            .filter_map(|(order, (category, title, keywords, glyph, cmd))| {
                let sc = best(q, &title, keywords).or_else(|| best(q, category, "").map(|s| s - KEYWORD_PENALTY))?;
                let key = format!("cmd:{title}");
                let active = match cmd {
                    Command::Theme(t) => t == current_theme,
                    Command::Language(hkl) => hkl == s.keyboard.current,
                    Command::Desktop(i) => i == s.desktops.current,
                    _ => false,
                };
                let subtitle = if active { format!("{category}  ·  current") } else { category.to_string() };
                let bonus = if q.is_empty() { 0 } else { usage_bonus(s, &key) };
                Some((
                    sc + bonus,
                    order,
                    Item { title, subtitle, glyph: Glyph::Icon(glyph), action: Action::Run(cmd), usage_key: Some(key) },
                ))
            })
            .collect();
        // empty query: everything in its natural order
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut out: Vec<Item> = scored.into_iter().map(|(_, _, i)| i).collect();
        out.extend(
            [
                ("Open caelum's config folder", crate::config::dir()),
                ("Edit config.toml", crate::config::dir().join("config.toml")),
            ]
            .into_iter()
            .filter(|(title, _)| q.is_empty() || best(q, title, "folder files config settings").is_some())
            .map(|(title, path)| Item {
                title: title.into(),
                subtitle: "caelum".into(),
                glyph: Glyph::Icon(if title.starts_with("Edit") { ic::EDIT } else { ic::FOLDER }),
                action: Action::Open(path.to_string_lossy().into_owned()),
                usage_key: None,
            }),
        );
        out
    }
}
