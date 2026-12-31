use std::rc::Rc;
use std::sync::Arc;

use adrenaline::domain::track::{Track, TrackId};
use adrenaline::playback::player::Player;
use adrenaline::playlists::Content;
use slint::ComponentHandle;

use crate::session::Session;
use crate::wording::song_count;
use crate::{App, Queue};

const MOST_SUGGESTIONS: usize = 50;

impl Session {
    pub fn connect_up_next(self: &Rc<Self>, app: &App) {
        let queue = app.global::<Queue>();
        queue.on_play(
            self.on_row(|session, row| session.control(|player| player.play_upcoming(row))),
        );
        queue.on_remove(
            self.on_row(|session, row| session.control(|player| player.remove_upcoming(row))),
        );
        let lists = [self.up_next.clone(), self.suggestions.clone()];
        queue.on_covers_resized(move |size| {
            lists.iter().for_each(|list| list.resize_covers(size));
        });
        queue.on_play_suggestion(self.on_row(|session, row| {
            let songs = session.suggestions.ids();
            session.control(|player| player.play_all(&songs, Some(row)));
        }));
        queue.on_clear(self.on(|session| session.control(Player::clear_upcoming)));
        queue.on_save(self.on(|session| {
            let player = session.player.borrow();
            let songs = player
                .current()
                .cloned()
                .into_iter()
                .chain(player.upcoming());
            let paths = songs.map(|song| song.path.clone()).collect();
            drop(player);
            session.create_playlist("New playlist", Content::Songs(paths));
        }));
    }

    pub fn refresh_up_next(&self) {
        let upcoming = self.player.borrow().upcoming();
        self.refresh_suggestions(upcoming.is_empty());
        if self.up_next.is_showing(&upcoming) {
            return;
        }
        if let Some(app) = self.app.upgrade() {
            app.global::<Queue>().set_summary(match upcoming.len() {
                0 => "".into(),
                count => song_count(count).into(),
            });
        }
        self.up_next.show(upcoming);
    }

    fn refresh_suggestions(&self, are_wanted: bool) {
        let current = self.player.borrow().current().cloned();
        let songs = current
            .filter(|_| are_wanted)
            .map(|song| self.catalog().related_to(&song, MOST_SUGGESTIONS))
            .unwrap_or_default();
        if !self.suggestions.is_showing(&songs) {
            self.suggestions.show(songs);
        }
    }

    pub fn play(&self, songs: &[Arc<Track>], shuffled: bool) {
        if songs.is_empty() {
            return;
        }
        let ids = ids_of(songs);
        let start = shuffled.then(|| fastrand::usize(..ids.len()));
        self.control(|player| {
            if shuffled && !player.is_shuffled() {
                player.toggle_shuffle();
            }
            player.play_all(&ids, start);
        });
    }

    pub fn play_next(&self, songs: &[Arc<Track>]) {
        self.control(|player| player.play_next(&ids_of(songs)));
        self.notify(&format!("{} up next", song_count(songs.len())));
    }

    pub fn play_later(&self, songs: &[Arc<Track>]) {
        self.control(|player| player.play_later(&ids_of(songs)));
        self.notify(&format!("{} added to the end", song_count(songs.len())));
    }
}

pub fn ids_of(songs: &[Arc<Track>]) -> Vec<TrackId> {
    songs.iter().map(|song| song.id).collect()
}
