pub mod drag_and_drop;
pub mod group_model;
mod groups;
pub mod places;
pub mod song_model;
pub mod songs;

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use adrenaline::clock::seconds_now;
use adrenaline::domain::text::comparison_key;
use adrenaline::library::catalog::{Catalog, Order, Scope, SortKey};
use adrenaline::library::groups::{AlbumOrder, Group, Grouping};
use adrenaline::library::query::Query;
use adrenaline::library::store::FileStamp;
use slint::ComponentHandle;

use crate::browsing::songs::{HEADER_REACH, start_of_songs};
use crate::covers::Cover;
use crate::menus::lead_with;
use crate::playlists::Shelf;
use crate::session::Session;
use crate::{App, Groups, Page, Shell, Songs};

pub const NEWEST_FIRST: Order = Order {
    key: SortKey::Added,
    descending: true,
};
pub const ALBUM_ORDER: Order = Order {
    key: SortKey::Album,
    descending: false,
};

pub struct View {
    pub catalog: Arc<Catalog>,
    pub page: Page,
    pub shelf: Option<Shelf>,
    pub order: Order,
    search: String,
    open_group: Option<Group>,
    left: HashMap<(Page, Option<Shelf>), Visit>,
}

/// How a page was left, which is how it opens again.
struct Visit {
    order: Order,
    search: String,
    open_group: Option<Group>,
}

impl View {
    pub fn new(catalog: Arc<Catalog>) -> Self {
        Self {
            catalog,
            page: Page::Songs,
            shelf: None,
            order: NEWEST_FIRST,
            search: String::new(),
            open_group: None,
            left: HashMap::new(),
        }
    }

    pub fn turn_to(&mut self, page: Page, shelf: Option<Shelf>, usual_order: Order) {
        let left = Visit {
            order: self.order,
            search: std::mem::take(&mut self.search),
            open_group: self.open_group.take(),
        };
        self.left.insert((self.page, self.shelf), left);
        let visit = self.left.remove(&(page, shelf)).unwrap_or(Visit {
            order: usual_order,
            search: String::new(),
            open_group: None,
        });
        self.page = page;
        self.shelf = shelf;
        self.order = visit.order;
        self.search = visit.search;
        self.open_group = visit.open_group;
    }

    pub fn is_index(&self) -> bool {
        matches!(self.page, Page::Artists | Page::Genres | Page::Folders)
    }

    fn lists_songs(&self) -> bool {
        self.is_index() || matches!(self.page, Page::Songs | Page::Playlist)
    }

    pub fn place_of_songs(&self) -> String {
        let group = self.open_group.as_ref().map(|group| &group.id);
        let list = (self.page, self.shelf, group, self.order);
        format!("songs {list:?} {}", self.search)
    }

    pub fn place_of_groups(&self, order: AlbumOrder) -> String {
        format!("groups {:?} {order:?} {}", self.page, self.search)
    }

    pub fn grouping(&self) -> Option<Grouping> {
        match self.page {
            Page::Albums => Some(Grouping::Album),
            Page::Artists => Some(Grouping::Artist),
            Page::Genres => Some(Grouping::Genre),
            Page::Folders => Some(Grouping::Folder),
            _ => None,
        }
    }

    pub fn groups(&self, album_order: AlbumOrder) -> Vec<Group> {
        let Some(grouping) = self.grouping() else {
            return Vec::new();
        };
        let groups = self.catalog.groups(grouping);
        let (search, now) = (Query::parse(&self.search), seconds_now());
        let is_found = |group: &&Group| {
            let name = comparison_key(&format!("{} {}", group.title, group.artist));
            search.matches_group(&name, &group.tracks, now)
        };
        let mut groups: Vec<Group> = groups.iter().filter(is_found).cloned().collect();
        if grouping == Grouping::Album {
            album_order.sort(&mut groups);
        }
        groups
    }
}

impl Session {
    pub fn connect_browsing(self: &Rc<Self>, app: &App) {
        app.global::<Shell>()
            .on_open_page(self.on_value(|session, page| session.open_page(page, None)));

        let songs = app.global::<Songs>();
        songs.on_search_edited(self.on_text(Self::search));
        songs.on_edit(self.on(|session| session.edit_songs(&session.songs.selected())));
        songs.on_sort(self.on_value(Self::sort_by));
        let session = self.clone();
        songs.on_press(move |row, toggle, extend| {
            session.focus_keys();
            session.songs.press(row as usize, toggle, extend);
        });
        let session = self.clone();
        songs.on_release(move |row, toggle, extend| {
            if !toggle && !extend {
                session.songs.select_only(row as usize);
            }
        });
        songs.on_play(self.on_row(Self::play_from));
        let session = self.clone();
        songs.on_rate(move |row, rating| {
            let song = session.songs.get(row as usize);
            session.rate(song.as_slice(), rating as u8);
        });
        let session = self.clone();
        songs.on_key(move |key, extend, control| session.handle_song_key(&key, extend, control));

        let groups = app.global::<Groups>();
        groups.on_toggle(self.on_row(|session, row| {
            let group = session.groups.get(row);
            let is_open = session.open_group_id() == group.as_ref().map(|group| group.id.clone());
            let closes = is_open && session.view.borrow().page == Page::Albums;
            session.open_group(group.filter(|_| !closes));
        }));
        groups.on_toggle_too(self.on_row(Self::toggle_group_too));
        groups
            .on_play(self.on_row(|session, row| session.play(&session.songs_of_group(row), false)));
        groups.on_play_open(
            self.on_value(|session, shuffled| session.play(&session.shown_songs(), shuffled)),
        );
        groups.on_show_artist(self.on_text(Self::show_artist));
        groups.on_show_year(self.on_text(Self::show_albums_of_year));
        groups.on_choose_order(self.on_point(Self::open_order_menu));
        groups.on_play_album_song(self.on_row(Self::play_from));
        groups.on_tile_resized(self.on_value(|session, size| session.groups.resize_covers(size)));
    }

    pub fn focus_keys(&self) {
        if let Some(app) = self.app.upgrade() {
            app.invoke_focus_keys();
        }
    }

    pub fn open_page(&self, page: Page, shelf: Option<Shelf>) {
        self.turn_to(page, shelf);
        let left_open = self.view.borrow().open_group.clone();
        let left_open = left_open.and_then(|left| {
            let was_open = |group: &Group| left.id.includes(&group.id);
            self.groups.together(was_open)
        });
        let is_index = self.view.borrow().is_index();
        let usual = || self.groups.get(self.row_of_current_group().unwrap_or(0));
        self.open_group(left_open.or_else(|| is_index.then(usual).flatten()));
    }

    pub fn turn_to(&self, page: Page, shelf: Option<Shelf>) {
        self.close_untouched_editor();
        if matches!(shelf, Some(Shelf::BuiltIn(_))) {
            self.renew_mixes();
        }
        let usual_order = shelf.map_or(NEWEST_FIRST, |shelf| self.shelves.borrow().order_of(shelf));
        self.view.borrow_mut().turn_to(page, shelf, usual_order);
        if let Some(app) = self.app.upgrade() {
            app.global::<Songs>()
                .set_search(self.view.borrow().search.as_str().into());
            app.global::<Shell>().set_page(page);
        }
        self.close_deck();
        self.focus_keys();
        self.refresh_groups();
        self.refresh_playlists();
        if let Some(row) = self.row_of_current_group() {
            let place = self.place_of_groups();
            self.places.set_if_new(&place, self.start_of_groups(row));
        }
    }

    pub fn show_current_rows(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let row = |row: Option<usize>| row.map_or(-1, |row| row as i32);
        app.global::<Songs>()
            .set_current(row(self.row_of_current_song()));
        app.global::<Groups>()
            .set_current(row(self.row_of_current_group()));
    }

    pub fn locate_current(&self) {
        if self.player.borrow().current().is_none() {
            return;
        }
        let place_on_screen = self
            .is_on_screen()
            .then(|| self.view.borrow().place_of_songs());
        if !self.view.borrow().lists_songs() || self.row_of_current_song().is_none() {
            self.open_page(Page::Songs, None);
        }
        if self.row_of_current_song().is_none() {
            self.clear_search();
            self.refresh_songs();
        }
        let (Some(app), Some(row)) = (self.app.upgrade(), self.row_of_current_song()) else {
            return;
        };
        self.close_deck();
        self.songs.select_only(row);
        let place = self.view.borrow().place_of_songs();
        if place_on_screen.as_ref() == Some(&place) {
            app.global::<Songs>().invoke_reveal(row as i32, true);
        } else {
            self.places.set(&place, start_of_songs(row));
        }
        app.global::<Shell>().set_page(self.view.borrow().page);
    }

    pub fn is_on_screen(&self) -> bool {
        let page = self.view.borrow().page;
        self.app
            .upgrade()
            .is_some_and(|app| app.global::<Shell>().get_page() == page)
    }

    pub fn clear_search(&self) {
        let search = std::mem::take(&mut self.view.borrow_mut().search);
        if let Some(app) = self.app.upgrade().filter(|_| !search.is_empty()) {
            app.global::<Songs>().set_search("".into());
            self.refresh_groups();
        }
    }

    pub fn close_deck(&self) {
        if let Some(app) = self.app.upgrade() {
            app.global::<Shell>().set_deck_open(false);
        }
    }

    pub fn search(&self, text: &str) {
        self.view.borrow_mut().search = text.into();
        if self.view.borrow().grouping().is_some() {
            self.refresh_groups();
            let is_index = self.view.borrow().is_index();
            self.open_group(self.groups.get(0).filter(|_| is_index));
        } else {
            self.refresh_songs();
        }
    }

    pub fn scope(&self) -> Scope {
        let view = self.view.borrow();
        match (&view.open_group, view.shelf) {
            (Some(group), _) => Scope::Group(group.id.clone()),
            (None, Some(shelf)) => self.shelves.borrow().scope_of(shelf),
            (None, None) => Scope::Library,
        }
    }

    /// Covers are made for the screen they are on, and the first ones before the window knows its screen.
    pub fn renew_covers(&self) {
        self.show_current_cover();
        self.show_header_covers();
        self.renew_large_cover();
        self.songs.renew_covers();
        self.up_next.renew_covers();
        self.suggestions.renew_covers();
    }

    pub fn cover_loaded(&self, path: &Path, stamp: FileStamp, cover: Option<&Cover>) {
        self.covers.insert(path, stamp, cover);
        if cover.is_none() {
            return;
        }
        self.groups.cover_loaded(path);
        self.songs.cover_loaded(path);
        self.up_next.cover_loaded(path);
        self.suggestions.cover_loaded(path);
        self.statistics.cover_loaded(path);
        self.menu_cover_loaded(path);
        self.share_cover_loaded(path);
        if self.songs.is_among_first(path, HEADER_REACH) {
            self.show_header_covers();
        }
        let lends_colour = |group: &Group| lead_with(&group.tracks, path);
        if self
            .view
            .borrow()
            .open_group
            .as_ref()
            .is_some_and(lends_colour)
        {
            self.refresh_open_album();
        }
        let is_current = self
            .player
            .borrow()
            .current()
            .is_some_and(|track| track.is_at(path));
        if is_current {
            self.show_current_cover();
        }
    }
}
