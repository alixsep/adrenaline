use std::path::{Path, PathBuf};

use adrenaline::files::is_same_folder;
use adrenaline::library::catalog::Catalog;
use adrenaline::library::folder::LibraryFolder;
use adrenaline::library::names::{Locations, MusicFolder};
use adrenaline::library::store::{Result, Store};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::dialogs;
use crate::errors::report;
use crate::session::Session;
use crate::wording::song_count;
use crate::{App, FolderRow, Preferences};

impl Session {
    pub fn connect_folders(&self, app: &App) {
        let page = app.global::<Preferences>();
        page.on_add_folder(|| {
            dialogs::choose_folder("Add a music folder", Session::add_folder);
        });
        page.on_find_folder(|row| {
            dialogs::choose_folder("Where is this folder now?", move |session, place| {
                let folder = session.music_folders().into_iter().nth(row.max(0) as usize);
                if let Some(folder) = folder {
                    session.locate_folder(&folder, &place);
                }
            });
        });
    }

    fn music_folders(&self) -> Vec<MusicFolder> {
        self.with_store("music folders", |store| store.music_folders())
            .unwrap_or_default()
    }

    pub fn library_folders(&self) -> Vec<PathBuf> {
        let folders = self.music_folders().into_iter();
        folders.map(|folder| folder.place).collect()
    }

    /// Where new songs go.
    pub fn library_folder(&self) -> Option<PathBuf> {
        let mut folders = self.music_folders().into_iter();
        let folder = folders.find(|folder| folder.is_located && folder.place.is_dir())?;
        Some(folder.place)
    }

    fn add_folder(&self, place: PathBuf) {
        let inbox = self.settings.borrow().inbox.clone();
        if inbox.is_some_and(|inbox| is_same_folder(&inbox, &place)) {
            self.notify(
                "New songs arrive in that folder. Choose another one, or change your inbox first",
            );
            return;
        }
        self.change_folders(|store| store.add_folder(&place));
    }

    pub fn ask_to_remove_folder(&self, row: usize) {
        let Some(folder) = self.music_folders().into_iter().nth(row) else {
            return;
        };
        self.ask(
            "Remove this folder from your library?",
            "Its songs stay where they are, and Adrenaline stops showing them. Add the folder again and their plays and ratings are back.",
            "Remove",
            move |session| {
                session.change_folders(|store| store.remove_folder(&folder.key));
            },
        );
    }

    fn locate_folder(&self, folder: &MusicFolder, place: &Path) {
        let found = self.change_folders(|store| store.locate_folder(&folder.key, place));
        if found == Some(false) {
            self.notify("Most of its songs are not in there, so nothing was changed");
        }
    }

    fn change_folders<T>(&self, change: impl FnOnce(&mut Store) -> Result<T>) -> Option<T> {
        if self.is_busy() {
            return None;
        }
        let (outcome, locations, tracks) = self.with_store("music folders", |store| {
            let outcome = change(store)?;
            Ok((outcome, store.locations().clone(), store.tracks()?))
        })?;
        self.dismiss_notice();
        self.remember_locations(locations);
        self.replace_catalog(Catalog::new(tracks));
        self.watch_library();
        self.follow_shared_library();
        self.follow_folders();
        Some(outcome)
    }

    pub fn remember_locations(&self, locations: Locations) {
        self.set_library(LibraryFolder::at(self.library().path(), locations.clone()));
        if self.settings.borrow().music_folders != locations {
            self.settings.borrow_mut().music_folders = locations;
            report("settings", self.save_settings());
        }
    }

    /// Songs change between the library and the inbox when their folders do.
    pub fn follow_folders(&self) {
        let territory = self.with_store("music folders", |store| store.territory());
        if let Some(territory) = territory {
            self.inbox
                .borrow_mut()
                .forget(|song| territory.is_music(song));
        }
        self.read_inbox_folder();
        self.rescan();
    }

    pub fn show_library_folders(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let catalog = self.catalog();
        let folders = self.music_folders();
        let page = app.global::<Preferences>();
        page.set_library_summary(
            match folders.len() {
                0 => "Add the folder your songs live in. Nothing in it is changed.".into(),
                1 => format!("{} in one folder", song_count(catalog.len())),
                count => format!("{} in {count} folders", song_count(catalog.len())),
            }
            .into(),
        );
        let library = self.library();
        page.set_library_folder(library.path().to_string_lossy().as_ref().into());
        page.set_library_note(match folders.len() {
            0 => "A new library".into(),
            _ => format!("A library with {}", song_count(catalog.len())).into(),
        });
        let lost = folders.iter().position(|folder| !folder.is_located);
        page.set_lost_folder(lost.map_or(-1, |row| row as i32));
        let rows = folders.iter().map(|folder| {
            let is_here = folder.is_located && folder.place.is_dir();
            let inside = catalog.tracks();
            let inside = inside.filter(|track| track.path.starts_with(&folder.place));
            let songs = song_count(inside.count());
            FolderRow {
                path: folder.place.to_string_lossy().as_ref().into(),
                note: match (folder.is_located, is_here) {
                    (false, _) => format!("{songs}, not found on this computer yet").into(),
                    (true, false) => format!("{songs}, not available right now").into(),
                    _ => songs.into(),
                },
                is_missing: !is_here,
            }
        });
        page.set_folders(ModelRc::new(VecModel::from_iter(rows)));
        self.suggest_inbox_folder();
    }
}
