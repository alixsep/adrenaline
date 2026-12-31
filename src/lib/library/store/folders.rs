use std::panic::UnwindSafe;
use std::path::{Path, PathBuf};

use rusqlite::functions::FunctionFlags;
use rusqlite::params;

use super::{Result, Store};
use crate::checkup::approvals::ApprovalKind;
use crate::files::is_same_folder;
use crate::library::anchor::{Anchor, from_bytes};
use crate::library::names::{Locations, MusicFolder, Names, name_of_folder};
use crate::library::territory::Territory;

const NAMED_FILES: [(&str, &str); 13] = [
    ("tracks", "path"),
    ("statistics", "path"),
    ("listens", "path"),
    ("playlist_songs", "path"),
    ("last_queue", "path"),
    ("lyrics", "path"),
    ("waveforms", "path"),
    ("covers", "path"),
    ("inbox_edits", "path"),
    ("inboxes", "path"),
    ("changes", "original"),
    ("changes", "backup"),
    ("changes", "result"),
];
const SONGS_TRIED: usize = 40;

impl Store {
    pub fn folders(&self) -> Result<Vec<PathBuf>> {
        let folders = self.music_folders()?.into_iter();
        Ok(folders.map(|folder| folder.place).collect())
    }

    /// In the order they were added.
    pub fn music_folders(&self) -> Result<Vec<MusicFolder>> {
        self.folders_where("in_use")
    }

    /// Removed folders still name their songs, so that nothing is forgotten when they come back.
    pub(super) fn names(&self) -> Result<Names> {
        let folders = self.folders_where("key != ''")?;
        Ok(Names::new(self.anchor.clone(), folders))
    }

    fn folders_where(&self, condition: &str) -> Result<Vec<MusicFolder>> {
        self.connection
            .prepare_cached(&format!(
                "SELECT key, path FROM music_folders WHERE {condition} ORDER BY id"
            ))?
            .query_map([], |row| {
                let (key, path): (String, Vec<u8>) = (row.get(0)?, row.get(1)?);
                let last_seen = self.anchor.path(path);
                let is_elsewhere = self.is_elsewhere(&last_seen);
                let own = self.locations.get(&key).filter(|_| is_elsewhere).cloned();
                Ok(MusicFolder {
                    key,
                    is_located: !is_elsewhere || own.is_some(),
                    place: own.unwrap_or(last_seen),
                })
            })?
            .collect()
    }

    /// Where this system has the folders that are not on the drive of a shared library.
    pub fn locations(&self) -> &Locations {
        &self.locations
    }

    pub fn use_locations(&mut self, locations: Locations) {
        self.locations = locations;
    }

    /// Remembers folders that are where another system has them, once their songs are really there.
    pub fn locate_folders(&mut self) -> Result<()> {
        for folder in self.music_folders()? {
            if !folder.is_located && self.holds_songs_of(&folder.key, &folder.place)? {
                self.locations.insert(folder.key, folder.place);
            }
        }
        Ok(())
    }

    /// A folder that is already known, here or on another system, is taken up again with everything about its songs.
    pub fn add_folder(&mut self, place: &Path) -> Result<()> {
        let known = self.folders_where("key != ''")?;
        let is_here =
            |folder: &&MusicFolder| folder.is_located && is_same_folder(&folder.place, place);
        if let Some(folder) = known.iter().find(is_here) {
            return self.set_in_use(&folder.key, true);
        }
        for folder in self.music_folders()? {
            let is_lost = !folder.is_located || !folder.place.is_dir();
            let is_empty = self.some_songs_of(&folder.key)?.is_empty();
            if is_lost && !is_empty && self.locate_folder(&folder.key, place)? {
                return Ok(());
            }
        }
        let before = self.names()?;
        let key = format!("{:08x}", fastrand::u32(..));
        self.remember(&key, place);
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO music_folders (key, path) VALUES (?1, ?2)",
            params![key, self.anchor.stored(place)],
        )?;
        self.name_songs_by(&key, &before)?;
        transaction.commit()
    }

    pub fn remove_folder(&self, key: &str) -> Result<()> {
        self.set_in_use(key, false)
    }

    fn set_in_use(&self, key: &str, in_use: bool) -> Result<()> {
        self.connection.execute(
            "UPDATE music_folders SET in_use = ?2 WHERE key = ?1",
            params![key, in_use],
        )?;
        Ok(())
    }

    /// Tells whether the songs of the folder are really there. If not, nothing changes.
    pub fn locate_folder(&mut self, key: &str, place: &Path) -> Result<bool> {
        if !self.holds_songs_of(key, place)? {
            return Ok(false);
        }
        let before = self.names()?;
        let known = self.folders_where("key != ''")?.into_iter();
        let doubles = known.filter(|other| {
            other.key != key && other.is_located && is_same_folder(&other.place, place)
        });
        let doubles: Vec<String> = doubles.map(|folder| folder.key).collect();
        self.remember(key, place);
        let transaction = self.connection.unchecked_transaction()?;
        if !self.is_elsewhere(place) {
            transaction.execute(
                "UPDATE music_folders SET path = ?2 WHERE key = ?1",
                params![key, self.anchor.stored(place)],
            )?;
        }
        for double in doubles {
            transaction.execute("DELETE FROM music_folders WHERE key = ?1", [double])?;
        }
        self.name_songs_by(key, &before)?;
        transaction.commit()?;
        Ok(true)
    }

    /// Every system can reach a place outside the drive of a shared library under another path.
    fn is_elsewhere(&self, place: &Path) -> bool {
        self.anchor.is_set() && !self.anchor.holds(place)
    }

    fn remember(&mut self, key: &str, place: &Path) {
        if self.is_elsewhere(place) {
            self.locations.insert(key.to_owned(), place.to_owned());
        }
    }

    fn holds_songs_of(&self, key: &str, place: &Path) -> Result<bool> {
        let songs = self.some_songs_of(key)?;
        let found = songs.iter().filter(|song| place.join(song).is_file());
        Ok(place.is_dir() && found.count() * 2 >= songs.len())
    }

    /// The ways from the folder to them.
    fn some_songs_of(&self, key: &str) -> Result<Vec<PathBuf>> {
        let start = name_of_folder(key);
        self.connection
            .prepare_cached(
                "SELECT substr(path, length(?1) + 1) FROM tracks
                 WHERE substr(path, 1, length(?1)) = ?1 ORDER BY random() LIMIT ?2",
            )?
            .query_map(params![start, SONGS_TRIED], |row| {
                Ok(from_bytes(row.get(0)?))
            })?
            .collect()
    }

    pub fn territory(&self) -> Result<Territory> {
        Ok(Territory {
            music: self.folders()?,
            inboxes: self.inboxes()?,
        })
    }

    /// The inboxes of all systems, so that none of them takes the songs in there for music.
    pub fn inboxes(&self) -> Result<Vec<PathBuf>> {
        let names = self.names()?;
        self.connection
            .prepare_cached("SELECT path FROM inboxes")?
            .query_map([], |row| Ok(names.path(row.get(0)?)))?
            .collect()
    }

    pub fn add_inbox(&self, folder: &Path) -> Result<()> {
        self.connection.execute(
            "INSERT OR IGNORE INTO inboxes (path) VALUES (?1)",
            [self.names()?.stored(folder)],
        )?;
        Ok(())
    }

    pub fn remove_inbox(&self, folder: &Path) -> Result<()> {
        self.connection.execute(
            "DELETE FROM inboxes WHERE path = ?1",
            [self.names()?.stored(folder)],
        )?;
        Ok(())
    }

    /// Songs were named by the place of their folder before folders had keys.
    pub(super) fn give_folders_keys(&self) -> Result<()> {
        let query = "SELECT EXISTS (SELECT 1 FROM music_folders WHERE key = '')";
        if !self.connection.query_row(query, [], |row| row.get(0))? {
            return Ok(());
        }
        let before = self.names()?;
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "UPDATE music_folders SET key = lower(hex(randomblob(4))) WHERE key = ''",
            [],
        )?;
        let after = self.names()?;
        self.rename_files(move |stored| after.stored(&before.path(stored)))?;
        transaction.commit()
    }

    /// Names every file from another place, and those in the folder `from` as if they were in `to`.
    pub(in crate::library) fn name_files_from(
        &mut self,
        anchor: Anchor,
        from: &Path,
        to: &Path,
    ) -> Result<()> {
        let before = self.names()?;
        let folders = self.folders_where("key != ''")?;
        let after = Names::new(anchor.clone(), folders.clone());
        let (from, to) = (from.to_owned(), to.to_owned());
        let transaction = self.connection.unchecked_transaction()?;
        self.rename_files(move |stored| {
            let path = before.path(stored);
            match path.strip_prefix(&from) {
                Ok(inside) => after.stored(&to.join(inside)),
                Err(_) => after.stored(&path),
            }
        })?;
        for MusicFolder { key, place, .. } in folders {
            transaction.execute(
                "UPDATE music_folders SET path = ?2 WHERE key = ?1",
                params![key, anchor.stored(&place)],
            )?;
        }
        transaction.execute("DELETE FROM shared", [])?;
        if anchor.is_set() {
            transaction.execute("INSERT INTO shared VALUES (1, 1)", [])?;
        }
        transaction.commit()?;
        self.anchor = anchor;
        self.choose_journal()
    }

    /// Songs that were known under another name before their folder was.
    fn name_songs_by(&self, key: &str, before: &Names) -> Result<()> {
        let (start, before, after) = (name_of_folder(key), before.clone(), self.names()?);
        self.rename_files(move |stored| match stored.starts_with(&start) {
            true => stored,
            false => after.stored(&before.path(stored)),
        })?;
        self.connection
            .execute("DELETE FROM tracks WHERE path != renamed(path)", [])?;
        Ok(())
    }

    /// A file that is already known under its new name keeps what is known there.
    fn rename_files(
        &self,
        rename: impl Fn(Vec<u8>) -> Vec<u8> + Send + UnwindSafe + 'static,
    ) -> Result<()> {
        self.connection.create_scalar_function(
            "renamed",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            move |context| Ok(rename(context.get(0)?)),
        )?;
        for (table, column) in NAMED_FILES {
            self.connection.execute(
                &format!("UPDATE OR IGNORE {table} SET {column} = renamed({column})"),
                [],
            )?;
        }
        for kind in ApprovalKind::ALL
            .into_iter()
            .filter(|kind| kind.is_of_file())
        {
            self.connection.execute(
                "UPDATE OR IGNORE approvals SET value = CAST(renamed(CAST(value AS BLOB)) AS TEXT)
                 WHERE kind = ?1",
                [kind.name()],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::checkup::inbox::find_songs;
    use crate::domain::track::Track;
    use crate::library::scanner::scan;

    fn add_songs(folder: &Path, songs: &[&str]) {
        fs::create_dir_all(folder).unwrap();
        for song in songs {
            fs::write(folder.join(song), "sound").unwrap();
        }
    }

    fn songs(store: &Store) -> Vec<(PathBuf, u8)> {
        let tracks = store.tracks().unwrap().into_iter();
        let mut songs: Vec<_> = tracks
            .map(|track: Track| (track.path, track.statistics.rating))
            .collect();
        songs.sort();
        songs
    }

    #[test]
    fn every_system_can_reach_the_music_under_another_path() {
        let root = tempfile::tempdir().unwrap();
        let at = |path: &str| root.path().join(path);
        let library = at("ssd/library.db");
        fs::create_dir(at("ssd")).unwrap();
        let open = |locations: &Locations| {
            let mut store = Store::open(&library).unwrap();
            store.anchor = Anchor::on_drive(&at("ssd"), &at("ssd"));
            store.use_locations(locations.clone());
            store.locate_folders().unwrap();
            store
        };
        let scanned = |store: &mut Store| {
            let report = scan(store).unwrap();
            (report.added, report.updated, report.removed)
        };

        add_songs(&at("linux/usb"), &["a.mp3", "b.mp3"]);
        let mut linux = open(&Locations::new());
        linux.add_folder(&at("linux/usb")).unwrap();
        assert_eq!(scanned(&mut linux), (2, 0, 0));
        linux.set_rating(&[&at("linux/usb/a.mp3")], 4).unwrap();
        let on_linux = linux.locations().clone();

        fs::create_dir(at("windows")).unwrap();
        fs::rename(at("linux/usb"), at("windows/usb")).unwrap();
        add_songs(&at("linux/usb"), &["another song.mp3"]);
        add_songs(&at("other"), &["c.mp3"]);
        let mut windows = open(&Locations::new());
        let folder = windows.music_folders().unwrap().remove(0);
        assert!(!folder.is_located, "a folder of that name is not enough");
        assert_eq!(scanned(&mut windows), (0, 0, 0));
        assert!(!windows.locate_folder(&folder.key, &at("other")).unwrap());
        windows.add_folder(&at("windows/usb")).unwrap();
        assert_eq!(windows.folders().unwrap(), [at("windows/usb")]);
        assert_eq!(scanned(&mut windows), (0, 0, 0));
        let expected = [(at("windows/usb/a.mp3"), 4), (at("windows/usb/b.mp3"), 0)];
        assert_eq!(songs(&windows), expected);

        windows.remove_folder(&folder.key).unwrap();
        assert_eq!(scanned(&mut windows), (0, 0, 2));
        windows.add_folder(&at("windows/usb")).unwrap();
        assert_eq!(scanned(&mut windows), (2, 0, 0));
        assert_eq!(songs(&windows), expected);

        let linux = open(&on_linux);
        assert_eq!(linux.folders().unwrap(), [at("linux/usb")]);
        assert_eq!(songs(&linux)[0], (at("linux/usb/a.mp3"), 4));
    }

    #[test]
    fn a_folder_that_was_added_twice_becomes_one_again() {
        let root = tempfile::tempdir().unwrap();
        let (old, new) = (root.path().join("old"), root.path().join("new"));
        add_songs(&old, &["a.mp3", "b.mp3"]);
        let mut store = Store::in_memory().unwrap();
        store.add_folder(&old).unwrap();
        scan(&mut store).unwrap();
        store.set_rating(&[&old.join("a.mp3")], 4).unwrap();

        add_songs(&new, &["x.mp3"]);
        store.add_folder(&new).unwrap();
        for song in ["a.mp3", "b.mp3"] {
            fs::rename(old.join(song), new.join(song)).unwrap();
        }
        scan(&mut store).unwrap();
        store.set_rating(&[&new.join("b.mp3")], 2).unwrap();
        let key = store.music_folders().unwrap().remove(0).key;
        assert!(store.locate_folder(&key, &new).unwrap());
        scan(&mut store).unwrap();
        let expected = [("a.mp3", 4), ("b.mp3", 2), ("x.mp3", 0)];
        assert_eq!(
            songs(&store),
            expected.map(|(song, rating)| (new.join(song), rating))
        );
    }

    #[test]
    fn folders_can_lie_inside_each_other() {
        let root = tempfile::tempdir().unwrap();
        let music = root.path().join("Music");
        let (inbox, live) = (music.join("Inbox"), music.join("Inbox/Live"));
        for (folder, song) in [(&music, "a.mp3"), (&inbox, "b.mp3"), (&live, "c.mp3")] {
            add_songs(folder, &[song]);
        }
        add_songs(&music.join(".Trash-1000"), &["gone.mp3"]);
        let mut store = Store::in_memory().unwrap();
        store.add_folder(&music).unwrap();
        scan(&mut store).unwrap();
        assert_eq!(songs(&store).len(), 3);
        store.set_rating(&[&live.join("c.mp3")], 5).unwrap();

        store.add_inbox(&inbox).unwrap();
        scan(&mut store).unwrap();
        assert_eq!(songs(&store), [(music.join("a.mp3"), 0)]);
        store.add_folder(&live).unwrap();
        scan(&mut store).unwrap();
        let expected = [(live.join("c.mp3"), 5), (music.join("a.mp3"), 0)];
        assert_eq!(songs(&store), expected);
        let waiting = find_songs(std::slice::from_ref(&inbox), &store.territory().unwrap());
        assert_eq!(waiting, [inbox.join("b.mp3")]);
    }
}
