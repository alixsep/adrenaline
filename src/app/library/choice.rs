use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use adrenaline::library::backup::{BackupError, Opened};
use adrenaline::library::catalog::Catalog;
use adrenaline::library::folder::LibraryFolder;
use adrenaline::library::store;
use adrenaline::playlists::Playlist;
use adrenaline::settings::Settings;
use anyhow::{Context, ensure};
use slint::{ComponentHandle, PlatformError, Weak};

use crate::LibraryMissing;
use crate::errors::report;
use crate::session::Session;
use crate::task::{Task, Wanted};
use crate::updates::Update;

const TIME_BETWEEN_LOOKS: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
enum Answer {
    TryAgain,
    UseOwn,
}

pub fn open_library(
    settings: &mut Settings,
    own: &LibraryFolder,
    downloads: &Path,
) -> anyhow::Result<Option<(LibraryFolder, Opened)>> {
    while let Some(folder) = &settings.shared_library {
        let shared = LibraryFolder::at(folder, settings.music_folders.clone());
        match shared.open_shared() {
            Ok(opened) => return Ok(Some((shared, opened))),
            Err(error) => match ask_about(&shared, &error, downloads)? {
                Some(Answer::TryAgain) => {}
                Some(Answer::UseOwn) => settings.shared_library = None,
                None => return Ok(None),
            },
        }
    }
    Ok(Some((own.clone(), own.open()?)))
}

fn ask_about(
    library: &LibraryFolder,
    error: &BackupError,
    downloads: &Path,
) -> Result<Option<Answer>, PlatformError> {
    let question = LibraryMissing::new()?;
    question.set_folder(library.path().to_string_lossy().as_ref().into());
    question.set_reason(error.to_string().into());
    let answer = Rc::new(Cell::new(None));
    let give = |given| {
        let (answer, question) = (answer.clone(), question.as_weak());
        move || {
            answer.set(Some(given));
            if let Some(question) = question.upgrade() {
                let _ = question.hide();
            }
        }
    };
    question.set_needs_update(matches!(error, BackupError::Newer));
    let (asking, downloads) = (question.as_weak(), downloads.to_owned());
    question.on_update(move || update(&asking, &downloads));
    question.on_try_again(give(Answer::TryAgain));
    question.on_use_own(give(Answer::UseOwn));
    question.run()?;
    Ok(answer.get())
}

/// There is no session yet, so nothing has to be saved before the new version starts.
fn update(question: &Weak<LibraryMissing>, downloads: &Path) {
    if let Some(question) = question.upgrade() {
        question.set_updating(true);
    }
    let (question, downloads) = (question.clone(), downloads.to_owned());
    std::thread::spawn(move || {
        let updated = install_newest(&downloads);
        let _ = question.upgrade_in_event_loop(move |question| {
            question.set_updating(false);
            match updated {
                Ok(()) => {
                    let _ = question.hide();
                }
                Err(error) => {
                    eprintln!("update: {error:#}");
                    question.set_problem(format!("That did not work: {error}.").into());
                }
            }
        });
    });
}

fn install_newest(downloads: &Path) -> anyhow::Result<()> {
    let update = Update::look(downloads)?.context("the newer version is not released yet")?;
    ensure!(
        update.can_install(),
        "this copy cannot update itself, so get the new version the way you got this one"
    );
    update.install()?;
    update.start_again(&[]);
    Ok(())
}

fn follow(library: &LibraryFolder, wanted: &Wanted) -> store::Result<()> {
    let store = library.store()?;
    let mut seen = store.data_version()?;
    while wanted.holds() {
        std::thread::sleep(TIME_BETWEEN_LOOKS);
        // A shared drive can be out of reach for a while, so a failed look is simply repeated.
        let Ok(version) = store.data_version() else {
            continue;
        };
        if version == seen {
            continue;
        }
        if let (Ok(tracks), Ok(playlists)) = (store.tracks(), store.playlists()) {
            seen = version;
            let catalog = Catalog::new(tracks);
            wanted.with_session(move |session| session.take_in(catalog, &playlists));
        }
    }
    Ok(())
}

impl Session {
    /// Other computers can change a shared library while it is open here.
    pub fn follow_shared_library(&self) {
        let library = self.library();
        let task = (library != self.own_library).then(Task::default);
        if let Some(wanted) = task.as_ref().map(Task::wanted) {
            std::thread::spawn(move || report("shared library", follow(&library, &wanted)));
        }
        *self.following.borrow_mut() = task;
    }

    fn take_in(&self, catalog: Catalog, playlists: &[Playlist]) {
        let is_known = catalog.tracks().eq(self.catalog().tracks())
            && self.shelves.borrow().own() == playlists;
        let has_other_rules = self.read_rules();
        if has_other_rules {
            self.show_rules();
        }
        if !is_known || has_other_rules {
            self.replace_catalog(catalog);
        }
    }

    pub fn use_library(&self, library: LibraryFolder) {
        let is_other = library != self.library();
        let shared = (library != self.own_library).then(|| library.path().to_owned());
        self.remember_locations(library.locations.clone());
        self.set_library(library);
        if is_other {
            self.change_settings(|settings| settings.shared_library = shared);
        }
    }

    /// The first computer brings its library along and the others find it there.
    pub fn share_library(&self, folder: &Path) {
        let current = self.library();
        let shared = LibraryFolder::inside(folder, current.locations.clone());
        if shared == current {
            return;
        }
        if shared == self.own_library {
            self.replace_library("Opening your library", move || {
                shared.open()?;
                Ok((shared, "You now use the library in that folder".into()))
            });
            return;
        }
        self.replace_library("Moving your library", move || {
            if shared.has_library() {
                shared.open_shared()?;
                return Ok((
                    shared,
                    "You now use the library in that folder".into(),
                ));
            }
            current.copy_to(&shared, true)?;
            let message = "Your library is kept there now. Choose the same folder wherever else you use Adrenaline";
            Ok((shared, message.into()))
        });
    }

    pub fn stop_sharing_library(&self) {
        let current = self.library();
        let own = LibraryFolder::at(self.own_library.path(), current.locations.clone());
        self.replace_library("Copying your library", move || {
            current.copy_to(&own, false)?;
            Ok((own, "You have your own copy of the library again".into()))
        });
    }
}
