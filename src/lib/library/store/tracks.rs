use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{OptionalExtension, Row, Transaction, params};

use super::{FileStamp, Result, Store};
use crate::domain::track::{AudioProperties, ReplayGain, Statistics, Tags, Track, TrackId};

use crate::library::dopamine::History;
use crate::library::names::Names;

const LIST_SEPARATOR: char = '\u{1f}';

impl Store {
    pub fn tracks(&self) -> Result<Vec<Track>> {
        let names = self.names()?;
        self.connection
            .prepare_cached(
                "SELECT t.*, s.rating, s.play_count, s.skip_count, s.last_played
                 FROM tracks t
                 LEFT JOIN statistics s ON s.path = t.path",
            )?
            .query_map([], |row| read_track(&names, row))?
            .collect()
    }

    pub fn file_stamps(&self) -> Result<HashMap<PathBuf, FileStamp>> {
        let names = self.names()?;
        self.connection
            .prepare_cached("SELECT path, file_size, modified FROM tracks")?
            .query_map([], |row| {
                let stamp = FileStamp {
                    size: row.get(1)?,
                    modified: row.get(2)?,
                };
                Ok((names.path(row.get(0)?), stamp))
            })?
            .collect()
    }

    pub fn apply_scan(&mut self, changed: &[Track], missing: &[PathBuf]) -> Result<()> {
        let names = self.names()?;
        let transaction = self.connection.transaction()?;
        for path in missing {
            transaction
                .prepare_cached("DELETE FROM tracks WHERE path = ?1")?
                .execute([names.stored(path)])?;
        }
        for track in changed {
            upsert_track(&transaction, &names, track)?;
        }
        transaction.commit()
    }

    pub fn set_rating(&self, songs: &[&Path], rating: u8) -> Result<()> {
        let names = self.names()?;
        let transaction = self.connection.unchecked_transaction()?;
        for song in songs {
            transaction
                .prepare_cached(
                    "INSERT INTO statistics (path, rating) VALUES (?1, ?2)
                     ON CONFLICT (path) DO UPDATE SET rating = excluded.rating",
                )?
                .execute(params![names.stored(song), rating])?;
        }
        transaction.commit()
    }

    pub fn move_track(&mut self, from: &Path, to: &Path) -> Result<()> {
        let names = self.names()?;
        let transaction = self.connection.transaction()?;
        for table in [
            "tracks",
            "statistics",
            "listens",
            "playlist_songs",
            "lyrics",
            "waveforms",
            "covers",
        ] {
            transaction.execute(
                &format!("UPDATE OR REPLACE {table} SET path = ?2 WHERE path = ?1"),
                [names.stored(from), names.stored(to)],
            )?;
        }
        transaction.execute(
            "UPDATE OR REPLACE approvals SET value = ?2 WHERE value = ?1",
            [names.stored_text(from), names.stored_text(to)],
        )?;
        transaction.commit()
    }

    pub fn added(&self, song: &Path) -> Result<Option<i64>> {
        let names = self.names()?;
        self.connection
            .prepare_cached("SELECT added FROM tracks WHERE path = ?1")?
            .query_row([names.stored(song)], |row| row.get(0))
            .optional()
    }

    /// Ratings, plays and places in playlists stay, in case the song comes back.
    pub fn remove_track(&self, song: &Path) -> Result<()> {
        let names = self.names()?;
        self.connection
            .execute("DELETE FROM tracks WHERE path = ?1", [names.stored(song)])?;
        Ok(())
    }

    /// The next scan reads the rest, since the file does not match this entry.
    pub fn expect_track(&self, song: &Path, added: i64) -> Result<()> {
        let track = Track {
            path: song.to_owned(),
            added,
            ..Track::default()
        };
        let transaction = self.connection.unchecked_transaction()?;
        upsert_track(&transaction, &self.names()?, &track)?;
        transaction.commit()
    }

    pub fn merge_history(&mut self, history: &[History]) -> Result<usize> {
        let names = self.names()?;
        let transaction = self.connection.transaction()?;
        let mut matched = 0;
        for History {
            path,
            statistics,
            added,
        } in history
        {
            let path = names.stored(path);
            matched += transaction
                .prepare_cached(
                    "UPDATE tracks SET added = MIN(added, IFNULL(?2, added)) WHERE path = ?1",
                )?
                .execute(params![path, added])?;
            if *statistics == Statistics::default() {
                continue;
            }
            transaction
                .prepare_cached(
                    "INSERT INTO statistics
                         (path, rating, play_count, skip_count, last_played)
                     SELECT ?1, ?2, ?3, ?4, ?5 WHERE EXISTS (SELECT 1 FROM tracks WHERE path = ?1)
                     ON CONFLICT (path) DO UPDATE SET
                         rating = IIF(rating = 0, excluded.rating, rating),
                         play_count = MAX(play_count, excluded.play_count),
                         skip_count = MAX(skip_count, excluded.skip_count),
                         last_played = NULLIF(MAX(IFNULL(last_played, 0), IFNULL(excluded.last_played, 0)), 0)",
                )?
                .execute(params![
                    path,
                    statistics.rating,
                    statistics.play_count,
                    statistics.skip_count,
                    statistics.last_played
                ])?;
        }
        transaction.commit()?;
        Ok(matched)
    }

    pub fn track_id(&self, path: &Path) -> Result<Option<TrackId>> {
        let names = self.names()?;
        self.connection
            .prepare_cached("SELECT id FROM tracks WHERE path = ?1")?
            .query_row([names.stored(path)], |row| row.get(0))
            .optional()
    }

    pub fn lyrics(&self, path: &Path) -> Result<Option<String>> {
        let names = self.names()?;
        self.connection
            .query_row(
                "SELECT text FROM lyrics WHERE path = ?1",
                [names.stored(path)],
                |row| row.get(0),
            )
            .optional()
    }

    pub fn waveform(&self, track: &Track) -> Result<Option<Vec<f32>>> {
        let names = self.names()?;
        let levels: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT levels FROM waveforms WHERE path = ?1 AND modified = ?2",
                params![names.stored(&track.path), track.modified],
                |row| row.get(0),
            )
            .optional()?;
        let restored = |level: u8| f32::from(level) / f32::from(u8::MAX);
        Ok(levels.map(|levels| levels.into_iter().map(restored).collect()))
    }

    pub fn save_waveform(&self, track: &Track, levels: &[f32]) -> Result<()> {
        let names = self.names()?;
        let stored = |level: &f32| (level * f32::from(u8::MAX)).round() as u8;
        let levels: Vec<u8> = levels.iter().map(stored).collect();
        self.connection.execute(
            "INSERT OR REPLACE INTO waveforms (path, modified, levels) VALUES (?1, ?2, ?3)",
            params![names.stored(&track.path), track.modified, levels],
        )?;
        Ok(())
    }

    pub fn save_lyrics(&self, path: &Path, text: &str) -> Result<()> {
        let names = self.names()?;
        self.connection.execute(
            "INSERT OR REPLACE INTO lyrics (path, text) VALUES (?1, ?2)",
            params![names.stored(path), text],
        )?;
        Ok(())
    }
}

fn upsert_track(transaction: &Transaction, names: &Names, track: &Track) -> Result<()> {
    let Track {
        tags,
        audio,
        replay_gain,
        ..
    } = track;
    transaction
        .prepare_cached(
            "INSERT INTO tracks (
                 path, title, artists, album, album_artists, genres, year, track_number, disc_number,
                 duration_ms, bitrate, sample_rate, track_gain, track_peak, album_gain, album_peak,
                 file_size, modified, added, bpm, adverts, doubtful_adverts
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)
             ON CONFLICT (path) DO UPDATE SET
                 title = excluded.title, artists = excluded.artists, album = excluded.album,
                 album_artists = excluded.album_artists, genres = excluded.genres, year = excluded.year,
                 track_number = excluded.track_number, disc_number = excluded.disc_number,
                 duration_ms = excluded.duration_ms, bitrate = excluded.bitrate,
                 sample_rate = excluded.sample_rate, track_gain = excluded.track_gain,
                 track_peak = excluded.track_peak, album_gain = excluded.album_gain,
                 album_peak = excluded.album_peak, file_size = excluded.file_size,
                 modified = excluded.modified, bpm = excluded.bpm,
                 adverts = excluded.adverts, doubtful_adverts = excluded.doubtful_adverts",
        )?
        .execute(params![
            names.stored(&track.path),
            tags.title,
            join_list(&tags.artists),
            tags.album,
            join_list(&tags.album_artists),
            join_list(&tags.genres),
            tags.year,
            tags.track_number,
            tags.disc_number,
            audio.duration.as_millis() as i64,
            audio.bitrate,
            audio.sample_rate,
            replay_gain.track_gain,
            replay_gain.track_peak,
            replay_gain.album_gain,
            replay_gain.album_peak,
            track.file_size,
            track.modified,
            track.added,
            tags.bpm,
            join_list(&tags.adverts),
            serde_json::to_string(&tags.doubtful_adverts).unwrap_or_default(),
        ])?;
    Ok(())
}

fn read_track(names: &Names, row: &Row) -> Result<Track> {
    Ok(Track {
        id: row.get("id")?,
        path: names.path(row.get("path")?),
        tags: Tags {
            title: row.get("title")?,
            artists: split_list(row.get_ref("artists")?.as_str()?),
            album: row.get("album")?,
            album_artists: split_list(row.get_ref("album_artists")?.as_str()?),
            genres: split_list(row.get_ref("genres")?.as_str()?),
            year: row.get("year")?,
            track_number: row.get("track_number")?,
            disc_number: row.get("disc_number")?,
            bpm: row.get("bpm")?,
            adverts: split_list(row.get_ref("adverts")?.as_str()?),
            doubtful_adverts: serde_json::from_str(row.get_ref("doubtful_adverts")?.as_str()?)
                .unwrap_or_default(),
        },
        audio: AudioProperties {
            duration: Duration::from_millis(row.get("duration_ms")?),
            bitrate: row.get("bitrate")?,
            sample_rate: row.get("sample_rate")?,
        },
        replay_gain: ReplayGain {
            track_gain: row.get("track_gain")?,
            track_peak: row.get("track_peak")?,
            album_gain: row.get("album_gain")?,
            album_peak: row.get("album_peak")?,
        },
        statistics: Statistics {
            rating: row.get::<_, Option<u8>>("rating")?.unwrap_or_default(),
            play_count: row.get::<_, Option<u32>>("play_count")?.unwrap_or_default(),
            skip_count: row.get::<_, Option<u32>>("skip_count")?.unwrap_or_default(),
            last_played: row.get("last_played")?,
        },
        file_size: row.get("file_size")?,
        modified: row.get("modified")?,
        added: row.get("added")?,
    })
}

fn join_list(values: &[String]) -> String {
    values.join(&LIST_SEPARATOR.to_string())
}

fn split_list(joined: &str) -> Vec<String> {
    joined
        .split(LIST_SEPARATOR)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}
