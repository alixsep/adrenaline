use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use adrenaline::domain::track::{Track, TrackId};
use adrenaline::library::catalog::{Order, Scope, SortKey};
use slint::platform::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::player::up_next::ids_of;
use crate::session::Session;
use crate::wording::song_count;
use crate::{Songs, SortColumn};

const BEST_RATING: u8 = 5;
const HEADER_COVER: f32 = 84.0;
const HEADER_COVERS: usize = 4;
const PAGE_OF_ROWS: isize = 15;
const ROWS_ABOVE_CURRENT: usize = 5;
pub const HEADER_REACH: usize = 60;

const COLUMNS: [(SortColumn, SortKey); 10] = [
    (SortColumn::Position, SortKey::Position),
    (SortColumn::Title, SortKey::Title),
    (SortColumn::Artist, SortKey::Artist),
    (SortColumn::Album, SortKey::Album),
    (SortColumn::Genre, SortKey::Genre),
    (SortColumn::Year, SortKey::Year),
    (SortColumn::Plays, SortKey::Plays),
    (SortColumn::Duration, SortKey::Duration),
    (SortColumn::Added, SortKey::Added),
    (SortColumn::Rating, SortKey::Rating),
];
const MOST_FIRST: [SortKey; 3] = [SortKey::Plays, SortKey::Added, SortKey::Rating];

impl Session {
    pub fn shown_songs(&self) -> Vec<Arc<Track>> {
        (0..self.songs.row_count())
            .filter_map(|row| self.songs.get(row))
            .collect()
    }

    pub fn handle_song_key(&self, key: &SharedString, extend: bool, control: bool) {
        let is = |wanted: Key| *key == SharedString::from(wanted);
        let step = match () {
            _ if is(Key::UpArrow) => Some(-1),
            _ if is(Key::DownArrow) => Some(1),
            _ if is(Key::PageUp) => Some(-PAGE_OF_ROWS),
            _ if is(Key::PageDown) => Some(PAGE_OF_ROWS),
            _ if is(Key::Home) => Some(isize::MIN),
            _ if is(Key::End) => Some(isize::MAX),
            _ => None,
        };
        if let Some(rows) = step {
            let top_of_view = self.places.row(&self.view.borrow().place_of_songs()).ceil();
            let row = self.songs.move_cursor(rows, extend, top_of_view as usize);
            if let Some(app) = self.app.upgrade() {
                app.global::<Songs>().invoke_reveal(row as i32, false);
            }
        } else if is(Key::Return) && !self.songs.selected().is_empty() {
            self.play_from(self.songs.cursor());
        } else if is(Key::Delete) {
            let songs = self.songs.selected();
            match self.open_manual_playlist() {
                Some(_) => self.take_out_of_playlist(&songs),
                None => self.ask_to_delete(&songs),
            }
        } else if control && key == "a" {
            self.songs.select_all();
        } else if let Some(rating) = rating_of(key).filter(|_| control) {
            self.rate(&self.songs.selected(), rating);
        }
    }

    pub fn rate(&self, songs: &[Arc<Track>], rating: u8) {
        let paths: Vec<&Path> = songs.iter().map(|song| song.path.as_path()).collect();
        let saved = self.with_store("rating", |store| store.set_rating(&paths, rating));
        if saved.is_some() {
            self.show_changed(&ids_of(songs), |song| song.statistics.rating = rating);
            self.show_playback();
            self.refresh_playlists();
        }
    }

    pub fn show_changed(&self, ids: &[TrackId], change: impl Fn(&mut Track)) {
        self.use_catalog(self.catalog().with_changed(ids, change));
        self.songs.update(&self.catalog(), ids);
    }

    pub fn start_at_current_song(&self) {
        if let Some(row) = self.row_of_current_song() {
            let place = self.view.borrow().place_of_songs();
            self.places.set_if_new(&place, start_of_songs(row));
        }
    }

    pub fn row_of_current_song(&self) -> Option<usize> {
        let id = self.player.borrow().current()?.id;
        self.songs.row_of(id)
    }

    pub fn play_from(&self, row: usize) {
        self.control(|player| player.play_all(&self.songs.ids(), Some(row)));
    }

    pub fn sort_by(&self, column: SortColumn) {
        let sorted_by = COLUMNS.iter().find(|(shown, _)| *shown == column);
        let Some(&(_, key)) = sorted_by else { return };
        let mut view = self.view.borrow_mut();
        let descending = match view.order.key == key {
            _ if key == SortKey::Position => false,
            true => !view.order.descending,
            false => MOST_FIRST.contains(&key),
        };
        view.order = Order { key, descending };
        drop(view);
        self.refresh_songs();
    }

    pub fn refresh_songs(&self) {
        let scope = self.scope();
        let view = self.view.borrow();
        let search = if view.grouping().is_some() {
            ""
        } else {
            &view.search
        };
        self.songs
            .show(view.catalog.select(search, view.order, &scope));
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let songs = app.global::<Songs>();
        songs.set_place(view.place_of_songs().into());
        songs.set_count(self.songs.row_count() as i32);
        songs.set_summary(summary(self.songs.row_count(), self.songs.total_duration()).into());
        songs.set_reorderable(matches!(scope, Scope::Songs(_)));
        songs.set_descending(view.order.descending);
        let sorted_by = COLUMNS.iter().find(|(_, key)| *key == view.order.key);
        songs.set_sorted_by(sorted_by.map_or(SortColumn::Position, |(column, _)| *column));
        let open = view.open_group.clone();
        drop(view);
        self.show_open_group(&app, open.as_ref());
        self.show_header_covers();
        self.show_current_rows();
    }

    pub fn show_header_covers(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let view = self.view.borrow();
        let has_header = view.shelf.is_some() || view.is_index();
        let mut albums = HashSet::new();
        let songs = if has_header {
            self.shown_songs()
        } else {
            Vec::new()
        };
        let covers = songs
            .iter()
            .filter(|song| albums.insert(song.tags.album.as_str()))
            .take(HEADER_COVERS)
            .filter_map(|song| self.covers.sized(song, HEADER_COVER));
        app.global::<Songs>()
            .set_header_covers(ModelRc::new(VecModel::from_iter(covers)));
    }
}

pub fn start_of_songs(row: usize) -> f32 {
    row.saturating_sub(ROWS_ABOVE_CURRENT) as f32
}

pub fn summary(count: usize, total: Duration) -> String {
    let hours = total.as_secs() / 3600;
    let minutes = total.as_secs() / 60 % 60;
    match (count, hours) {
        (0, _) => String::new(),
        (_, 0) => format!("{}, {minutes} min", song_count(count)),
        _ => format!("{}, {hours} h {minutes} min", song_count(count)),
    }
}

fn rating_of(key: &str) -> Option<u8> {
    key.parse().ok().filter(|rating| *rating <= BEST_RATING)
}
