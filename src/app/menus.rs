use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use adrenaline::domain::track::Track;
use adrenaline::editing::draft::Tool;
use adrenaline::library::fields::Field;
use adrenaline::library::groups::AlbumOrder;
use adrenaline::playlists::{Content, PlaylistId};
use slint::{Color, ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::browsing::songs::summary;
use crate::errors::report;
use crate::player::deck::record_colour;
use crate::playlists::{Shelf, import_playlist, paths_of};
use crate::session::Session;
use crate::wording::song_count;
use crate::{App, Groups, Icons, Menu, MenuEntry, Page, PatternUse, Playlists, Songs, Theme};

const HEAD: f32 = 52.0;
const HEAD_WITH_RATING: f32 = 78.0;
const TIME_TO_TYPE_ON: Duration = Duration::from_millis(800);
const NAMED_SONGS: usize = 4;

pub fn lead_with(songs: &[Arc<Track>], path: &Path) -> bool {
    songs.first().is_some_and(|song| song.is_at(path))
}

#[derive(Default)]
pub struct OpenMenu {
    actions: Vec<Action>,
    /// What each line leads to, which is nothing for most.
    branches: Vec<Branch>,
    open_branch: usize,
    songs: Vec<Arc<Track>>,
    typed: String,
    typed_at: Option<Instant>,
}

type Branch = (ModelRc<MenuEntry>, Vec<Action>);

impl OpenMenu {
    fn type_more(&mut self, typed: &str) -> String {
        let is_continued = self
            .typed_at
            .replace(Instant::now())
            .is_some_and(|last| last.elapsed() < TIME_TO_TYPE_ON);
        if !is_continued {
            self.typed.clear();
        }
        self.typed += &typed.to_lowercase();
        self.typed.clone()
    }
}

/// What a menu is about, shown at its top.
#[derive(Default)]
pub struct Subject {
    pub songs: Vec<Arc<Track>>,
    pub title: String,
    pub note: String,
    rating: Option<u8>,
}

impl Subject {
    pub fn songs(songs: Vec<Arc<Track>>) -> Self {
        let mut ratings = songs.iter().map(|song| song.statistics.rating);
        let first = ratings.next().unwrap_or_default();
        let shared = ratings.all(|rating| rating == first).then_some(first);
        let rating = Some(shared.unwrap_or_default());
        match songs.as_slice() {
            [song] => {
                let (title, note) = (song.tags.title.clone(), song.tags.artists.join(", "));
                Self {
                    title,
                    note,
                    songs,
                    rating,
                }
            }
            _ => {
                let titles = songs.iter().take(NAMED_SONGS);
                let titles: Vec<&str> = titles.map(|song| song.tags.title.as_str()).collect();
                Self {
                    title: song_count(songs.len()),
                    note: titles.join(", "),
                    songs,
                    rating,
                }
            }
        }
    }

    pub fn named(title: &str, note: &str) -> Self {
        Self {
            title: title.to_owned(),
            note: note.to_owned(),
            ..Self::default()
        }
    }

    fn collection(title: String, songs: Vec<Arc<Track>>) -> Self {
        let total = songs.iter().map(|song| song.audio.duration).sum();
        Self {
            title,
            note: summary(songs.len(), total),
            songs,
            rating: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Play,
    Shuffle,
    PlayNext,
    PlayLater,
    ChoosePlaylist,
    AddTo(PlaylistId),
    AddToNew,
    Edit,
    Share,
    ShowArtists,
    ShowArtist(usize),
    ShowAlbum,
    ShowInList,
    TakeOut,
    DeleteSongs,
    OpenFolder,
    Rename(PlaylistId),
    Duplicate(Shelf),
    Export(Shelf),
    Delete(PlaylistId),
    NewPlaylist,
    NewSmartPlaylist,
    Import,
    UseDefaultOutput,
    UseOutput(usize),
    UsePreset(usize),
    SortAlbums(AlbumOrder),
    UseTool(Tool),
    UsePattern(PatternUse),
    AddField(&'static Field),
    NameField,
    RevertSongs,
    LookUp,
    UseMatch(usize),
}

impl Action {
    fn icon(self, icons: &Icons) -> SharedString {
        match self {
            Self::Play => icons.get_play(),
            Self::Shuffle => icons.get_shuffle(),
            Self::PlayNext => icons.get_play_next(),
            Self::PlayLater => icons.get_queue(),
            Self::ChoosePlaylist | Self::AddTo(_) => icons.get_playlist(),
            Self::AddToNew | Self::NewPlaylist => icons.get_add(),
            Self::Edit | Self::Rename(_) => icons.get_edit(),
            Self::Share => icons.get_share(),
            Self::ShowArtists | Self::ShowArtist(_) => icons.get_person(),
            Self::ShowAlbum => icons.get_record(),
            Self::ShowInList => icons.get_list(),
            Self::TakeOut => icons.get_close(),
            Self::OpenFolder => icons.get_folder(),
            Self::Duplicate(_) => icons.get_duplicate(),
            Self::Export(_) => icons.get_export(),
            Self::DeleteSongs | Self::Delete(_) => icons.get_trash(),
            Self::NewSmartPlaylist => icons.get_smart(),
            Self::Import => icons.get_import(),
            Self::UseDefaultOutput | Self::UseOutput(_) => icons.get_speaker(),
            Self::UseTool(Tool::NumberTracks) => icons.get_numbers(),
            Self::UseTool(Tool::RemoveAds) => icons.get_broom(),
            Self::UseTool(Tool::Capitalise) => icons.get_letters(),
            Self::UseTool(Tool::SwapTitleAndArtist) => icons.get_swap(),
            Self::UsePattern(_) => icons.get_file(),
            Self::NameField => icons.get_add(),
            Self::RevertSongs => icons.get_restart(),
            Self::LookUp => icons.get_globe(),
            Self::UsePreset(_) | Self::SortAlbums(_) | Self::AddField(_) | Self::UseMatch(_) => {
                SharedString::default()
            }
        }
    }
}

pub struct Line {
    entry: MenuEntry,
    action: Action,
    branch: Vec<Line>,
}

pub fn line(label: &str, action: Action) -> Line {
    Line {
        entry: MenuEntry {
            label: label.into(),
            ..MenuEntry::default()
        },
        action,
        branch: Vec::new(),
    }
}

impl Line {
    pub fn separated(self) -> Self {
        self.separated_if(true)
    }

    pub fn separated_if(mut self, separated: bool) -> Self {
        self.entry.separated = separated;
        self
    }

    pub fn chosen_if(mut self, chosen: bool) -> Self {
        self.entry.chosen = chosen;
        self
    }

    pub fn hinted(mut self, hint: &str) -> Self {
        self.entry.hint = hint.into();
        self
    }

    fn destructive(mut self) -> Self {
        self.entry.destructive = true;
        self
    }

    fn leading_to(mut self, branch: Vec<Self>) -> Self {
        self.entry.leads_on = true;
        self.branch = branch;
        self
    }
}

fn split(lines: Vec<Line>, icons: &Icons) -> (ModelRc<MenuEntry>, Vec<Action>) {
    let with_icon = |line: Line| {
        let icon = line.action.icon(icons);
        (MenuEntry { icon, ..line.entry }, line.action)
    };
    let (entries, actions): (Vec<MenuEntry>, Vec<Action>) =
        lines.into_iter().map(with_icon).unzip();
    (ModelRc::new(VecModel::from(entries)), actions)
}

impl Session {
    pub fn connect_menus(self: &Rc<Self>, app: &App) {
        app.global::<Menu>().on_choose(self.on_row(Self::choose));
        app.global::<Menu>()
            .on_load_branch(self.on_row(Self::load_branch));
        app.global::<Menu>()
            .on_choose_in_branch(self.on_row(Self::choose_in_branch));
        app.global::<Menu>()
            .on_rate(self.on_value(|session, rating| {
                let songs = session.menu.borrow().songs.clone();
                session.rate(&songs, rating as u8);
            }));
        app.global::<Menu>()
            .on_jump(self.on_text(Self::jump_in_menu));
        let session = self.clone();
        app.global::<Songs>().on_menu(move |row, x, y| {
            session.focus_keys();
            session.songs.press(row as usize, false, false);
            session.open_song_menu(x, y);
        });
        let session = self.clone();
        app.global::<Groups>().on_menu(move |row, x, y| {
            let Some(group) = session.groups.get(row as usize) else {
                return;
            };
            let lines = vec![
                line("Play", Action::Play),
                line("Shuffle", Action::Shuffle),
                line("Play next", Action::PlayNext).separated(),
                line("Add to up next", Action::PlayLater),
                session.playlist_line(),
                line("Edit details", Action::Edit).separated(),
                line("Share", Action::Share),
                delete_line(&group.tracks),
            ];
            let subject = Subject::collection(group.title.clone(), group.tracks);
            session.open_menu(lines, subject, (x, y));
        });
        let session = self.clone();
        app.global::<Groups>().on_album_song_menu(move |row, x, y| {
            session.open_album_song_menu(row as usize, x, y);
        });
        let session = self.clone();
        app.global::<Playlists>().on_menu(move |row, x, y| {
            let shelf = session.shelves.borrow().at(row as usize);
            if let Some(shelf) = shelf {
                session.open_playlist_menu(shelf, x, y);
            }
        });
        app.global::<Playlists>()
            .on_add_menu(self.on_point(|session, x, y| {
                let lines = vec![
                    line("New playlist", Action::NewPlaylist),
                    line("New smart playlist", Action::NewSmartPlaylist),
                    line("Import a playlist file", Action::Import).separated(),
                ];
                session.open_menu(lines, Subject::default(), (x, y));
            }));
    }

    fn open_song_menu(&self, x: f32, y: f32) {
        let songs = self.songs.selected();
        let mut lines = self.song_lines(&songs, "Ctrl E");
        if self.open_manual_playlist().is_some() {
            let take_out = line("Remove from playlist", Action::TakeOut);
            lines.push(take_out.hinted("Del").separated());
            lines.push(delete_line(&songs).separated_if(false));
        } else {
            lines.push(delete_line(&songs).hinted("Del"));
        }
        self.open_menu(lines, Subject::songs(songs), (x, y));
    }

    fn open_album_song_menu(&self, row: usize, x: f32, y: f32) {
        if let Some(song) = self.songs.get(row) {
            let songs = vec![song];
            let mut lines = self.song_lines(&songs, "");
            lines.retain(|line| !matches!(line.action, Action::ShowAlbum));
            lines.push(delete_line(&songs));
            self.open_menu(lines, Subject::songs(songs), (x, y));
        }
    }

    pub fn open_playing_menu(&self, x: f32, y: f32) {
        let current = self.player.borrow().current().cloned();
        if let Some(song) = current {
            let songs = vec![song];
            let mut lines = self.song_lines(&songs, "");
            lines.push(line("Show in the song list", Action::ShowInList));
            lines.push(delete_line(&songs));
            self.open_menu(lines, Subject::songs(songs), (x, y));
        }
    }

    fn song_lines(&self, songs: &[Arc<Track>], edit_key: &str) -> Vec<Line> {
        let mut lines = vec![
            line("Play next", Action::PlayNext),
            line("Add to up next", Action::PlayLater),
            self.playlist_line(),
            line("Edit details", Action::Edit)
                .hinted(edit_key)
                .separated(),
            line("Share", Action::Share),
        ];
        if let [song] = songs {
            lines.push(artist_line(song).separated());
            lines.push(line("Go to album", Action::ShowAlbum));
            lines.push(line("Show in file manager", Action::OpenFolder));
        }
        lines
    }

    fn open_playlist_menu(&self, shelf: Shelf, x: f32, y: f32) {
        let mut lines = vec![
            line("Play", Action::Play),
            line("Shuffle", Action::Shuffle),
            line("Add to up next", Action::PlayLater),
        ];
        let copies = [
            line("Duplicate", Action::Duplicate(shelf)),
            line("Export as a file", Action::Export(shelf)),
        ];
        match shelf {
            Shelf::Own(id) => {
                lines.push(line("Rename", Action::Rename(id)).separated());
                lines.extend(copies);
                lines.push(
                    line("Delete playlist", Action::Delete(id))
                        .separated()
                        .destructive(),
                );
            }
            Shelf::BuiltIn(_) => {
                let [duplicate, export] = copies;
                lines.extend([duplicate.separated(), export]);
            }
        }
        let name = self.shelves.borrow().name_of(shelf).to_owned();
        let subject = Subject::collection(name, self.songs_on(shelf));
        self.open_menu(lines, subject, (x, y));
    }

    fn playlist_line(&self) -> Line {
        let shelves = self.shelves.borrow();
        let manual = shelves.own().iter().filter(|own| !own.content.is_smart());
        let mut branch = vec![line("New playlist", Action::AddToNew)];
        branch.extend(manual.enumerate().map(|(index, playlist)| {
            line(&playlist.name, Action::AddTo(playlist.id)).separated_if(index == 0)
        }));
        line("Add to playlist", Action::ChoosePlaylist).leading_to(branch)
    }

    pub fn open_menu(&self, mut lines: Vec<Line>, subject: Subject, (x, y): (f32, f32)) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let icons = app.global::<Icons>();
        let taken = lines
            .iter_mut()
            .map(|line| std::mem::take(&mut line.branch));
        let branches = taken.map(|branch| split(branch, &icons)).collect();
        let (entries, actions) = split(lines, &icons);
        let menu = app.global::<Menu>();
        menu.set_entries(entries);
        menu.set_current(-1);
        menu.set_branch_open(false);
        menu.set_x(x);
        menu.set_y(y);
        self.show_menu_subject(&app, &subject);
        *self.menu.borrow_mut() = OpenMenu {
            actions,
            branches,
            songs: subject.songs,
            ..OpenMenu::default()
        };
        menu.set_open(true);
        self.focus_keys();
    }

    fn show_menu_subject(&self, app: &App, subject: &Subject) {
        let menu = app.global::<Menu>();
        menu.set_title(subject.title.as_str().into());
        menu.set_note(subject.note.as_str().into());
        menu.set_has_rating(subject.rating.is_some());
        menu.set_rating(subject.rating.unwrap_or_default().into());
        menu.set_head(match subject.rating {
            Some(_) => HEAD_WITH_RATING,
            None => HEAD,
        });
        self.show_menu_look(app, &subject.songs);
    }

    fn show_menu_look(&self, app: &App, songs: &[Arc<Track>]) {
        let menu = app.global::<Menu>();
        let (cover, colour) = self.look_of(app, songs, menu.get_head());
        menu.set_has_cover(cover.is_some());
        menu.set_cover(cover.unwrap_or_default());
        menu.set_colour(colour);
    }

    pub fn menu_cover_loaded(&self, path: &Path) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let songs = &self.menu.borrow().songs;
        if app.global::<Menu>().get_open() && lead_with(songs, path) {
            self.show_menu_look(&app, songs);
        }
    }

    pub fn look_of(
        &self,
        app: &App,
        songs: &[Arc<Track>],
        cover_size: f32,
    ) -> (Option<Image>, Color) {
        let first = songs.first();
        let cover = first.and_then(|song| self.covers.sized(song, cover_size));
        let colour = first.and_then(|song| self.covers.colour(song));
        let colour = match colour {
            Some(_) => record_colour(colour),
            None => app.global::<Theme>().get_record(),
        };
        (cover, colour)
    }

    fn jump_in_menu(&self, typed: &str) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let menu = app.global::<Menu>();
        let in_branch = menu.get_branch_open();
        let (entries, current) = match in_branch {
            true => (menu.get_branch(), menu.get_branch_current()),
            false => (menu.get_entries(), menu.get_current()),
        };
        let typed = self.menu.borrow_mut().type_more(typed);
        let is_first_letter = typed.chars().count() == 1;
        let start = usize::try_from(current + i32::from(is_first_letter)).unwrap_or(0);
        let starts_with_it = |row: &usize| {
            let entry = entries.row_data(*row);
            entry.is_some_and(|entry| entry.label.to_lowercase().starts_with(&typed))
        };
        let count = entries.row_count();
        let found = (start..count).chain(0..start).find(starts_with_it);
        if let Some(row) = found.filter(|_| !typed.trim().is_empty()) {
            match in_branch {
                true => menu.set_branch_current(row as i32),
                false => menu.set_current(row as i32),
            }
        }
    }

    fn load_branch(&self, row: usize) {
        let mut open = self.menu.borrow_mut();
        open.open_branch = row;
        let entries = open.branches.get(row).map(|(entries, _)| entries.clone());
        if let (Some(app), Some(entries)) = (self.app.upgrade(), entries) {
            app.global::<Menu>().set_branch(entries);
        }
    }

    fn choose(&self, row: usize) {
        let action = self.menu.borrow().actions.get(row).copied();
        self.perform(action);
    }

    fn choose_in_branch(&self, row: usize) {
        let action = {
            let open = self.menu.borrow();
            let branch = open.branches.get(open.open_branch);
            branch.and_then(|(_, actions)| actions.get(row).copied())
        };
        self.perform(action);
    }

    fn perform(&self, action: Option<Action>) {
        let OpenMenu { songs, .. } = self.menu.take();
        if let Some(app) = self.app.upgrade() {
            app.global::<Menu>().set_open(false);
        }
        let Some(action) = action else { return };
        match action {
            Action::Play => self.play(&songs, false),
            Action::Shuffle => self.play(&songs, true),
            Action::PlayNext => self.play_next(&songs),
            Action::PlayLater => self.play_later(&songs),
            Action::ChoosePlaylist => {}
            Action::AddTo(id) => self.add_to_playlist(id, &songs, None),
            Action::AddToNew => {
                self.create_playlist("New playlist", Content::Songs(paths_of(&songs)))
            }
            Action::Edit => self.edit_songs(&songs),
            Action::Share => self.open_share(songs),
            Action::ShowArtists => self.show_group_of(&songs[0], Page::Artists),
            Action::ShowArtist(index) => self.show_artist(&songs[0].tags.artists[index]),
            Action::ShowAlbum => self.show_group_of(&songs[0], Page::Albums),
            Action::ShowInList => self.locate_current(),
            Action::TakeOut => self.take_out_of_playlist(&songs),
            Action::DeleteSongs => self.ask_to_delete(&songs),
            Action::OpenFolder => show_in_file_manager(&songs[0].path),
            Action::Rename(id) => self.set_renaming(Some(id)),
            Action::Duplicate(shelf) => self.duplicate(shelf),
            Action::Export(shelf) => self.export_playlist(shelf),
            Action::Delete(id) => self.ask_to_delete_playlist(id),
            Action::NewPlaylist => self.create_playlist("New playlist", Content::Songs(Vec::new())),
            Action::NewSmartPlaylist => {
                self.create_playlist("New smart playlist", Content::Smart(String::new()))
            }
            Action::Import => import_playlist(),
            Action::UseDefaultOutput => self.use_output(None),
            Action::UseOutput(row) => self.use_output(Some(row)),
            Action::UsePreset(row) => self.use_preset(row),
            Action::SortAlbums(order) => self.sort_albums(order),
            Action::UseTool(tool) => self.use_tool(tool),
            Action::UsePattern(pattern_use) => self.open_pattern(pattern_use),
            Action::AddField(field) => self.add_field(field.clone()),
            Action::NameField => self.name_field(),
            Action::RevertSongs => self.revert_chosen(),
            Action::LookUp => self.look_up(),
            Action::UseMatch(index) => self.use_match(index),
        }
    }

    fn duplicate(&self, shelf: Shelf) {
        let songs = || Content::Songs(paths_of(&self.songs_on(shelf)));
        let shelves = self.shelves.borrow();
        let content = match shelf {
            Shelf::Own(id) => shelves.get(id).map(|playlist| playlist.content.clone()),
            Shelf::BuiltIn(_) => None,
        };
        let name = format!("{} copy", shelves.name_of(shelf));
        drop(shelves);
        let content = content.unwrap_or_else(songs);
        self.create_playlist(&name, content);
    }
}

fn delete_line(songs: &[Arc<Track>]) -> Line {
    let label = match songs.len() {
        1 => "Delete song".into(),
        count => format!("Delete {}", song_count(count)),
    };
    line(&label, Action::DeleteSongs).separated().destructive()
}

fn artist_line(song: &Track) -> Line {
    let artists = &song.tags.artists;
    let go = line("Go to artist", Action::ShowArtists);
    if artists.len() < 2 {
        return go;
    }
    let each = artists.iter().enumerate();
    let mut branch: Vec<Line> = each
        .map(|(index, name)| line(name, Action::ShowArtist(index)))
        .collect();
    branch.push(line("All of them", Action::ShowArtists).separated());
    go.leading_to(branch)
}

fn show_in_file_manager(song: &Path) {
    if let Some(folder) = song.parent() {
        report("file manager", open::that_detached(folder));
    }
}
