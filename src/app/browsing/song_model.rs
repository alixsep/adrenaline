use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adrenaline::clock::seconds_now;
use adrenaline::domain::track::{Track, TrackId};
use adrenaline::library::catalog::Catalog;
use adrenaline::library::store::FileStamp;
use slint::{Model, ModelNotify, ModelTracker};

use crate::SongRow;
use crate::covers::Covers;

pub struct SongModel {
    songs: RefCell<Vec<Arc<Track>>>,
    selected: RefCell<HashSet<TrackId>>,
    anchor: Cell<usize>,
    cursor: Cell<usize>,
    current: Cell<Option<TrackId>>,
    covers: Rc<Covers>,
    cover_size: Cell<f32>,
    notify: ModelNotify,
}

impl SongModel {
    pub fn new(covers: Rc<Covers>, cover_size: f32) -> Self {
        Self {
            songs: RefCell::default(),
            selected: RefCell::default(),
            anchor: Cell::default(),
            cursor: Cell::default(),
            current: Cell::default(),
            covers,
            cover_size: Cell::new(cover_size),
            notify: ModelNotify::default(),
        }
    }

    pub fn show(&self, songs: Vec<Arc<Track>>) {
        let shown: HashSet<TrackId> = songs.iter().map(|song| song.id).collect();
        self.selected.borrow_mut().retain(|id| shown.contains(id));
        let pointed_at = self.id_at(self.cursor.get());
        *self.songs.borrow_mut() = songs;
        if let Some(row) = pointed_at.and_then(|id| self.row_of(id)) {
            self.anchor.set(row);
            self.cursor.set(row);
        }
        self.notify.reset();
    }

    /// The files count too: a list that keeps an outdated song asks for its outdated cover.
    pub fn is_showing(&self, songs: &[Arc<Track>]) -> bool {
        let file_of = |song: &Arc<Track>| (song.id, FileStamp::from(&**song));
        self.songs
            .borrow()
            .iter()
            .map(file_of)
            .eq(songs.iter().map(file_of))
    }

    pub fn resize_covers(&self, size: f32) {
        if self.cover_size.replace(size) != size {
            self.notify.reset();
        }
    }

    pub fn set_current(&self, current: Option<TrackId>) -> bool {
        let previous = self.current.replace(current);
        if previous != current {
            self.refresh_rows(|song| [previous, current].contains(&Some(song.id)));
        }
        previous != current
    }

    pub fn update(&self, catalog: &Catalog, ids: &[TrackId]) {
        for shown in self.songs.borrow_mut().iter_mut() {
            if let Some(changed) = catalog.get(shown.id).filter(|_| ids.contains(&shown.id)) {
                *shown = changed.clone();
            }
        }
        self.refresh_rows(|shown| ids.contains(&shown.id));
    }

    pub fn renew_covers(&self) {
        self.refresh_rows(|_| true);
    }

    pub fn cover_loaded(&self, path: &Path) {
        self.refresh_rows(|song| song.is_at(path));
    }

    pub fn is_among_first(&self, path: &Path, count: usize) -> bool {
        self.songs
            .borrow()
            .iter()
            .take(count)
            .any(|song| song.is_at(path))
    }

    pub fn press(&self, row: usize, toggle: bool, extend: bool) {
        let Some(id) = self.id_at(row) else { return };
        if extend {
            self.extend_to(row);
        } else if toggle {
            let mut selected = self.selected.borrow().clone();
            if !selected.remove(&id) {
                selected.insert(id);
            }
            self.select(selected);
            self.anchor.set(row);
        } else if !self.selected.borrow().contains(&id) {
            self.select_only(row);
        }
        self.cursor.set(row);
    }

    pub fn select_only(&self, row: usize) {
        self.select(self.id_at(row).into_iter().collect());
        self.anchor.set(row);
        self.cursor.set(row);
    }

    pub fn select_all(&self) {
        self.select(self.ids().into_iter().collect());
    }

    pub fn move_cursor(&self, rows: isize, extend: bool, start: usize) -> usize {
        let last = self.row_count().saturating_sub(1);
        let nothing_selected = self.selected.borrow().is_empty();
        let from = if nothing_selected {
            start
        } else {
            self.cursor.get().saturating_add_signed(rows)
        };
        let row = from.min(last);
        if extend {
            self.extend_to(row);
            self.cursor.set(row);
        } else {
            self.select_only(row);
        }
        row
    }

    fn extend_to(&self, row: usize) {
        let (first, last) = (self.anchor.get().min(row), self.anchor.get().max(row));
        let ids = self.ids();
        self.select(ids.into_iter().take(last + 1).skip(first).collect());
    }

    fn select(&self, selected: HashSet<TrackId>) {
        let previous = self.selected.replace(selected);
        let changed: HashSet<TrackId> = previous
            .symmetric_difference(&self.selected.borrow())
            .copied()
            .collect();
        self.refresh_rows(|song| changed.contains(&song.id));
    }

    pub fn selected(&self) -> Vec<Arc<Track>> {
        let selected = self.selected.borrow();
        self.songs
            .borrow()
            .iter()
            .filter(|song| selected.contains(&song.id))
            .cloned()
            .collect()
    }

    pub fn cursor(&self) -> usize {
        self.cursor.get()
    }

    pub fn get(&self, row: usize) -> Option<Arc<Track>> {
        self.songs.borrow().get(row).cloned()
    }

    fn id_at(&self, row: usize) -> Option<TrackId> {
        self.songs.borrow().get(row).map(|song| song.id)
    }

    pub fn ids(&self) -> Vec<TrackId> {
        self.songs.borrow().iter().map(|song| song.id).collect()
    }

    pub fn row_of(&self, id: TrackId) -> Option<usize> {
        self.songs.borrow().iter().position(|song| song.id == id)
    }

    pub fn total_duration(&self) -> Duration {
        self.songs
            .borrow()
            .iter()
            .map(|song| song.audio.duration)
            .sum()
    }

    fn refresh_rows(&self, is_changed: impl Fn(&Track) -> bool) {
        let rows: Vec<usize> = {
            let songs = self.songs.borrow();
            songs
                .iter()
                .enumerate()
                .filter(|(_, song)| is_changed(song))
                .map(|(row, _)| row)
                .collect()
        };
        for row in rows {
            self.notify.row_changed(row);
        }
    }
}

impl Model for SongModel {
    type Data = SongRow;

    fn row_count(&self) -> usize {
        self.songs.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<SongRow> {
        let song = self.get(row)?;
        let cover = self.covers.sized(&song, self.cover_size.get());
        let plays = song.statistics.play_count;
        Some(SongRow {
            number: (row + 1).to_string().into(),
            title: song.tags.title.as_str().into(),
            artist: song.tags.artists.join(", ").into(),
            album: song.tags.album.as_str().into(),
            genre: song
                .tags
                .genres
                .first()
                .map(String::as_str)
                .unwrap_or_default()
                .into(),
            year: song
                .tags
                .year
                .map(|year| year.to_string())
                .unwrap_or_default()
                .into(),
            added: ago(song.added).into(),
            plays: if plays == 0 {
                "".into()
            } else {
                plays.to_string().into()
            },
            duration: clock(song.audio.duration).into(),
            rating: song.statistics.rating.into(),
            current: self.current.get() == Some(song.id),
            selected: self.selected.borrow().contains(&song.id),
            has_cover: cover.is_some(),
            cover: cover.unwrap_or_default(),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

fn ago(moment: i64) -> String {
    let days = (seconds_now() - moment).max(0) / (24 * 60 * 60);
    let plural = |count: i64, unit: &str| match count {
        1 => format!("1 {unit} ago"),
        _ => format!("{count} {unit}s ago"),
    };
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=30 => plural(days, "day"),
        31..=364 => plural(days / 30, "month"),
        _ => plural(days / 365, "year"),
    }
}

pub fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}
