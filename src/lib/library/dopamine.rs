use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::domain::track::Statistics;

const TICKS_PER_SECOND: i64 = 10_000_000;
const TICKS_BEFORE_1970: i64 = 621_355_968_000_000_000;

#[derive(Debug, Clone, PartialEq)]
pub struct History {
    pub path: PathBuf,
    pub statistics: Statistics,
    pub added: Option<i64>,
}

pub fn read(database: &Path) -> rusqlite::Result<Vec<History>> {
    Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?
        .prepare(
            "SELECT Path, (MAX(IFNULL(Rating, 0), 0) + 1) / 2, IFNULL(PlayCount, 0),
                    IFNULL(SkipCount, 0), DateLastPlayed, DateAdded
             FROM Track",
        )?
        .query_map([], |row| {
            Ok(History {
                path: row.get::<_, String>(0)?.into(),
                statistics: Statistics {
                    rating: row.get(1)?,
                    play_count: row.get(2)?,
                    skip_count: row.get(3)?,
                    last_played: row.get::<_, Option<i64>>(4)?.and_then(unix_seconds),
                },
                added: row.get::<_, Option<i64>>(5)?.and_then(unix_seconds),
            })
        })?
        .collect()
}

fn unix_seconds(ticks: i64) -> Option<i64> {
    (ticks > TICKS_BEFORE_1970).then(|| (ticks - TICKS_BEFORE_1970) / TICKS_PER_SECOND)
}
