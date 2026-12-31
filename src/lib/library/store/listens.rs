use std::path::Path;
use std::time::Duration;

use rusqlite::params;

use super::{Result, Store};
use crate::domain::listen::{Listen, Outcome};
use crate::listenbrainz::FinishedListen;

impl Store {
    pub fn record_listen(&mut self, path: &Path, listen: &Listen) -> Result<()> {
        let names = self.names()?;
        let transaction = self.connection.transaction()?;
        transaction
            .prepare_cached(
                "INSERT INTO listens (path, started, seconds, outcome) VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute(params![
                names.stored(path),
                listen.started,
                listen.listened.as_secs_f64().round() as i64,
                outcome_number(listen.outcome)
            ])?;
        match listen.outcome {
            Outcome::Played => transaction
                .prepare_cached(
                    "INSERT INTO statistics (path, play_count, last_played) VALUES (?1, 1, ?2)
                     ON CONFLICT (path) DO UPDATE
                     SET play_count = play_count + 1, last_played = excluded.last_played",
                )?
                .execute(params![names.stored(path), listen.started])?,
            Outcome::Skipped => transaction
                .prepare_cached(
                    "INSERT INTO statistics (path, skip_count) VALUES (?1, 1)
                     ON CONFLICT (path) DO UPDATE SET skip_count = skip_count + 1",
                )?
                .execute([names.stored(path)])?,
            Outcome::BrokenOff => 0,
        };
        transaction.commit()
    }

    pub fn listens(&self, since: i64) -> Result<Vec<Listen>> {
        self.connection
            .prepare_cached(
                "SELECT t.id, l.started, l.seconds, l.outcome
                 FROM listens l LEFT JOIN tracks t ON t.path = l.path
                 WHERE l.started >= ?1 ORDER BY l.started",
            )?
            .query_map([since], |row| {
                Ok(Listen {
                    song: row.get(0)?,
                    started: row.get(1)?,
                    listened: Duration::from_secs(row.get(2)?),
                    outcome: outcome_from(row.get(3)?),
                })
            })?
            .collect()
    }

    pub fn add_unsent_listen(&self, listen: &FinishedListen) -> Result<()> {
        self.connection.execute(
            "INSERT INTO unsent_listens (started, title, artist, album, milliseconds)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                listen.started,
                listen.title,
                listen.artist,
                listen.album,
                listen.duration.as_millis() as i64
            ],
        )?;
        Ok(())
    }

    pub fn unsent_listens(&self, most: usize) -> Result<Vec<(i64, FinishedListen)>> {
        self.connection
            .prepare_cached(
                "SELECT id, started, title, artist, album, milliseconds
                 FROM unsent_listens ORDER BY id LIMIT ?1",
            )?
            .query_map([most as i64], |row| {
                let listen = FinishedListen {
                    started: row.get(1)?,
                    title: row.get(2)?,
                    artist: row.get(3)?,
                    album: row.get(4)?,
                    duration: Duration::from_millis(row.get(5)?),
                };
                Ok((row.get(0)?, listen))
            })?
            .collect()
    }

    pub fn forget_unsent_listens(&self, ids: &[i64]) -> Result<()> {
        let mut statement = self
            .connection
            .prepare_cached("DELETE FROM unsent_listens WHERE id = ?1")?;
        for id in ids {
            statement.execute([id])?;
        }
        Ok(())
    }

    pub fn forget_all_unsent_listens(&self) -> Result<()> {
        self.connection.execute("DELETE FROM unsent_listens", [])?;
        Ok(())
    }
}

fn outcome_number(outcome: Outcome) -> i64 {
    match outcome {
        Outcome::Skipped => 0,
        Outcome::Played => 1,
        Outcome::BrokenOff => 2,
    }
}

fn outcome_from(number: i64) -> Outcome {
    match number {
        0 => Outcome::Skipped,
        1 => Outcome::Played,
        _ => Outcome::BrokenOff,
    }
}
