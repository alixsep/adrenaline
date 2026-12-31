pub mod m3u;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub type PlaylistId = i64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    pub id: PlaylistId,
    pub name: String,
    pub content: Content,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Songs(Vec<PathBuf>),
    Smart(String),
}

impl Content {
    pub fn is_smart(&self) -> bool {
        matches!(self, Self::Smart(_))
    }

    pub fn insert(&mut self, songs: &[PathBuf], before: Option<&Path>) -> usize {
        let Self::Songs(present) = self else { return 0 };
        let known: HashSet<PathBuf> = present.iter().cloned().collect();
        let mut added: Vec<PathBuf> = Vec::new();
        for song in songs {
            if !known.contains(song) && !added.contains(song) {
                added.push(song.clone());
            }
        }
        let count = added.len();
        let at = position_of(present, before);
        present.splice(at..at, added);
        count
    }

    pub fn remove(&mut self, songs: &[PathBuf]) {
        if let Self::Songs(present) = self {
            let removed: HashSet<&PathBuf> = songs.iter().collect();
            present.retain(|song| !removed.contains(song));
        }
    }

    pub fn move_songs(&mut self, songs: &[PathBuf], before: Option<&Path>) {
        let Self::Songs(present) = self else { return };
        let moving: HashSet<&PathBuf> = songs.iter().collect();
        let anchor = present[position_of(present, before)..]
            .iter()
            .find(|song| !moving.contains(song))
            .cloned();
        let (moved, mut rest): (Vec<_>, Vec<_>) = std::mem::take(present)
            .into_iter()
            .partition(|song| moving.contains(song));
        let at = position_of(&rest, anchor.as_deref());
        rest.splice(at..at, moved);
        *present = rest;
    }
}

fn position_of(songs: &[PathBuf], before: Option<&Path>) -> usize {
    before
        .and_then(|before| songs.iter().position(|song| song == before))
        .unwrap_or(songs.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &str) -> Vec<PathBuf> {
        names
            .chars()
            .map(|name| PathBuf::from(name.to_string()))
            .collect()
    }

    #[test]
    fn songs_can_be_inserted_moved_and_removed_anywhere() {
        let mut content = Content::Songs(paths("abcde"));
        assert_eq!(content.insert(&paths("xax"), Some(Path::new("c"))), 1);
        assert_eq!(content, Content::Songs(paths("abxcde")));

        content.move_songs(&paths("ad"), Some(Path::new("c")));
        assert_eq!(content, Content::Songs(paths("bxadce")));
        content.move_songs(&paths("xa"), Some(Path::new("a")));
        assert_eq!(content, Content::Songs(paths("bxadce")));
        content.move_songs(&paths("b"), None);
        assert_eq!(content, Content::Songs(paths("xadceb")));

        content.remove(&paths("xb"));
        assert_eq!(content, Content::Songs(paths("adce")));
    }
}
