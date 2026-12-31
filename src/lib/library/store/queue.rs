use std::path::PathBuf;
use std::time::Duration;

use rusqlite::{OptionalExtension, params};

use super::{Result, Store};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedQueue {
    pub songs: Vec<(PathBuf, usize)>,
    pub position: usize,
    pub elapsed: Duration,
}

impl Store {
    pub fn save_queue(&mut self, saved: &SavedQueue) -> Result<()> {
        let names = self.names()?;
        let transaction = self.connection.transaction()?;
        transaction.execute_batch("DELETE FROM last_queue; DELETE FROM last_song;")?;
        {
            let mut insert = transaction.prepare("INSERT INTO last_queue VALUES (?1, ?2, ?3)")?;
            for (position, (path, unshuffled_index)) in saved.songs.iter().enumerate() {
                insert.execute(params![position, unshuffled_index, names.stored(path)])?;
            }
        }
        transaction.execute(
            "INSERT INTO last_song VALUES (1, ?1, ?2)",
            params![saved.position, saved.elapsed.as_millis() as i64],
        )?;
        transaction.commit()
    }

    pub fn saved_queue(&self) -> Result<Option<SavedQueue>> {
        let names = self.names()?;
        let last_song = self
            .connection
            .query_row("SELECT position, elapsed_ms FROM last_song", [], |row| {
                Ok((row.get(0)?, Duration::from_millis(row.get(1)?)))
            })
            .optional()?;
        let Some((position, elapsed)) = last_song else {
            return Ok(None);
        };
        let songs = self
            .connection
            .prepare("SELECT path, unshuffled_index FROM last_queue ORDER BY position")?
            .query_map([], |row| Ok((names.path(row.get(0)?), row.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok(Some(SavedQueue {
            songs,
            position,
            elapsed,
        }))
    }
}
