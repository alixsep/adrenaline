use std::sync::Arc;

use adrenaline::domain::queue::Repeat;
use adrenaline::domain::track::Track;
use adrenaline::playback::player::Player;

use crate::autostart;
use crate::errors::report;
use crate::player::bedtime::Bedtime;
use crate::playlists::Shelf;
use crate::session::Session;
use crate::system::TrayIcon;

pub type Act = Arc<dyn Fn(&Session) + Send + Sync>;

#[cfg_attr(windows, expect(dead_code, reason = "its menus show no icons"))]
pub enum Entry {
    Separator,
    Action {
        label: String,
        icon: &'static str,
        act: Act,
    },
    Switch {
        label: &'static str,
        icon: &'static str,
        is_on: bool,
        act: Act,
    },
    Choice {
        label: &'static str,
        icon: &'static str,
        options: Vec<(String, Act)>,
        chosen: usize,
    },
    Menu {
        label: &'static str,
        icon: &'static str,
        entries: Vec<Entry>,
    },
}

pub struct Tray {
    icon: TrayIcon,
    contents: Contents,
}

#[derive(Clone, PartialEq)]
struct Contents {
    playback: Playback,
    playlists: Vec<(Shelf, String)>,
    newer_version: Option<String>,
}

#[derive(Clone, PartialEq)]
struct Playback {
    song: String,
    is_playing: bool,
    is_shuffled: bool,
    repeat: Repeat,
    bedtime: Bedtime,
}

impl Tray {
    fn show(&mut self, contents: Contents) {
        if self.contents != contents {
            self.icon.show(contents.title(), contents.menu());
            self.contents = contents;
        }
    }
}

impl Contents {
    fn title(&self) -> String {
        match self.playback.song.as_str() {
            "" => "Adrenaline".into(),
            song => song.into(),
        }
    }

    fn menu(&self) -> Vec<Entry> {
        let playback = &self.playback;
        let (toggle, toggle_icon) = match playback.is_playing {
            true => ("Pause", "media-playback-pause"),
            false => ("Play", "media-playback-start"),
        };
        let mut menu = Vec::new();
        if let Some(version) = &self.newer_version {
            menu.push(action(
                &format!("Update to {version} and restart"),
                "system-software-update",
                Session::install_update,
            ));
            menu.push(Entry::Separator);
        }
        if !playback.song.is_empty() {
            menu.push(action(
                &playback.song,
                "adrenaline-symbolic",
                Session::show_window,
            ));
            menu.push(Entry::Separator);
        }
        let playlists = self.playlists.iter().map(|&(shelf, ref name)| {
            action(name, "", move |session| {
                session.play(&session.songs_on(shelf), false)
            })
        });
        menu.extend([
            action(toggle, toggle_icon, Session::play_or_pause),
            action("Next song", "media-skip-forward", |session| {
                session.control(Player::skip_forward)
            }),
            action("Previous song", "media-skip-backward", |session| {
                session.control(Player::skip_backward)
            }),
            Entry::Separator,
            Entry::Menu {
                label: "Play a playlist",
                icon: "view-media-playlist",
                entries: playlists.collect(),
            },
            Entry::Switch {
                label: "Shuffle",
                icon: "media-playlist-shuffle",
                is_on: playback.is_shuffled,
                act: Arc::new(|session| session.control(Player::toggle_shuffle)),
            },
            choice(
                "Repeat",
                "media-playlist-repeat",
                &[Repeat::Off, Repeat::All, Repeat::One],
                playback.repeat,
                |repeat| match repeat {
                    Repeat::Off => "Off".into(),
                    Repeat::All => "Everything".into(),
                    Repeat::One => "This song".into(),
                },
                |session, repeat| session.control(|player| player.set_repeat(repeat)),
            ),
            choice(
                "Stop playing",
                "player-time",
                &Bedtime::CHOICES,
                playback.bedtime,
                Bedtime::label,
                Session::set_bedtime,
            ),
            Entry::Separator,
            action("Open Adrenaline", "window", Session::show_window),
            action("Mini player", "window-restore", Session::show_mini),
            action("Quit", "application-exit", Session::quit),
        ]);
        menu
    }
}

fn action(
    label: &str,
    icon: &'static str,
    act: impl Fn(&Session) + Send + Sync + 'static,
) -> Entry {
    Entry::Action {
        label: label.into(),
        icon,
        act: Arc::new(act),
    }
}

fn choice<T: Copy + PartialEq + Send + Sync + 'static>(
    label: &'static str,
    icon: &'static str,
    choices: &[T],
    chosen: T,
    name: impl Fn(T) -> String,
    choose: fn(&Session, T),
) -> Entry {
    let option = |&choice: &T| {
        let act: Act = Arc::new(move |session| choose(session, choice));
        (name(choice), act)
    };
    Entry::Choice {
        label,
        icon,
        options: choices.iter().map(option).collect(),
        chosen: choices
            .iter()
            .position(|&choice| choice == chosen)
            .unwrap_or_default(),
    }
}

impl Session {
    pub fn show_tray(&self) {
        let is_wanted = self.settings.borrow().keeps_playing_when_closed
            || autostart::starts_in_tray()
            || autostart::is_on();
        let mut tray = self.tray.borrow_mut();
        if !is_wanted {
            *tray = None;
        } else if tray.is_none() {
            let contents = Contents {
                playback: self.playback_for_tray(),
                playlists: self.playlists_for_tray(),
                newer_version: self.newer_version(),
            };
            let icon = TrayIcon::new(&self.icons, contents.title(), contents.menu());
            *tray = report("tray", icon).map(|icon| Tray { icon, contents });
        }
    }

    pub fn is_in_tray(&self) -> bool {
        self.tray.borrow().is_some()
    }

    pub fn show_playback_in_tray(&self) {
        if let Some(tray) = self.tray.borrow_mut().as_mut() {
            tray.show(Contents {
                playback: self.playback_for_tray(),
                newer_version: self.newer_version(),
                ..tray.contents.clone()
            });
        }
    }

    pub fn show_playlists_in_tray(&self) {
        if let Some(tray) = self.tray.borrow_mut().as_mut() {
            tray.show(Contents {
                playlists: self.playlists_for_tray(),
                ..tray.contents.clone()
            });
        }
    }

    fn playback_for_tray(&self) -> Playback {
        let player = self.player.borrow();
        Playback {
            song: player.current().map(describe).unwrap_or_default(),
            is_playing: player.is_playing(),
            is_shuffled: player.is_shuffled(),
            repeat: player.repeat(),
            bedtime: self.bedtime(),
        }
    }

    fn playlists_for_tray(&self) -> Vec<(Shelf, String)> {
        let shelves = self.shelves.borrow();
        shelves
            .shown()
            .filter(|&shelf| !self.songs_on(shelf).is_empty())
            .map(|shelf| (shelf, shelves.name_of(shelf).to_owned()))
            .collect()
    }

    pub fn quit_unless_in_tray(&self) {
        if !self.settings.borrow().keeps_playing_when_closed || !self.is_in_tray() {
            report("quit", slint::quit_event_loop());
        }
    }

    fn quit(&self) {
        if self.may_close() {
            report("quit", slint::quit_event_loop());
        } else {
            self.show_window();
        }
    }
}

fn describe(song: &Arc<Track>) -> String {
    format!("{} · {}", song.tags.title, song.tags.artists.join(", "))
}
