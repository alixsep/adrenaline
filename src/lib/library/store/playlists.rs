use std::collections::HashMap;
use std::path::PathBuf;

use rusqlite::params;

use super::{Result, Store};
use crate::domain::text::Numbered;
use crate::playlists::{Content, Playlist, PlaylistId};

impl Store {
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let names = self.names()?;
        let mut songs: HashMap<PlaylistId, Vec<PathBuf>> = HashMap::new();
        let mut statement = self.connection.prepare_cached(
            "SELECT playlist, path FROM playlist_songs ORDER BY playlist, position",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            songs
                .entry(row.get(0)?)
                .or_default()
                .push(names.path(row.get(1)?));
        }
        let mut playlists: Vec<Playlist> = self
            .connection
            .prepare_cached("SELECT id, name, query FROM playlists ORDER BY id")?
            .query_map([], |row| {
                let id = row.get(0)?;
                let content = match row.get(2)? {
                    Some(query) => Content::Smart(query),
                    None => Content::Songs(songs.remove(&id).unwrap_or_default()),
                };
                Ok(Playlist {
                    id,
                    name: row.get(1)?,
                    content,
                })
            })?
            .collect::<Result<_>>()?;
        playlists.sort_by_cached_key(|playlist| Numbered(playlist.name.to_lowercase()));
        Ok(playlists)
    }

    pub fn create_playlist(&mut self, name: &str, content: Content) -> Result<Playlist> {
        self.connection
            .execute("INSERT INTO playlists (name) VALUES (?1)", [name])?;
        let playlist = Playlist {
            id: self.connection.last_insert_rowid(),
            name: name.to_owned(),
            content,
        };
        self.save_playlist(&playlist)?;
        Ok(playlist)
    }

    pub fn save_playlist(&mut self, playlist: &Playlist) -> Result<()> {
        let names = self.names()?;
        let Playlist { id, name, content } = playlist;
        let (query, songs) = match content {
            Content::Smart(query) => (Some(query), [].as_slice()),
            Content::Songs(songs) => (None, songs.as_slice()),
        };
        let transaction = self.connection.transaction()?;
        transaction.execute(
            "INSERT INTO playlists (id, name, query) VALUES (?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, query = excluded.query",
            params![id, name, query],
        )?;
        transaction.execute("DELETE FROM playlist_songs WHERE playlist = ?1", [id])?;
        for (position, song) in songs.iter().enumerate() {
            transaction
                .prepare_cached(
                    "INSERT INTO playlist_songs (playlist, position, path) VALUES (?1, ?2, ?3)",
                )?
                .execute(params![id, position as i64, names.stored(song)])?;
        }
        transaction.commit()
    }

    pub fn delete_playlist(&self, id: PlaylistId) -> Result<()> {
        self.connection
            .execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        Ok(())
    }
}
