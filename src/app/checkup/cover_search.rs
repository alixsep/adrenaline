use std::sync::Arc;

use adrenaline::domain::track::Track;
use adrenaline::editing::lookup::{self, SERVICE};
use adrenaline::library::artwork::embeddable;
use adrenaline::library::groups::{Group, Grouping, group};
use adrenaline::library::journal::PlannedChange;
use adrenaline::library::tags::{CoverEdit, TagEdit, read_cover};
use slint::ComponentHandle;

use crate::Checkup;
use crate::session::Session;
use crate::task::{Task, Wanted};
use crate::wording::song_count;

pub struct CoverSearch {
    _task: Task,
    changes: Vec<PlannedChange>,
    albums_left: usize,
}

type Picture = Arc<[u8]>;

impl Session {
    pub fn find_covers(&self) {
        let songs = self.checkup.borrow().without_cover();
        if songs.is_empty() || self.is_busy() {
            return;
        }
        let albums = group(Grouping::Album, &songs);
        let task = Task::default();
        let wanted = task.wanted();
        *self.cover_search.borrow_mut() = Some(CoverSearch {
            _task: task,
            changes: Vec::new(),
            albums_left: albums.len(),
        });
        self.show_cover_search();
        let catalog = self.catalog();
        std::thread::spawn(move || {
            let is_reachable = search(albums, catalog.groups(Grouping::Album), &wanted);
            wanted.with_session(move |session| session.finish_finding_covers(is_reachable));
        });
    }

    fn show_cover_search(&self) {
        let search = self.cover_search.borrow();
        if let Some(app) = self.app.upgrade() {
            app.global::<Checkup>().set_finding_covers(search.is_some());
        }
        self.set_busy(&match search.as_ref() {
            Some(search) => format!(
                "Looking for covers online. Found {}, albums left: {}",
                search.changes.len(),
                search.albums_left
            ),
            None => String::new(),
        });
    }

    fn album_searched(&self, album: &Group, cover: Option<Picture>) {
        if let Some(search) = self.cover_search.borrow_mut().as_mut() {
            search.albums_left -= 1;
            if let Some(cover) = cover {
                search.changes.extend(album.tracks.iter().map(|song| {
                    let edit = TagEdit {
                        cover: Some(CoverEdit::Replace(cover.clone())),
                        ..TagEdit::default()
                    };
                    PlannedChange {
                        original: song.path.clone(),
                        result: song.path.clone(),
                        edit,
                    }
                }));
            }
        }
        self.show_cover_search();
    }

    /// Adds what was found until now, also when the search is stopped early.
    pub fn finish_finding_covers(&self, is_reachable: bool) {
        let search = self.cover_search.borrow_mut().take();
        let changes = search.map(|search| search.changes).unwrap_or_default();
        self.show_cover_search();
        match changes.len() {
            0 if is_reachable => self.notify("No covers were found"),
            0 => self.notify(&format!("{SERVICE} does not answer right now")),
            count => {
                let summary = format!("Added a cover to {}", song_count(count));
                self.apply_changes(&summary, move || changes);
            }
        }
    }
}

/// Songs whose album already has a cover get that one, so only the other albums are looked up.
fn search(lacking: Vec<Group>, albums: &[Group], wanted: &Wanted) -> bool {
    let mut unknown = Vec::new();
    for album in lacking {
        let whole = albums.iter().find(|whole| whole.id == album.id);
        let songs = whole.map_or(&[][..], |whole| &whole.tracks);
        let shared = songs.iter().find_map(|song| read_cover(&song.path));
        match shared.and_then(embeddable) {
            Some(cover) => hand_over(album, Some(cover), wanted),
            None => unknown.push(album),
        }
    }
    for album in unknown {
        if !wanted.holds() {
            return true;
        }
        match lookup::find_album_cover(artist_of(&album.tracks[0]), &album.title) {
            Ok(cover) => hand_over(album, cover, wanted),
            Err(error) => {
                eprintln!("cover search: {error}");
                return false;
            }
        }
    }
    true
}

fn hand_over(album: Group, cover: Option<Vec<u8>>, wanted: &Wanted) {
    let cover = cover.map(Picture::from);
    wanted.with_session(move |session| session.album_searched(&album, cover));
}

fn artist_of(song: &Track) -> &str {
    song.tags.main_artists().first().map_or("", String::as_str)
}
