use std::rc::Rc;
use std::sync::Arc;

use adrenaline::domain::track::Track;
use adrenaline::playlists::Content;
use slint::ComponentHandle;

use crate::player::up_next::ids_of;
use crate::playlists::{Shelf, paths_of};
use crate::session::Session;
use crate::wording::song_count;
use crate::{App, Drag, DragSource};

#[derive(Default)]
pub struct Dragged {
    songs: Vec<Arc<Track>>,
    queue_row: Option<usize>,
}

enum Target {
    NewPlaylist,
    Playlist(usize),
    OpenPlaylist(usize),
    UpNext(usize),
}

impl Session {
    pub fn connect_drag_and_drop(self: &Rc<Self>, app: &App) {
        let drag = app.global::<Drag>();
        let session = self.clone();
        drag.on_begin(move |source, row| session.pick_up(source, row as usize).into());
        drag.on_drop(self.on(|session| {
            if let Some(target) = session
                .app
                .upgrade()
                .and_then(|app| target_of(&app.global::<Drag>()))
            {
                session.drop_on(target);
            }
        }));
    }

    fn pick_up(&self, source: DragSource, row: usize) -> String {
        let songs = match source {
            DragSource::Songs => self.songs.selected(),
            DragSource::Album => self.songs_of_group(row),
            DragSource::Queue => self.up_next.get(row).into_iter().collect(),
        };
        let label = match songs.as_slice() {
            [song] => song.tags.title.clone(),
            songs => song_count(songs.len()),
        };
        let queue_row = (source == DragSource::Queue).then_some(row);
        *self.dragged.borrow_mut() = Dragged { songs, queue_row };
        label
    }

    fn drop_on(&self, target: Target) {
        let Dragged { songs, queue_row } = self.dragged.take();
        if songs.is_empty() {
            return;
        }
        match (target, queue_row) {
            (Target::NewPlaylist, _) => {
                self.create_playlist("New playlist", Content::Songs(paths_of(&songs)))
            }
            (Target::Playlist(row), _) => {
                let shelf = self.shelves.borrow().at(row);
                if let Some(Shelf::Own(id)) = shelf {
                    self.add_to_playlist(id, &songs, None);
                }
            }
            (Target::OpenPlaylist(row), queue_row) => {
                let before = self.songs.get(row);
                match self.open_manual_playlist() {
                    Some(id) if queue_row.is_none() => {
                        self.move_in_playlist(id, &songs, before.as_deref())
                    }
                    Some(id) => self.add_to_playlist(id, &songs, before.as_deref()),
                    None => {}
                }
            }
            (Target::UpNext(row), Some(from)) => {
                let to = if row > from { row - 1 } else { row };
                self.control(|player| player.move_upcoming(from, to));
            }
            (Target::UpNext(row), None) => {
                self.control(|player| player.insert_upcoming(row, &ids_of(&songs)));
            }
        }
    }
}

fn target_of(drag: &Drag) -> Option<Target> {
    if drag.get_new_playlist() {
        return Some(Target::NewPlaylist);
    }
    match (drag.get_playlist(), drag.get_song(), drag.get_queue()) {
        (row @ 0.., _, _) => Some(Target::Playlist(row as usize)),
        (_, row @ 0.., _) => Some(Target::OpenPlaylist(row as usize)),
        (_, _, row @ 0..) => Some(Target::UpNext(row as usize)),
        _ => None,
    }
}
