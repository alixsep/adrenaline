use std::cmp::Ordering;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use chrono::Local;
use rusqlite::backup::Progress;
use rusqlite::{Connection, ErrorCode, MAIN_DB, OpenFlags};

use super::names::Locations;
use super::store::{self, MIGRATIONS, Store};
use crate::domain::track::Track;
use crate::files::name_of;

const COPIES_KEPT: usize = 5;
pub(super) const BEFORE_RESTORING: &str = "before-restoring.db";

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Database(#[from] rusqlite::Error),
    #[error("there is no library there")]
    Missing,
    #[error("this file is not a copy of an Adrenaline library")]
    Foreign,
    #[error("it was made by a newer version of Adrenaline")]
    Newer,
    #[error("it was made by an older version of Adrenaline")]
    Older,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    NotNeeded,
    FromCopy,
    StartedOver,
}

pub struct Opened {
    pub store: Store,
    pub tracks: Vec<Track>,
    pub recovery: Recovery,
}

/// Falls back on the newest usable copy when the library is damaged, and keeps the damaged file.
pub fn open_or_recover(
    database: &Path,
    copies: &Path,
    locations: &Locations,
) -> Result<Opened, BackupError> {
    let open = |recovery| -> Result<Opened, BackupError> {
        let mut store = Store::open(database)?;
        if store.version()? > MIGRATIONS.len() {
            return Err(BackupError::Newer);
        }
        store.use_locations(locations.clone());
        store.locate_folders()?;
        let tracks = store.tracks()?;
        Ok(Opened {
            store,
            tracks,
            recovery,
        })
    };
    match open(Recovery::NotNeeded) {
        Err(BackupError::Database(error)) if is_damage(&error) => {
            set_aside(database)?;
            let mut store = Store::open(database)?;
            let copies = daily_copies(copies)?;
            let is_restored = copies.iter().rev().any(|copy| store.restore(copy).is_ok());
            open(match is_restored {
                true => Recovery::FromCopy,
                false => Recovery::StartedOver,
            })
        }
        opened => opened,
    }
}

/// Nothing is migrated, so only a library of the present version can be read.
pub(super) fn read(database: &Path, original: &Path) -> Result<Store, BackupError> {
    if !database.is_file() {
        return Err(BackupError::Missing);
    }
    let mut store = Store::open_read_only(database)?;
    match store.version()?.cmp(&MIGRATIONS.len()) {
        Ordering::Less => return Err(BackupError::Older),
        Ordering::Greater => return Err(BackupError::Newer),
        Ordering::Equal => store.name_files_as_beside(original)?,
    }
    Ok(store)
}

impl Store {
    pub fn copy_to(&self, target: &Path) -> Result<(), BackupError> {
        let staged = target.with_extension("part");
        remove_if_present(&staged)?;
        let name = staged.to_str().ok_or(ErrorKind::InvalidFilename);
        self.connection
            .execute("VACUUM INTO ?1", [name.map_err(io::Error::from)?])?;
        Ok(fs::rename(staged, target)?)
    }

    /// A copy from before or after the library was shared is renamed to fit it.
    pub fn restore(&mut self, copy: &Path) -> Result<(), BackupError> {
        check(copy)?;
        self.connection
            .restore(MAIN_DB, copy, None::<fn(Progress)>)?;
        self.migrate()?;
        Ok(self.keep_own_names(copy)?)
    }

    /// The present state is copied first, so that restoring can itself be taken back.
    pub fn swap_for(&mut self, copy: &Path, copies: &Path) -> Result<(), BackupError> {
        check(copy)?;
        fs::create_dir_all(copies)?;
        let is_the_same = copy == copies.join(BEFORE_RESTORING);
        if !is_the_same {
            self.copy_to(&copies.join(BEFORE_RESTORING))?;
        }
        self.restore(copy)
    }

    /// An empty library is never copied, because it would push out the copies of a full one.
    pub fn keep_daily_copy(&self, copies: &Path) -> Result<(), BackupError> {
        let target = copies.join(copy_name());
        let query = "SELECT EXISTS (SELECT 1 FROM tracks)";
        let has_songs: bool = self.connection.query_row(query, [], |row| row.get(0))?;
        if !has_songs || target.exists() {
            return Ok(());
        }
        fs::create_dir_all(copies)?;
        self.copy_to(&target)?;
        let kept = daily_copies(copies)?;
        for outdated in &kept[..kept.len().saturating_sub(COPIES_KEPT)] {
            fs::remove_file(outdated)?;
        }
        Ok(())
    }
}

pub fn copy_name() -> String {
    Local::now().format("library-%F.db").to_string()
}

/// Oldest first.
fn daily_copies(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let is_daily = |path: &PathBuf| {
        let name = name_of(path);
        let date = name.strip_prefix("library-");
        date.and_then(|date| date.strip_suffix(".db"))
            .is_some_and(|date| date.len() == "2026-12-24".len())
    };
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let paths = entries.map(|entry| Ok(entry?.path()));
    let mut copies: Vec<PathBuf> = paths.collect::<io::Result<_>>()?;
    copies.retain(is_daily);
    copies.sort();
    Ok(copies)
}

fn check(copy: &Path) -> Result<(), BackupError> {
    let inspect = || -> store::Result<(String, usize, bool)> {
        let connection = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let one = |query| connection.query_row(query, [], |row| row.get(0));
        let health = one("PRAGMA quick_check(1)")?;
        let version = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let query = "SELECT COUNT(*) = 2 FROM sqlite_schema WHERE name IN ('tracks', 'statistics')";
        let is_library = connection.query_row(query, [], |row| row.get(0))?;
        Ok((health, version, is_library))
    };
    match inspect().map_err(|_| BackupError::Foreign)? {
        (_, version, true) if version > MIGRATIONS.len() => Err(BackupError::Newer),
        (health, _, true) if health == "ok" => Ok(()),
        _ => Err(BackupError::Foreign),
    }
}

fn set_aside(database: &Path) -> io::Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let with = |suffix: &str| {
            let mut name = database.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        match fs::rename(with(suffix), with(&format!("{suffix}.damaged"))) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn is_damage(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

fn remove_if_present(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_library_comes_back_from_its_newest_copy() {
        let folder = tempfile::tempdir().unwrap();
        let database = folder.path().join("library.db");
        let copies = folder.path().join("copies");
        let song = Path::new("/music/song.mp3");
        let track = |path: &Path| Track {
            path: path.into(),
            ..Track::default()
        };

        let mut store = Store::open(&database).unwrap();
        store.keep_daily_copy(&copies).unwrap();
        assert!(!copies.exists(), "an empty library is not worth a copy");

        store.apply_scan(&[track(song)], &[]).unwrap();
        store.set_rating(&[song], 4).unwrap();
        fs::create_dir(&copies).unwrap();
        for day in 1..=6 {
            fs::write(copies.join(format!("library-2020-01-0{day}.db")), "old").unwrap();
        }
        store.keep_daily_copy(&copies).unwrap();
        assert_eq!(daily_copies(&copies).unwrap().len(), COPIES_KEPT);
        drop(store);

        fs::write(&database, vec![7; 20_000]).unwrap();
        let mut opened = open_or_recover(&database, &copies, &Locations::new()).unwrap();
        assert_eq!(opened.recovery, Recovery::FromCopy);
        assert_eq!(opened.tracks[0].statistics.rating, 4);
        assert!(folder.path().join("library.db.damaged").exists());

        let copy = folder.path().join("mine.db");
        opened.store.copy_to(&copy).unwrap();
        opened.store.set_rating(&[song], 1).unwrap();
        opened.store.swap_for(&copy, &copies).unwrap();
        let rating = |store: &Store| store.tracks().unwrap()[0].statistics.rating;
        assert_eq!(rating(&opened.store), 4);
        let before = copies.join(BEFORE_RESTORING);
        opened.store.swap_for(&before, &copies).unwrap();
        assert_eq!(rating(&opened.store), 1);

        fs::write(&copy, "something else").unwrap();
        let refused = opened.store.swap_for(&copy, &copies);
        assert!(matches!(refused, Err(BackupError::Foreign)));
        assert_eq!(rating(&opened.store), 1);
    }
}
