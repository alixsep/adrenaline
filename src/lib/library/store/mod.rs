mod changes;
pub mod checkup;
mod folders;
mod listens;
mod playlists;
mod queue;
mod rules;
mod tracks;

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::anchor::Anchor;
use super::names::Locations;
use crate::domain::track::Track;

pub use queue::SavedQueue;

pub(super) const MIGRATIONS: &[&str] = &[
    include_str!("migrations/001_initial.sql"),
    include_str!("migrations/002_approvals.sql"),
    include_str!("migrations/003_changes.sql"),
    include_str!("migrations/004_playlists.sql"),
    include_str!("migrations/005_last_queue.sql"),
    include_str!("migrations/006_lyrics.sql"),
    include_str!("migrations/007_waveforms.sql"),
    include_str!("migrations/008_read_tags_again.sql"),
    include_str!("migrations/009_covers_and_inbox_edits.sql"),
    include_str!("migrations/010_tempo.sql"),
    include_str!("migrations/011_unsent_listens.sql"),
    include_str!("migrations/012_listens.sql"),
    include_str!("migrations/013_outcomes.sql"),
    include_str!("migrations/014_shared.sql"),
    include_str!("migrations/015_names_beside_library.sql"),
    include_str!("migrations/016_adverts.sql"),
    include_str!("migrations/017_links_to_songs.sql"),
    include_str!("migrations/018_rules.sql"),
    include_str!("migrations/019_doubtful_adverts.sql"),
    include_str!("migrations/020_music_folders.sql"),
    include_str!("migrations/021_cover_sizes.sql"),
    include_str!("migrations/022_deleted_songs.sql"),
];

pub type Result<T> = rusqlite::Result<T>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub size: u64,
    pub modified: i64,
}

impl From<&Track> for FileStamp {
    fn from(track: &Track) -> Self {
        Self {
            size: track.file_size,
            modified: track.modified,
        }
    }
}

pub struct Store {
    pub(super) connection: Connection,
    anchor: Anchor,
    locations: Locations,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_copy(path, path)
    }

    /// Opens a copy whose files are still named as they were beside the original.
    pub(super) fn open_copy(path: &Path, original: &Path) -> Result<Self> {
        let mut store = Self::prepare(Connection::open(path)?)?;
        store.name_files_as_beside(original)?;
        store.give_folders_keys()?;
        Ok(store)
    }

    /// The file stays as it is, whatever version it has.
    pub(super) fn open_read_only(path: &Path) -> Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        Self::connected(Connection::open_with_flags(path, flags)?)
    }

    pub(super) fn name_files_as_beside(&mut self, original: &Path) -> Result<()> {
        if self.is_shared()? {
            self.anchor = Anchor::beside(original);
        }
        Ok(())
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(connection: Connection) -> Result<Self> {
        let mut store = Self::connected(connection)?;
        store.migrate()?;
        store.choose_journal()?;
        Ok(store)
    }

    fn connected(connection: Connection) -> Result<Self> {
        connection.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        Ok(Self {
            connection,
            anchor: Anchor::default(),
            locations: Locations::default(),
        })
    }

    /// The faster journal needs memory that computers on a network cannot share.
    fn choose_journal(&self) -> Result<()> {
        self.connection.execute_batch(match self.is_shared()? {
            true => "PRAGMA journal_mode = DELETE; PRAGMA synchronous = FULL;",
            false => "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;",
        })
    }

    pub(super) fn migrate(&mut self) -> Result<()> {
        let applied = self.version()?;
        for (index, migration) in MIGRATIONS.iter().enumerate().skip(applied) {
            let transaction = self.connection.transaction()?;
            transaction.execute_batch(migration)?;
            transaction.pragma_update(None, "user_version", index as i64 + 1)?;
            transaction.commit()?;
        }
        Ok(())
    }

    pub(super) fn is_shared(&self) -> Result<bool> {
        let query = "SELECT EXISTS (SELECT 1 FROM shared)";
        self.connection.query_row(query, [], |row| row.get(0))
    }

    pub(super) fn version(&self) -> Result<usize> {
        self.connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
    }

    /// Changes whenever another connection has written, from this computer or any other.
    pub fn data_version(&self) -> Result<i64> {
        self.connection
            .query_row("PRAGMA data_version", [], |row| row.get(0))
    }

    pub(super) fn share(&mut self, database: &Path) -> Result<()> {
        self.name_files_from(Anchor::beside(database), Path::new(""), Path::new(""))
    }

    /// Contents that came from a copy can name their files the other way. A shared library keeps its copies in a
    /// folder of its own, one below the place its files are named from.
    pub(super) fn keep_own_names(&mut self, copy: &Path) -> Result<()> {
        let own = self.anchor.clone();
        let is_shared = self.is_shared()?;
        if is_shared == own.is_set() {
            return self.give_folders_keys();
        }
        self.anchor = match is_shared {
            true => Anchor::beside(copy.parent().unwrap_or(copy)),
            false => Anchor::default(),
        };
        self.give_folders_keys()?;
        self.name_files_from(own, Path::new(""), Path::new(""))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use super::*;
    use crate::domain::listen::{Listen, Outcome};
    use crate::domain::track::{Statistics, Tags};
    use crate::library::dopamine::History;
    use crate::playlists::{Content, Playlist};

    fn track(path: &str) -> Track {
        Track {
            path: path.into(),
            tags: Tags {
                title: "Title".into(),
                artists: vec!["One".into(), "Two".into()],
                ..Tags::default()
            },
            file_size: 10,
            modified: 20,
            ..Track::default()
        }
    }

    fn played_at(started: i64) -> Listen {
        Listen {
            song: None,
            started,
            listened: Duration::from_secs(60),
            outcome: Outcome::Played,
        }
    }

    #[test]
    fn rescanning_a_track_keeps_its_identity_and_date_added() {
        let mut store = Store::in_memory().unwrap();
        store
            .apply_scan(
                &[Track {
                    added: 1,
                    ..track("/a.flac")
                }],
                &[],
            )
            .unwrap();
        let first = store.tracks().unwrap().remove(0);

        let mut edited = Track {
            added: 99,
            ..track("/a.flac")
        };
        edited.tags.title = "Edited".into();
        store.apply_scan(&[edited], &[]).unwrap();
        let second = store.tracks().unwrap().remove(0);

        assert_eq!((second.id, second.added), (first.id, 1));
        assert_eq!(second.tags.title, "Edited");
        assert_eq!(second.tags.artists, ["One", "Two"]);
    }

    #[test]
    fn importing_history_twice_changes_nothing_and_never_lowers_counts() {
        let mut store = Store::in_memory().unwrap();
        let known = Track {
            added: 500,
            ..track("/a.flac")
        };
        store.apply_scan(&[known], &[]).unwrap();
        let listen = played_at(900);
        store.record_listen(Path::new("/a.flac"), &listen).unwrap();
        let history = |path: &str, play_count| History {
            path: path.into(),
            statistics: Statistics {
                play_count,
                last_played: Some(700),
                ..Statistics::default()
            },
            added: Some(100),
        };
        let imported = [history("/a.flac", 7), history("/elsewhere.flac", 3)];
        assert_eq!(store.merge_history(&imported).unwrap(), 1);
        assert_eq!(store.merge_history(&imported).unwrap(), 1);

        let song = store.tracks().unwrap().remove(0);
        assert_eq!(song.added, 100);
        assert_eq!(song.statistics.play_count, 7);
        assert_eq!(song.statistics.last_played, Some(900));

        store
            .move_track(Path::new("/a.flac"), Path::new("/b.flac"))
            .unwrap();
        let known = Listen {
            song: Some(song.id),
            ..listen
        };
        assert_eq!(store.listens(900).unwrap(), [known]);
        assert!(store.listens(901).unwrap().is_empty());
    }

    #[test]
    fn playlists_follow_renamed_files_and_come_back_after_deletion() {
        let mut store = Store::in_memory().unwrap();
        store
            .apply_scan(&[track("/a.flac"), track("/b.flac")], &[])
            .unwrap();
        let songs = Content::Songs(vec!["/b.flac".into(), "/a.flac".into(), "/gone.mp3".into()]);
        let playlist = store.create_playlist("Set", songs).unwrap();
        store
            .move_track(Path::new("/a.flac"), Path::new("/c.flac"))
            .unwrap();
        let moved = store.playlists().unwrap().remove(0);
        let expected = Content::Songs(vec!["/b.flac".into(), "/c.flac".into(), "/gone.mp3".into()]);
        assert_eq!(
            moved,
            Playlist {
                content: expected,
                ..playlist.clone()
            }
        );

        store.delete_playlist(playlist.id).unwrap();
        assert!(store.playlists().unwrap().is_empty());
        store.save_playlist(&moved).unwrap();
        assert_eq!(store.playlists().unwrap(), [moved]);
    }

    #[test]
    fn statistics_survive_a_file_disappearing_and_returning() {
        let mut store = Store::in_memory().unwrap();
        let path = PathBuf::from("/a.flac");
        store.apply_scan(&[track("/a.flac")], &[]).unwrap();
        store.record_listen(&path, &played_at(123)).unwrap();
        store.set_rating(&[&path], 4).unwrap();

        store.apply_scan(&[], std::slice::from_ref(&path)).unwrap();
        assert!(store.tracks().unwrap().is_empty());

        store.apply_scan(&[track("/a.flac")], &[]).unwrap();
        let statistics = store.tracks().unwrap()[0].statistics;
        assert_eq!((statistics.play_count, statistics.rating), (1, 4));
        assert_eq!(statistics.last_played, Some(123));
    }
}
