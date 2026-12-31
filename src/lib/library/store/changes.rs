use std::path::Path;

use rusqlite::params;

use super::{Result, Store};
use crate::library::journal::{Batch, RecordedChange};

impl Store {
    pub fn begin_batch(&self, summary: &str, created: i64) -> Result<i64> {
        self.connection.execute(
            "INSERT INTO batches (summary, created) VALUES (?1, ?2)",
            params![summary, created],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    pub fn batches(&self) -> Result<Vec<Batch>> {
        self.connection
            .prepare("SELECT id, summary, created FROM batches ORDER BY id DESC")?
            .query_map([], |row| {
                Ok(Batch {
                    id: row.get(0)?,
                    summary: row.get(1)?,
                    created: row.get(2)?,
                })
            })?
            .collect()
    }

    pub fn remove_batch(&self, batch: i64) -> Result<()> {
        self.connection
            .execute("DELETE FROM batches WHERE id = ?1", [batch])?;
        Ok(())
    }

    pub fn record_change(&self, batch: i64, change: &RecordedChange) -> Result<()> {
        let names = self.names()?;
        self.connection
            .prepare_cached(
                "INSERT INTO changes (batch, original, backup, result, result_hash, added)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![
                batch,
                names.stored(&change.original),
                names.stored(&change.backup),
                names.stored(&change.result),
                change.result_hash,
                change.added,
            ])?;
        Ok(())
    }

    pub fn forget_change(&self, batch: i64, change: &RecordedChange) -> Result<()> {
        let names = self.names()?;
        self.connection.execute(
            "DELETE FROM changes WHERE batch = ?1 AND backup = ?2",
            params![batch, names.stored(&change.backup)],
        )?;
        Ok(())
    }

    pub fn is_changed_after(&self, batch: i64, song: &Path) -> Result<bool> {
        let names = self.names()?;
        self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM changes WHERE batch > ?1 AND original = ?2)",
            params![batch, names.stored(song)],
            |row| row.get(0),
        )
    }

    pub fn changes(&self, batch: i64) -> Result<Vec<RecordedChange>> {
        let names = self.names()?;
        self.connection
            .prepare_cached(
                "SELECT original, backup, result, result_hash, added FROM changes WHERE batch = ?1 ORDER BY id",
            )?
            .query_map([batch], |row| {
                Ok(RecordedChange {
                    original: names.path(row.get(0)?),
                    backup: names.path(row.get(1)?),
                    result: names.path(row.get(2)?),
                    result_hash: row.get(3)?,
                    added: row.get(4)?,
                })
            })?
            .collect()
    }
}
