use std::sync::Arc;

use adrenaline::domain::track::Track;
use adrenaline::library::catalog::Scope;
use adrenaline::library::groups::{AlbumOrder, Group, GroupId, Grouping};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::browsing::ALBUM_ORDER;
use crate::browsing::song_model::clock;
use crate::browsing::songs::{start_of_songs, summary};
use crate::menus::{Action, Subject, line};
use crate::player::deck::record_colour;
use crate::session::Session;
use crate::{AlbumArtist, AlbumSong, App, Groups, Page, Songs};

impl Session {
    pub fn songs_of_group(&self, row: usize) -> Vec<Arc<Track>> {
        let group = self.groups.get(row).map(|group| Scope::Group(group.id));
        group
            .map(|scope| self.catalog().select("", ALBUM_ORDER, &scope))
            .unwrap_or_default()
    }

    pub fn open_order_menu(&self, x: f32, y: f32) {
        let current = self.settings.borrow().appearance.album_order;
        let lines = AlbumOrder::ALL
            .map(|order| line(order.name(), Action::SortAlbums(order)).chosen_if(order == current));
        self.open_menu(lines.into(), Subject::default(), (x, y));
    }

    pub fn sort_albums(&self, order: AlbumOrder) {
        self.change_settings(|settings| settings.appearance.album_order = order);
        self.refresh_groups();
        self.open_group(None);
    }

    pub fn open_group_id(&self) -> Option<GroupId> {
        self.view
            .borrow()
            .open_group
            .as_ref()
            .map(|group| group.id.clone())
    }

    pub fn open_group(&self, group: Option<Group>) {
        let mut view = self.view.borrow_mut();
        let id = |group: &Option<Group>| group.as_ref().map(|group| group.id.clone());
        if group.is_some() && id(&group) != id(&view.open_group) {
            view.order = ALBUM_ORDER;
        }
        view.open_group = group;
        drop(view);
        self.refresh_songs();
        self.start_at_current_song();
    }

    pub fn row_of_current_group(&self) -> Option<usize> {
        let current = self.player.borrow().current().cloned()?;
        let open = self.view.borrow().open_group.clone();
        open.filter(|open| open.id.contains(&current))
            .and_then(|open| {
                let is_open = |group: &Group| open.id.includes(&group.id);
                self.groups
                    .row_of(|group| is_open(group) && group.id.contains(&current))
            })
            .or_else(|| self.groups.row_of(|group| group.id.contains(&current)))
    }

    pub fn place_of_groups(&self) -> String {
        let order = self.settings.borrow().appearance.album_order;
        self.view.borrow().place_of_groups(order)
    }

    pub fn start_of_groups(&self, row: usize) -> f32 {
        match self.view.borrow().page {
            Page::Albums => row as f32,
            _ => start_of_songs(row),
        }
    }

    pub fn show_group_of_current(&self, page: Page) {
        let current = self.player.borrow().current().cloned();
        if let Some(track) = current {
            self.show_group_of(&track, page);
        }
    }

    /// Opens another group beside those that are open, or closes one of them. The last one stays.
    pub fn toggle_group_too(&self, row: usize) {
        let (Some(chosen), Some(open)) = (self.groups.get(row), self.open_group_id()) else {
            return;
        };
        let together = self
            .groups
            .together(|group| open.includes(&group.id) != (group.id == chosen.id));
        if together.is_some() {
            self.open_group(together);
        }
    }

    pub fn show_playing_artist(&self, artist: usize, adds: bool) {
        let current = self.player.borrow().current().cloned();
        let Some(name) = current.and_then(|song| song.tags.artists.get(artist).cloned()) else {
            return;
        };
        let id = GroupId::of_artist(&name);
        let shows_artists = self.is_on_screen() && self.view.borrow().page == Page::Artists;
        match self.groups.row_of(|group| group.id == id) {
            Some(row) if adds && shows_artists => {
                self.close_deck();
                self.toggle_group_too(row);
            }
            _ => self.show_artist(&name),
        }
    }

    pub fn show_group_of(&self, track: &Track, page: Page) {
        self.show_group(page, |group| group.id.contains(track));
    }

    pub fn show_group(&self, page: Page, is_wanted: impl Fn(&Group) -> bool) {
        let place_on_screen = self.is_on_screen().then(|| self.place_of_groups());
        self.turn_to(page, None);
        self.clear_search();
        let row = self.groups.row_of(&is_wanted);
        self.open_group(self.groups.together(is_wanted));
        let (Some(app), Some(row)) = (self.app.upgrade(), row) else {
            return;
        };
        let place = self.place_of_groups();
        if place_on_screen.as_ref() == Some(&place) {
            app.global::<Groups>().invoke_reveal(row as i32);
        } else {
            self.places.set(&place, self.start_of_groups(row));
        }
    }

    pub fn refresh_groups(&self) {
        let order = self.settings.borrow().appearance.album_order;
        let groups = self.view.borrow().groups(order);
        if let Some(app) = self.app.upgrade() {
            app.global::<Groups>().set_order(order.name().into());
            app.global::<Groups>().set_count(groups.len() as i32);
            app.global::<Groups>()
                .set_place(self.view.borrow().place_of_groups(order).into());
        }
        self.groups.show(groups);
    }

    pub fn show_open_group(&self, app: &App, open: Option<&Group>) {
        let groups = app.global::<Groups>();
        let row = open.and_then(|open| self.groups.row_of(|group| open.id.includes(&group.id)));
        self.groups.show_opened(open.map(|open| open.id.clone()));
        groups.set_open(row.map_or(-1, |row| row as i32));
        let Some(open) = open else { return };
        groups.set_title(open.title.as_str().into());
        if self.view.borrow().page != Page::Albums {
            return;
        }
        let songs = self.shown_songs();
        let year = songs.iter().find_map(|song| song.tags.year);
        let year = year.map(|year| year.to_string()).unwrap_or_default();
        groups.set_year(year.into());
        groups.set_summary(summary(songs.len(), self.songs.total_duration()).into());
        groups.set_artists(ModelRc::new(VecModel::from(self.artists_of_album(open))));
        let colour = open
            .tracks
            .first()
            .and_then(|track| self.covers.colour(track));
        groups.set_colour(record_colour(colour));
        let current = self.player.borrow().current().map(|track| track.id);
        groups.set_album_length(songs.len() as i32);
        groups.set_album(ModelRc::new(VecModel::from_iter(songs.iter().map(
            |song| {
                AlbumSong {
                    number: song
                        .tags
                        .track_number
                        .map(|number| number.to_string())
                        .unwrap_or_default()
                        .into(),
                    title: song.tags.title.as_str().into(),
                    duration: clock(song.audio.duration).into(),
                    current: current == Some(song.id),
                }
            },
        ))));
    }

    /// An album artist such as "Various Artists" sings no song, so there is nothing to lead to.
    fn artists_of_album(&self, album: &Group) -> Vec<AlbumArtist> {
        let catalog = self.catalog();
        let listed = catalog.groups(Grouping::Artist);
        let artists = album
            .tracks
            .first()
            .map(|track| track.tags.main_artists())
            .unwrap_or_default();
        artists
            .iter()
            .map(|name| {
                let id = GroupId::of_artist(name);
                AlbumArtist {
                    name: name.into(),
                    is_listed: listed.iter().any(|artist| artist.id == id),
                }
            })
            .collect()
    }

    pub fn show_artist(&self, name: &str) {
        let id = GroupId::of_artist(name);
        self.show_group(Page::Artists, |artist| artist.id == id);
    }

    pub fn show_albums_of_year(&self, year: &str) {
        let search = format!("year:{year}");
        if let Some(app) = self.app.upgrade() {
            app.global::<Songs>().set_search(search.as_str().into());
        }
        self.search(&search);
    }

    pub fn refresh_open_album(&self) {
        let open = self.view.borrow().open_group.clone();
        if let (Some(app), Some(open), Page::Albums) =
            (self.app.upgrade(), open, self.view.borrow().page)
        {
            self.show_open_group(&app, Some(&open));
        }
    }
}
