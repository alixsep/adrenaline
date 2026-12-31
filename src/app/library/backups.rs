use std::path::PathBuf;

use adrenaline::library::backup::{BackupError, Recovery, copy_name};
use adrenaline::library::catalog::Catalog;
use adrenaline::library::folder::LibraryFolder;

use crate::dialogs::{self, Kind};
use crate::errors::report;
use crate::session::{Session, with_session};

const COPIES: Kind = Kind {
    name: "Library copies",
    extensions: &["db"],
};

impl Session {
    pub fn tell_about_recovery(&self, recovery: Recovery) {
        match recovery {
            Recovery::NotNeeded => {}
            Recovery::FromCopy => {
                self.notify("Your library was damaged and came back from its last daily copy")
            }
            Recovery::StartedOver => {
                self.notify("Your library was damaged. Add your music folder again in Settings")
            }
        }
    }

    pub fn save_copy(&self) {
        let library = self.library();
        dialogs::save_file(
            "Save a copy of your library",
            &COPIES,
            &copy_name(),
            move |target| library.store()?.copy_to(target),
        );
    }

    pub fn choose_copy(&self) {
        dialogs::choose_file(
            "Choose a copy of your library",
            &COPIES,
            Some(&self.library().copies()),
            Session::ask_to_restore,
        );
    }

    fn ask_to_restore(&self, copy: PathBuf) {
        self.ask(
            "Go back to this copy of your library?",
            "Plays, ratings and playlists from after it was made are replaced. Your song files stay as they are.",
            "Go back",
            |session| session.restore_copy(copy),
        );
    }

    fn restore_copy(&self, copy: PathBuf) {
        let library = self.library();
        self.replace_library("Restoring your library", move || {
            library.store()?.swap_for(&copy, &library.copies())?;
            Ok((library, "Your library is as it was in that copy".into()))
        });
    }

    /// The queue is emptied first, because songs can have other numbers in the new library.
    pub fn replace_library(
        &self,
        activity: &str,
        replace: impl FnOnce() -> Result<(LibraryFolder, String), BackupError> + Send + 'static,
    ) {
        if self.is_busy() {
            return;
        }
        self.set_busy(activity);
        let queue = self.player.borrow().saved_queue();
        self.control(|player| player.play_all(&[], None));
        let current = self.library();
        std::thread::spawn(move || {
            let (library, message) = replace().unwrap_or_else(|error| {
                (current, format!("Your library was left as it was: {error}"))
            });
            let opened = library.store().and_then(|mut store| {
                store.locate_folders()?;
                Ok((store.tracks()?, store.locations().clone()))
            });
            with_session(move |session| {
                session.set_busy("");
                session.undo_steps.borrow_mut().clear();
                session.use_library(library);
                if let Some((tracks, locations)) = report("library", opened) {
                    session.remember_locations(locations);
                    session.use_catalog(Catalog::new(tracks));
                }
                if let Some(queue) = queue {
                    let mut player = session.player.borrow_mut();
                    let is_shuffled = player.is_shuffled();
                    player.restore(queue, is_shuffled);
                }
                session.read_rules();
                session.show_rules();
                session.show_catalog();
                session.watch_library();
                session.follow_shared_library();
                session.watch_inbox();
                session.notify(&message);
                session.rescan();
            });
        });
    }
}
