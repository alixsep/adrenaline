use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use super::anchor::Anchor;
use super::backup::{self, BEFORE_RESTORING, BackupError, Opened};
use super::names::Locations;
use super::store::{self, Store};

const DATABASE: &str = "library.db";
const NEW_FOLDER: &str = "Adrenaline";

/// Everything that makes up a library apart from the songs.
#[derive(Debug, Clone)]
pub struct LibraryFolder {
    path: PathBuf,
    /// Only what this system knows, which is why it is kept in its settings.
    pub locations: Locations,
}

impl PartialEq for LibraryFolder {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
    }
}

impl LibraryFolder {
    pub fn at(path: impl Into<PathBuf>, locations: Locations) -> Self {
        Self {
            path: path.into(),
            locations,
        }
    }

    /// The library in a folder someone chose, or the place for a new one there.
    pub fn inside(chosen: &Path, locations: Locations) -> Self {
        let own = Self::at(chosen, locations);
        match own.has_library() {
            true => own,
            false => Self::at(chosen.join(NEW_FOLDER), own.locations),
        }
    }

    pub fn store(&self) -> store::Result<Store> {
        let mut store = Store::open(&self.database())?;
        store.use_locations(self.locations.clone());
        Ok(store)
    }

    /// For other programs: the library is never written to, not even to bring it up to date.
    pub fn read(&self) -> Result<Store, BackupError> {
        self.read_copy(&self.database())
    }

    /// Reads a copy kept elsewhere, whose files are named as they are beside this library.
    pub fn read_copy(&self, copy: &Path) -> Result<Store, BackupError> {
        let mut store = backup::read(copy, &self.database())?;
        store.use_locations(self.locations.clone());
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn database(&self) -> PathBuf {
        self.path.join(DATABASE)
    }

    pub fn copies(&self) -> PathBuf {
        self.path.join("copies")
    }

    pub fn backups(&self) -> PathBuf {
        self.path.join("undo")
    }

    pub fn has_library(&self) -> bool {
        self.database().is_file()
    }

    pub fn open(&self) -> Result<Opened, BackupError> {
        fs::create_dir_all(&self.path)?;
        backup::open_or_recover(&self.database(), &self.copies(), &self.locations)
    }

    /// A shared library is never started anew, since its drive may only be missing for now.
    pub fn open_shared(&self) -> Result<Opened, BackupError> {
        if !self.has_library() {
            return Err(BackupError::Missing);
        }
        let mut opened = self.open()?;
        if !opened.store.is_shared()? {
            opened.store.share(&self.database())?;
            opened.store.locate_folders()?;
        }
        Ok(opened)
    }

    /// Copies this library to `target`, which only becomes a library once everything is there.
    /// The one that was there before can be restored from its copies.
    pub fn copy_to(&self, target: &Self, is_shared: bool) -> Result<(), BackupError> {
        fs::create_dir_all(&target.path)?;
        let staged = target.path.join("library.new");
        self.store()?.copy_to(&staged)?;
        let anchor = match is_shared {
            true => Anchor::beside(&staged),
            false => Anchor::default(),
        };
        let mut store = Store::open_copy(&staged, &self.database())?;
        store.use_locations(self.locations.clone());
        store.name_files_from(anchor, &self.backups(), &target.backups())?;
        drop(store);
        copy_files(&self.backups(), &target.backups())?;
        if target.has_library() {
            fs::create_dir_all(target.copies())?;
            let before = target.copies().join(BEFORE_RESTORING);
            Store::open(&target.database())?.copy_to(&before)?;
        }
        Ok(fs::rename(staged, target.database())?)
    }
}

fn copy_files(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    for entry in WalkDir::new(from) {
        let entry = entry.map_err(io::Error::from)?;
        let target = to.join(entry.path().strip_prefix(from).unwrap_or(entry.path()));
        if entry.file_type().is_dir() {
            fs::create_dir_all(target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkup::approvals::{Approval, ApprovalKind};
    use crate::domain::track::Track;
    use crate::library::journal::{Journal, PlannedChange};
    use crate::library::store::MIGRATIONS;
    use crate::library::tags::TagEdit;

    #[test]
    fn reading_never_changes_a_library_and_needs_the_present_version() {
        let root = tempfile::tempdir().unwrap();
        let music = root.path().join("Music");
        fs::create_dir(&music).unwrap();
        let song = music.join("a.mp3");
        fs::write(&song, "sound").unwrap();
        let shared = LibraryFolder::inside(root.path(), Locations::new());
        assert!(matches!(shared.read(), Err(BackupError::Missing)));
        assert!(!shared.path().exists());

        let own = LibraryFolder::at(root.path().join("own"), Locations::new());
        let mut store = own.open().unwrap().store;
        store.add_folder(&music).unwrap();
        let track = Track {
            path: song.clone(),
            ..Track::default()
        };
        store.apply_scan(&[track], &[]).unwrap();
        own.copy_to(&shared, true).unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let copy = elsewhere.path().join("copy.db");
        fs::copy(shared.database(), &copy).unwrap();

        let before = fs::read(shared.database()).unwrap();
        for store in [own.read(), shared.read(), shared.read_copy(&copy)] {
            let store = store.unwrap();
            assert_eq!(store.tracks().unwrap()[0].path, song);
            assert!(store.set_rating(&[&song], 4).is_err());
        }
        for version in [0, MIGRATIONS.len() - 1, MIGRATIONS.len() + 1] {
            let connection = rusqlite::Connection::open(&copy).unwrap();
            connection
                .pragma_update(None, "user_version", version as i64)
                .unwrap();
            drop(connection);
            let found = fs::read(&copy).unwrap();
            let refused = shared.read_copy(&copy).err().unwrap();
            assert_eq!(
                matches!(refused, BackupError::Older),
                version < MIGRATIONS.len()
            );
            assert_eq!(fs::read(&copy).unwrap(), found);
        }
        assert_eq!(fs::read(shared.database()).unwrap(), before);
    }

    #[test]
    fn a_library_can_be_shared_and_taken_back_without_losing_anything() {
        let root = tempfile::tempdir().unwrap();
        let music = root.path().join("Music");
        fs::create_dir(&music).unwrap();
        let (before, after) = (music.join("a.mp3"), music.join("b.mp3"));
        fs::write(&before, "sound").unwrap();
        let own = LibraryFolder::at(root.path().join("own"), Locations::new());
        let mut store = own.open().unwrap().store;
        store.add_folder(&music).unwrap();
        let track = Track {
            path: before.clone(),
            ..Track::default()
        };
        store.apply_scan(&[track], &[]).unwrap();
        store.set_rating(&[&before], 4).unwrap();
        let change = PlannedChange {
            original: before.clone(),
            result: after.clone(),
            edit: TagEdit::default(),
        };
        let batch = Journal::new(&mut store, own.backups())
            .apply("Rename", &[change], |_| {})
            .unwrap()
            .batch
            .unwrap();
        let approvals = [
            Approval::of_file(ApprovalKind::NoCover, &after),
            Approval {
                kind: ApprovalKind::Filename,
                value: "b.mp3".into(),
            },
        ];
        store.approve(&approvals).unwrap();
        let old_copy = root.path().join("old.db");
        store.copy_to(&old_copy).unwrap();
        drop(store);

        let shared = LibraryFolder::inside(root.path(), Locations::new());
        assert!(shared.open_shared().is_err());
        assert!(!shared.has_library(), "a missing library is not replaced");
        own.copy_to(&shared, true).unwrap();
        assert_eq!(
            LibraryFolder::inside(shared.path(), Locations::new()),
            shared
        );
        let mut store = shared.open_shared().unwrap().store;
        let holds_what_it_should = |store: &Store| {
            let track = store.tracks().unwrap().remove(0);
            assert_eq!((track.path, track.statistics.rating), (after.clone(), 4));
            assert_eq!(store.folders().unwrap(), [music.as_path()]);
            let mut known = store.approvals().unwrap();
            known.sort_by_key(|approval| approval.kind as u8);
            assert_eq!(known, [approvals[1].clone(), approvals[0].clone()]);
        };
        let names_from_the_top = |store: &Store| -> u32 {
            let query = "SELECT (SELECT COUNT(*) FROM tracks WHERE CAST(path AS TEXT) LIKE '/%')
                              + (SELECT COUNT(*) FROM approvals WHERE value LIKE '/%')
                              + (SELECT COUNT(*) FROM changes WHERE CAST(backup AS TEXT) LIKE '/%')";
            store
                .connection
                .query_row(query, [], |row| row.get(0))
                .unwrap()
        };
        holds_what_it_should(&store);
        assert_eq!(names_from_the_top(&store), 0);
        store.swap_for(&old_copy, &shared.copies()).unwrap();
        holds_what_it_should(&store);
        assert!(store.is_shared().unwrap());

        own.copy_to(
            &LibraryFolder::at(root.path().join("again"), Locations::new()),
            true,
        )
        .unwrap();
        shared.copy_to(&own, false).unwrap();
        let mut store = own.open().unwrap().store;
        holds_what_it_should(&store);
        assert_eq!(names_from_the_top(&store), 1);
        assert!(own.copies().join(BEFORE_RESTORING).exists());
        let undone = Journal::new(&mut store, own.backups()).undo(batch).unwrap();
        assert_eq!(undone.changed, std::slice::from_ref(&before));
        assert_eq!(fs::read(&before).unwrap(), b"sound");
    }
}
