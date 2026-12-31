use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use adrenaline::clock::seconds_now;
use adrenaline::domain::track::{Track, TrackId};
use adrenaline::library::catalog::{Order, Scope, SortKey};
use adrenaline::library::recommendations::{HISTORY_NEEDED, Mix};
use adrenaline::playlists::{Content, Playlist, PlaylistId, m3u};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::browsing::NEWEST_FIRST;
use crate::dialogs::{self, Kind};
use crate::session::Session;
use crate::undo::UndoStep;
use crate::wording::song_count;
use crate::{App, Icons, Page, PlaylistRow, Playlists, Shell, Songs};

const IN_ORDER: Order = Order {
    key: SortKey::Position,
    descending: false,
};
const MOST_PLAYED: Order = Order {
    key: SortKey::Plays,
    descending: true,
};

const PLAYLIST_FILES: Kind = Kind {
    name: "Playlist",
    extensions: &["m3u8", "m3u"],
};

type IconOf = fn(&Icons) -> SharedString;

struct BuiltIn {
    icon: IconOf,
    name: &'static str,
    description: &'static str,
    songs: Source,
}

enum Source {
    Mix(Mix),
    Search(&'static str, Order),
}

const BUILT_IN: [BuiltIn; 6] = [
    BuiltIn {
        icon: |icons| icons.get_now(),
        name: "For right now",
        description: "What fits this hour",
        songs: Source::Mix(Mix::ForNow),
    },
    BuiltIn {
        icon: |icons| icons.get_again(),
        name: "On repeat",
        description: "Played again and again this month",
        songs: Source::Mix(Mix::OnRepeat),
    },
    BuiltIn {
        icon: |icons| icons.get_recent(),
        name: "Recently added",
        description: "",
        songs: Source::Search("added:30d", NEWEST_FIRST),
    },
    BuiltIn {
        icon: |icons| icons.get_rediscover(),
        name: "Rediscover",
        description: "Played a lot, but not in the last two months",
        songs: Source::Mix(Mix::Rediscover),
    },
    BuiltIn {
        icon: |icons| icons.get_most_played(),
        name: "Most played",
        description: "",
        songs: Source::Search("plays:>0", MOST_PLAYED),
    },
    BuiltIn {
        icon: |icons| icons.get_never_played(),
        name: "Never played",
        description: "",
        songs: Source::Search("plays:0", NEWEST_FIRST),
    },
];
const ALWAYS_SHOWN: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shelf {
    BuiltIn(usize),
    Own(PlaylistId),
}

pub struct Shelves {
    own: Vec<Playlist>,
    shows_all: bool,
    mixes: [Vec<TrackId>; Mix::ALL.len()],
}

impl Shelves {
    pub fn new(own: Vec<Playlist>, shows_all: bool) -> Self {
        Self {
            own,
            shows_all,
            mixes: Default::default(),
        }
    }

    fn built_in_rows(&self) -> usize {
        if self.shows_all {
            BUILT_IN.len()
        } else {
            ALWAYS_SHOWN
        }
    }

    pub fn at(&self, row: usize) -> Option<Shelf> {
        match row.checked_sub(self.built_in_rows()) {
            None => Some(Shelf::BuiltIn(row)),
            Some(row) => self.own.get(row).map(|playlist| Shelf::Own(playlist.id)),
        }
    }

    pub fn row_of(&self, shelf: Shelf) -> Option<usize> {
        self.shown().position(|shown| shown == shelf)
    }

    pub fn shown(&self) -> impl Iterator<Item = Shelf> {
        (0..).map_while(|row| self.at(row))
    }

    pub fn own(&self) -> &[Playlist] {
        &self.own
    }

    pub fn get(&self, id: PlaylistId) -> Option<&Playlist> {
        self.own.iter().find(|playlist| playlist.id == id)
    }

    pub fn scope_of(&self, shelf: Shelf) -> Scope {
        match shelf {
            Shelf::BuiltIn(index) => match BUILT_IN[index].songs {
                Source::Mix(mix) => Scope::Picked(self.mixes[mix as usize].clone()),
                Source::Search(query, _) => Scope::Smart(query.into()),
            },
            Shelf::Own(id) => match self.get(id).map(|playlist| playlist.content.clone()) {
                Some(Content::Songs(songs)) => Scope::Songs(songs),
                Some(Content::Smart(query)) => Scope::Smart(query),
                None => Scope::Songs(Vec::new()),
            },
        }
    }

    pub fn order_of(&self, shelf: Shelf) -> Order {
        match shelf {
            Shelf::BuiltIn(index) => match BUILT_IN[index].songs {
                Source::Mix(_) => IN_ORDER,
                Source::Search(_, order) => order,
            },
            Shelf::Own(id) => match self.get(id) {
                Some(playlist) if playlist.content.is_smart() => NEWEST_FIRST,
                _ => IN_ORDER,
            },
        }
    }

    fn icon_of(&self, shelf: Shelf) -> IconOf {
        match shelf {
            Shelf::BuiltIn(index) => BUILT_IN[index].icon,
            Shelf::Own(id) => match self.get(id) {
                Some(playlist) if playlist.content.is_smart() => |icons| icons.get_smart(),
                _ => |icons| icons.get_playlist(),
            },
        }
    }

    pub fn name_of(&self, shelf: Shelf) -> &str {
        match shelf {
            Shelf::BuiltIn(index) => BUILT_IN[index].name,
            Shelf::Own(id) => self
                .get(id)
                .map(|playlist| playlist.name.as_str())
                .unwrap_or_default(),
        }
    }
}

impl Session {
    pub fn connect_playlists(self: &Rc<Self>, app: &App) {
        let playlists = app.global::<Playlists>();
        playlists.on_select(self.on_row(|session, row| {
            let shelf = session.shelves.borrow().at(row);
            session.open_page(Page::Playlist, shelf);
        }));
        playlists.on_toggle_all(self.on(|session| {
            let shows_all = !session.shelves.borrow().shows_all;
            session.shelves.borrow_mut().shows_all = shows_all;
            session.settings.borrow_mut().appearance.all_playlists = shows_all;
            session.refresh_playlists();
        }));
        let session = self.clone();
        playlists.on_rename(move |row, name| {
            let shelf = session.shelves.borrow().at(row as usize);
            if let Some(Shelf::Own(id)) = shelf.filter(|_| !name.trim().is_empty()) {
                session.change_playlist(id, |playlist| playlist.name = name.trim().into());
            }
            session.set_renaming(None);
            session.focus_keys();
        });
        playlists.on_query_edited(self.on_text(|session, query| {
            let shelf = session.view.borrow().shelf;
            if let Some(Shelf::Own(id)) = shelf {
                session.change_playlist(id, |playlist| {
                    playlist.content = Content::Smart(query.into())
                });
            }
        }));
        let session = self.clone();
        app.global::<Songs>().on_save_search(move || {
            let search = session
                .app
                .upgrade()
                .map(|app| app.global::<Songs>().get_search());
            if let Some(search) = search {
                session.create_playlist(&search, Content::Smart(search.to_string()));
            }
        });
        app.global::<Shell>()
            .on_notice_accepted(self.on(Self::undo));
        app.on_undo(self.on(Self::undo_by_key));
    }

    pub fn create_playlist(&self, name: &str, content: Content) {
        let created = self.with_store("playlist", |store| store.create_playlist(name, content));
        if let Some(playlist) = created {
            self.reload_playlists();
            self.open_page(Page::Playlist, Some(Shelf::Own(playlist.id)));
            self.set_renaming(Some(playlist.id));
        }
    }

    pub fn set_renaming(&self, id: Option<PlaylistId>) {
        let row = id.and_then(|id| self.shelves.borrow().row_of(Shelf::Own(id)));
        if let Some(app) = self.app.upgrade() {
            app.global::<Playlists>()
                .set_renaming(row.map_or(-1, |row| row as i32));
        }
    }

    pub fn change_playlist(&self, id: PlaylistId, change: impl FnOnce(&mut Playlist)) {
        let Some(before) = self.shelves.borrow().get(id).cloned() else {
            return;
        };
        let mut after = before.clone();
        change(&mut after);
        if after != before
            && self
                .with_store("playlist", |store| store.save_playlist(&after))
                .is_some()
        {
            self.remember_for_undo(UndoStep::Playlist(before));
            self.dismiss_notice();
            self.reload_playlists();
            self.refresh_songs();
        }
    }

    pub fn ask_to_delete_playlist(&self, id: PlaylistId) {
        let name = self.shelves.borrow().name_of(Shelf::Own(id)).to_owned();
        self.ask(
            &format!("Delete the playlist “{name}”?"),
            "Its songs stay in your library.",
            "Delete",
            move |session| session.delete_playlist(id),
        );
    }

    fn delete_playlist(&self, id: PlaylistId) {
        let Some(playlist) = self.shelves.borrow().get(id).cloned() else {
            return;
        };
        if self
            .with_store("playlist", |store| store.delete_playlist(id))
            .is_some()
        {
            let message = format!("Deleted {}", playlist.name);
            self.remember_for_undo(UndoStep::Playlist(playlist));
            self.reload_playlists();
            let was_open = self.view.borrow().shelf == Some(Shelf::Own(id));
            if was_open {
                self.open_page(Page::Songs, None);
            }
            self.notify_with(&message, "Undo");
        }
    }

    pub fn add_to_playlist(&self, id: PlaylistId, songs: &[Arc<Track>], before: Option<&Track>) {
        let paths = paths_of(songs);
        let mut added = 0;
        self.change_playlist(id, |playlist| {
            added = playlist
                .content
                .insert(&paths, before.map(|song| song.path.as_path()));
        });
        let name = self.shelves.borrow().name_of(Shelf::Own(id)).to_owned();
        match (added, songs.len() - added) {
            (0, 1) => self.notify(&format!("Already in {name}")),
            (0, _) => self.notify(&format!("All of them are already in {name}")),
            (_, 0) => self.notify_with(&format!("Added {} to {name}", song_count(added)), "Undo"),
            (_, known) => {
                let message = format!(
                    "Added {} to {name}, {known} already there",
                    song_count(added)
                );
                self.notify_with(&message, "Undo");
            }
        }
    }

    pub fn move_in_playlist(&self, id: PlaylistId, songs: &[Arc<Track>], before: Option<&Track>) {
        let paths = paths_of(songs);
        self.view.borrow_mut().order = IN_ORDER;
        self.change_playlist(id, |playlist| {
            playlist
                .content
                .move_songs(&paths, before.map(|song| song.path.as_path()));
        });
    }

    pub fn open_manual_playlist(&self) -> Option<PlaylistId> {
        let Some(Shelf::Own(id)) = self.view.borrow().shelf else {
            return None;
        };
        self.shelves
            .borrow()
            .get(id)
            .filter(|playlist| !playlist.content.is_smart())
            .map(|playlist| playlist.id)
    }

    pub fn take_out_of_playlist(&self, songs: &[Arc<Track>]) {
        if let Some(id) = self.open_manual_playlist().filter(|_| !songs.is_empty()) {
            self.change_playlist(id, |playlist| playlist.content.remove(&paths_of(songs)));
            self.notify_with(&format!("Removed {}", song_count(songs.len())), "Undo");
        }
    }

    pub fn songs_on(&self, shelf: Shelf) -> Vec<Arc<Track>> {
        let shelves = self.shelves.borrow();
        self.catalog()
            .select("", shelves.order_of(shelf), &shelves.scope_of(shelf))
    }

    pub fn reload_playlists(&self) {
        if let Some(own) = self.with_store("playlists", |store| store.playlists()) {
            self.shelves.borrow_mut().own = own;
        }
        self.renew_mixes();
        self.refresh_playlists();
        self.show_playlists_in_tray();
    }

    pub fn renew_mixes(&self) {
        let now = seconds_now();
        let listens = self.with_store("listens", |store| store.listens(now - HISTORY_NEEDED));
        if let Some(listens) = listens {
            let catalog = self.catalog();
            self.shelves.borrow_mut().mixes =
                Mix::ALL.map(|mix| mix.songs(&catalog, &listens, now));
        }
    }

    pub fn refresh_playlists(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let open = self.view.borrow().shelf;
        let shelves = self.shelves.borrow();
        let icons = app.global::<Icons>();
        let rows = shelves.shown().map(|shelf| PlaylistRow {
            icon: shelves.icon_of(shelf)(&icons),
            name: shelves.name_of(shelf).into(),
            count: match self.songs_on(shelf).len() {
                0 => "".into(),
                count => count.to_string().into(),
            },
            smart: !matches!(shelves.scope_of(shelf), Scope::Songs(_)),
            builtin: matches!(shelf, Shelf::BuiltIn(_)),
        });
        let page = app.global::<Playlists>();
        page.set_rows(ModelRc::new(VecModel::from_iter(rows)));
        page.set_built_in_rows(shelves.built_in_rows() as i32);
        page.set_shows_all(shelves.shows_all);
        let row = open.and_then(|open| shelves.row_of(open));
        page.set_open(row.map_or(-1, |row| row as i32));
        let Some(open) = open else { return };
        page.set_name(shelves.name_of(open).into());
        page.set_builtin(matches!(open, Shelf::BuiltIn(_)));
        page.set_description(match open {
            Shelf::BuiltIn(index) => BUILT_IN[index].description.into(),
            Shelf::Own(_) => "".into(),
        });
        let query = match shelves.scope_of(open) {
            Scope::Smart(query) => Some(query),
            _ => None,
        };
        page.set_smart(query.is_some());
        if let Some(query) = query.filter(|query| page.get_query() != query.as_str()) {
            page.set_query(query.into());
        }
    }

    pub fn export_playlist(&self, shelf: Shelf) {
        let songs = self.songs_on(shelf);
        let name = format!("{}.m3u8", self.shelves.borrow().name_of(shelf));
        dialogs::save_file("Export playlist", &PLAYLIST_FILES, &name, move |file| {
            m3u::write(file, &songs)
        });
    }
}

pub fn import_playlist() {
    dialogs::read_file(
        "Import playlist",
        &PLAYLIST_FILES,
        m3u::read,
        |session, name, songs| session.create_playlist(name, Content::Songs(songs)),
    );
}

pub fn paths_of(songs: &[Arc<Track>]) -> Vec<PathBuf> {
    songs.iter().map(|song| song.path.clone()).collect()
}
