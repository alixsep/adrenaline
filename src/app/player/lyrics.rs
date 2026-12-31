use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adrenaline::domain::track::Track;
use adrenaline::lyrics::{Lyrics, online};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::errors::report;
use crate::session::{Session, with_session};
use crate::{App, LyricsState, LyricsText, Page, Shell};

const FOLLOWING_INTERVAL: Duration = Duration::from_millis(40);
const HEADSTART: Duration = Duration::from_millis(100);
const PAUSE_BETWEEN_WORDS: &str = "· · ·";

#[derive(Default)]
pub struct LyricsView {
    song: RefCell<Option<PathBuf>>,
    lyrics: RefCell<Option<Lyrics>>,
    timer: Timer,
}

impl Session {
    pub fn connect_lyrics(self: &Rc<Self>, app: &App) {
        let page = app.global::<LyricsText>();
        page.on_opened(self.on(|session| {
            session.refresh_lyrics();
            session.show_current_line(None);
            session.follow_lyrics();
        }));
        page.on_look_online(self.on(Self::look_for_lyrics));
        page.on_seek(self.on_row(|session, row| {
            if let Some(Lyrics::Timed(lines)) = &*session.lyrics.lyrics.borrow() {
                let start = lines[row].start;
                session.control(|player| player.seek(start));
            }
        }));
    }

    pub fn refresh_lyrics(&self) {
        let current = self.player.borrow().current().cloned();
        let path = current.as_ref().map(|track| track.path.clone());
        if !self.shows_lyrics() || *self.lyrics.song.borrow() == path {
            return;
        }
        *self.lyrics.song.borrow_mut() = path;
        self.show_lyrics(None, LyricsState::Loading);
        let Some(track) = current else { return };
        let library = self.library();
        std::thread::spawn(move || {
            let saved = library.store().and_then(|store| store.lyrics(&track.path));
            let lyrics = report("lyrics", saved)
                .flatten()
                .and_then(|text| Lyrics::parse(&text))
                .or_else(|| Lyrics::beside_or_inside(&track.path));
            with_session(move |session| {
                let is_timed = matches!(lyrics, Some(Lyrics::Timed(_)));
                if session.has_lyrics_open_for(&track) {
                    session.show_lyrics(lyrics, LyricsState::Ready);
                    if !is_timed && session.settings.borrow().online_lyrics {
                        session.look_for_lyrics();
                    }
                }
            });
        });
    }

    fn look_for_lyrics(&self) {
        let Some(track) = self.player.borrow().current().cloned() else {
            return;
        };
        self.set_lyrics_state(LyricsState::Searching);
        let library = self.library();
        std::thread::spawn(move || {
            let found = report("online lyrics", online::find(&track));
            let state = match &found {
                None => LyricsState::Offline,
                Some(None) => LyricsState::NotFound,
                Some(Some(_)) => LyricsState::Ready,
            };
            let text = found.flatten();
            if let Some(text) = &text {
                let saved = library
                    .store()
                    .and_then(|store| store.save_lyrics(&track.path, text));
                report("lyrics", saved);
            }
            with_session(move |session| {
                if !session.has_lyrics_open_for(&track) {
                    return;
                }
                match text.and_then(|text| Lyrics::parse(&text)) {
                    Some(lyrics) => session.show_lyrics(Some(lyrics), state),
                    None => session.set_lyrics_state(state),
                }
            });
        });
    }

    fn has_lyrics_open_for(&self, track: &Arc<Track>) -> bool {
        self.lyrics.song.borrow().as_ref() == Some(&track.path)
    }

    fn shows_lyrics(&self) -> bool {
        self.app.upgrade().is_some_and(|app| {
            let shell = app.global::<Shell>();
            match shell.get_mini() {
                true => shell.get_words_open(),
                false => shell.get_deck_open() || shell.get_page() == Page::Lyrics,
            }
        })
    }

    fn show_lyrics(&self, lyrics: Option<Lyrics>, state: LyricsState) {
        if let Some(app) = self.app.upgrade() {
            let page = app.global::<LyricsText>();
            let lines: Vec<SharedString> = match &lyrics {
                Some(Lyrics::Timed(lines)) => lines
                    .iter()
                    .map(|line| match line.text.as_str() {
                        "" => PAUSE_BETWEEN_WORDS.into(),
                        words => words.into(),
                    })
                    .collect(),
                Some(Lyrics::Plain(lines)) => lines.iter().map(SharedString::from).collect(),
                None => Vec::new(),
            };
            page.set_timed(matches!(lyrics, Some(Lyrics::Timed(_))));
            page.set_current(-1);
            page.set_lines(ModelRc::new(VecModel::from(lines)));
        }
        *self.lyrics.lyrics.borrow_mut() = lyrics;
        self.set_lyrics_state(state);
        self.follow_lyrics();
    }

    fn set_lyrics_state(&self, state: LyricsState) {
        if let Some(app) = self.app.upgrade() {
            app.global::<LyricsText>().set_state(state);
        }
    }

    pub fn follow_lyrics(&self) {
        if !self.shows_lyrics() {
            self.lyrics.timer.stop();
            return;
        }
        if !self.player.borrow().is_playing() {
            self.lyrics.timer.stop();
        } else if !self.lyrics.timer.running() {
            self.lyrics
                .timer
                .start(TimerMode::Repeated, FOLLOWING_INTERVAL, || {
                    with_session(Session::follow_lyrics)
                });
        }
        let position = self.player.borrow().position_now() + HEADSTART;
        let lyrics = self.lyrics.lyrics.borrow();
        let line = lyrics.as_ref().and_then(|lyrics| lyrics.line_at(position));
        self.show_current_line(line);
    }

    fn show_current_line(&self, line: Option<usize>) {
        if let Some(app) = self.app.upgrade() {
            let page = app.global::<LyricsText>();
            let line = line.map_or(-1, |line| line as i32);
            if page.get_current() != line {
                page.set_glides(page.get_current() >= 0);
                page.set_current(line);
            }
        }
    }
}
